#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod hardware;
mod memory;
mod runner;

use config::Settings;
use eframe::egui;
use hardware::HardwareInfo;
use sysinfo::System;
use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

struct LauncherApp {
    settings: Settings,
    hardware: HardwareInfo,
    log_sender: Sender<String>,
    log_receiver: Receiver<String>,
    logs: Vec<String>,
    child: Option<Child>,
    task_name: String,
    status: String,
    show_system_guide: bool,
    last_watchdog_check: Instant,
    last_metrics_refresh: Instant,
    runtime_private_bytes: Option<u64>,
    monitor_system: Option<System>,
    cpu_usage_percent: Option<f32>,
}

impl LauncherApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(15, 20, 30);
        visuals.window_fill = egui::Color32::from_rgb(21, 28, 42);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(21, 28, 42);
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(36, 48, 71);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(48, 65, 94);
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(31, 53, 86);
        cc.egui_ctx.set_visuals(visuals);

        let hardware = hardware::detect();
        let mut monitor_system = System::new_all().or_else(|_| System::new()).ok();
        if let Some(system) = monitor_system.as_mut() {
            system.refresh_cpu_usage();
        }
        let mut settings = config::load();

        if settings.ls_gpu_hint == "Auto" {
            if let Some(vega) = hardware.vega_adapter_name() {
                settings.ls_gpu_hint = vega;
            }
        }
        if settings.adapter == "Auto (Primary GPU)" {
            if let Some(rx) = hardware.gpus.iter().find(|gpu| {
                gpu.name.to_ascii_lowercase().contains("rx 560")
            }) {
                settings.adapter = rx.name.clone();
            }
        }
        if settings.frame_generation_secondary_gpu == "Auto" {
            if let Some(vega) = hardware.vega_adapter_name() {
                settings.frame_generation_secondary_gpu = vega;
            }
        }
        if settings.runtime_exe.trim().is_empty() {
            settings.runtime_exe = find_runtime_near_launcher()
                .map(|path| path.display().to_string())
                .unwrap_or_default();
        }

        let (log_sender, log_receiver) = mpsc::channel();
        let mut app = Self {
            settings,
            hardware,
            log_sender,
            log_receiver,
            logs: Vec::new(),
            child: None,
            task_name: String::new(),
            status: "Idle".into(),
            show_system_guide: false,
            last_watchdog_check: Instant::now(),
            last_metrics_refresh: Instant::now(),
            runtime_private_bytes: None,
            monitor_system,
            cpu_usage_percent: None,
        };
        app.push_log("Old Wolf RX560 Rust Launcher started.".into());
        app.push_log("Select the game executable and the VIctory runtime to begin.".into());
        app
    }

    fn push_log(&mut self, line: String) {
        self.logs.push(line);
        if self.settings.save_log {
            let path = config::settings_path().with_file_name("session.log");
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
                if let Some(last_line) = self.logs.last() {
                    let _ = writeln!(file, "{last_line}");
                }
            }
        }
        if self.logs.len() > 900 {
            let remove = self.logs.len() - 900;
            self.logs.drain(0..remove);
        }
    }

    fn save_settings(&mut self) {
        match config::save(&self.settings) {
            Ok(()) => self.push_log("Settings saved.".into()),
            Err(error) => self.push_log(format!("Settings save error: {error}")),
        }
    }

    fn pick_game_exe(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Game executable", &["exe"])
            .pick_file()
        {
            self.settings.game_exe = path.display().to_string();
            self.push_log(format!("Game executable selected: {}", path.display()));
            self.save_settings();
        }
    }

    fn pick_game_folder(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            let expected = folder.join("game_scarlett_master.exe");
            if expected.is_file() {
                self.settings.game_exe = expected.display().to_string();
                self.push_log(format!("Game folder verified: {}", folder.display()));
            } else {
                self.push_log(format!(
                    "Folder selected, but game_scarlett_master.exe was not found directly inside: {}",
                    folder.display()
                ));
                self.settings.game_exe.clear();
            }
            self.save_settings();
        }
    }

    fn pick_runtime_exe(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("VIctory runtime", &["exe"])
            .pick_file()
        {
            self.settings.runtime_exe = path.display().to_string();
            self.push_log(format!("VIctory runtime selected: {}", path.display()));
            self.save_settings();
        }
    }

    fn pick_lossless_scaling_exe(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Lossless Scaling executable", &["exe"])
            .pick_file()
        {
            self.settings.lossless_scaling_exe = path.display().to_string();
            self.push_log(format!("Lossless Scaling selected: {}", path.display()));
            self.save_settings();
        }
    }

    fn open_lossless_scaling(&mut self) {
        let path = PathBuf::from(self.settings.lossless_scaling_exe.trim());
        if !path.is_file() {
            self.push_log("Select a valid Lossless Scaling executable first.".into());
            return;
        }

        let Some(folder) = path.parent() else {
            self.push_log("Could not determine the Lossless Scaling executable folder.".into());
            return;
        };

        match Command::new(&path)
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => self.push_log(format!(
                "Lossless Scaling opened from its own folder (PID {}).",
                child.id()
            )),
            Err(error) => self.push_log(format!("Could not open Lossless Scaling: {error}")),
        }
    }

    fn auto_detect_pc(&mut self) {
        self.hardware = hardware::detect();

        if let Some(vega) = self.hardware.vega_adapter_name() {
            self.settings.ls_gpu_hint = vega;
        }

        if let Some(rx) = self
            .hardware
            .gpus
            .iter()
            .find(|gpu| gpu.name.to_ascii_lowercase().contains("rx 560"))
        {
            self.settings.adapter = rx.name.clone();
        }

        if self.hardware.ram_gb <= 18.0 || self.hardware.has_4gb_or_less_gpu() {
            self.settings.output = "1280x720".into();
            self.settings.render_scale = "0.5".into();
            self.settings.texture_max = 512;
            self.settings.pool_block_mb = 8;
            self.settings.l0_max_mb = 1536;
            self.settings.texture_pool = true;
        }

        self.push_log(format!("Hardware scan: {}", self.hardware.summary()));
        self.push_log(
            "Conservative RX 560 profile applied where a low-memory GPU was detected.".into(),
        );
        self.save_settings();
    }

    fn apply_preset(&mut self, preset: &str) {
        match preset {
            "RX 560 Safe" => {
                self.settings.output = "1280x720".into();
                self.settings.render_scale = "0.5".into();
                self.settings.upscaler = "6 (FSR)".into();
                self.settings.texture_max = 512;
                self.settings.pool_block_mb = 8;
                self.settings.l0_max_mb = 1536;
            }
            "Maximum Saving" => {
                self.settings.output = "1280x720".into();
                self.settings.render_scale = "0.5".into();
                self.settings.upscaler = "6 (FSR)".into();
                self.settings.texture_max = 256;
                self.settings.pool_block_mb = 8;
                self.settings.l0_max_mb = 1024;
            }
            "More Detail" => {
                self.settings.output = "1280x720".into();
                self.settings.render_scale = "0.67".into();
                self.settings.upscaler = "6 (FSR)".into();
                self.settings.texture_max = 512;
                self.settings.pool_block_mb = 8;
                self.settings.l0_max_mb = 1536;
            }
            _ => {}
        }
        self.push_log(format!("Preset applied: {preset}"));
        self.save_settings();
    }

    fn start_engine(&mut self, args: Vec<String>, envs: Vec<(String, String)>, task: &str) {
        if self.child.is_some() {
            self.push_log("An operation is already running. Stop it before starting another.".into());
            return;
        }

        let runtime = PathBuf::from(self.settings.runtime_exe.trim());
        if !runtime.is_file() {
            self.push_log("VIctory runtime not found. Use Browse Runtime to select victory.exe or SimLauncherCore.exe.".into());
            return;
        }

        self.push_log(format!("=== {task} ==="));
        self.task_name = task.to_string();
        self.status = format!("{task}...");
        match runner::spawn_captured(&runtime, &args, &envs, self.log_sender.clone()) {
            Ok(child) => {
                self.push_log(format!("Started {} (PID {}).", runtime.display(), child.id()));
                self.child = Some(child);
            }
            Err(error) => {
                self.push_log(error);
                self.status = "Failed to start".into();
                self.task_name.clear();
            }
        }
    }

    fn prepare_shaders(&mut self) {
        let game = PathBuf::from(self.settings.game_exe.trim());
        if !game.is_file() {
            self.push_log("Select a valid game executable before preparing shaders.".into());
            return;
        }
        let Some(game_folder) = game.parent() else {
            self.push_log("Could not determine the game folder.".into());
            return;
        };

        let jobs = self.hardware.logical_threads.min(4).max(1).to_string();
        let args = vec![
            "shaders".into(),
            game_folder.display().to_string(),
            "--jobs".into(),
            jobs,
        ];

        let mut envs = Vec::new();
        if self.settings.adapter != "Auto (Primary GPU)" {
            envs.push(("VICTORY_D3D12_ADAPTER".into(), self.settings.adapter.clone()));
        }

        self.start_engine(args, envs, "Preparing shaders");
    }

    fn build_game_environment(&self) -> Vec<(String, String)> {
        let mut envs = vec![
            ("VICTORY_WINDOW_TITLE".into(), "Old Wolf RX560".into()),
            ("VICTORY_MESH_BATCH".into(), self.settings.mesh_batch.to_string()),
            ("VICTORY_RESIDENCY".into(), "1".into()),
            ("VICTORY_RESIDENCY_LIMITED".into(), "1".into()),
            ("VICTORY_LEVELS_ON_DEMAND".into(), "0".into()),
            ("VICTORY_TEXTURE_POOL".into(), if self.settings.texture_pool { "1" } else { "0" }.into()),
            ("VICTORY_POOL_BLOCK_MB".into(), self.settings.pool_block_mb.to_string()),
            ("VICTORY_POOL_SPARE_BLOCKS".into(), "2".into()),
            ("VICTORY_POOL_STAGING_BLOCKS".into(), "1".into()),
            ("VICTORY_RIPE_BLOCKS".into(), "2".into()),
            ("VICTORY_TEXTURE_KEEP".into(), "2".into()),
            ("VICTORY_TEXTURE_OVERFLOW_L0".into(), "1".into()),
            ("VICTORY_L0_MAX_MB".into(), self.settings.l0_max_mb.to_string()),
            ("VICTORY_CARD_ROOM_FOR_TARGETS_MB".into(), "256".into()),
            ("VICTORY_CARD_ROOM_FOR_BUFFERS".into(), "0".into()),
            ("VICTORY_CARD_BUFFERS_MIN_MB".into(), "1".into()),
            ("VICTORY_CARD_BUFFERS_MB".into(), "256".into()),
            ("VICTORY_BAKE_TEXTURES_MS".into(), "8000".into()),
            ("VICTORY_OUTPUT".into(), self.settings.output.clone()),
            ("VICTORY_TEXTURE_NO_WAIT".into(), "1".into()),
            ("VICTORY_RELAY".into(), "2".into()),
            ("VICTORY_WIDE_BACK".into(), "1".into()),
            ("VICTORY_CARD_REHASH_RUNS".into(), "1".into()),
            ("VICTORY_JOIN_COPIES".into(), "1".into()),
            ("VICTORY_INDIRECT_WINDOW".into(), "1".into()),
            ("VICTORY_RELAY_COPY".into(), "1".into()),
            ("VICTORY_CARD_STEPS".into(), "2".into()),
            ("VICTORY_PLACED_ORDER".into(), if self.settings.placed_order { "1" } else { "0" }.into()),
            ("VICTORY_INDIRECT_BATCH".into(), "2".into()),
            ("VICTORY_MAP_THREADS".into(), "1".into()),
            ("VICTORY_TITLE_PRIORITIES".into(), "0".into()),
            ("VICTORY_CARD_AWAKE".into(), "1".into()),
            ("VICTORY_AMBIENT".into(), self.settings.ambient.clone()),
            ("VICTORY_D3D12_DRED".into(), "light".into()),
            ("VICTORY_TEXTURE_MAX".into(), self.settings.texture_max.to_string()),
            ("VICTORY_RENDER_SCALE".into(), self.settings.render_scale.clone()),
        ];

        match self.settings.upscaler.as_str() {
            "6 (FSR)" => envs.push(("VICTORY_UPSCALER".into(), "6".into())),
            "7" => envs.push(("VICTORY_UPSCALER".into(), "7".into())),
            _ => {}
        }
        if self.settings.adapter != "Auto (Primary GPU)" {
            envs.push(("VICTORY_D3D12_ADAPTER".into(), self.settings.adapter.clone()));
        }
        if self.settings.show_panel {
            envs.push(("VICTORY_PANEL".into(), "1".into()));
        }
        if self.settings.fast_mode {
            let join_parts = if self.hardware.logical_threads >= 16 {
                "8"
            } else if self.hardware.logical_threads >= 8 {
                "6"
            } else {
                "4"
            };
            envs.push(("VICTORY_THIN".into(), "1".into()));
            envs.push(("VICTORY_JOIN_PARTS".into(), join_parts.into()));
        }

        let (thin_threads, land_threads) = if self.hardware.logical_threads >= 16 {
            ("12", "8")
        } else if self.hardware.logical_threads >= 8 {
            ("6", "4")
        } else {
            ("4", "2")
        };
        envs.push(("VICTORY_THIN_THREADS".into(), thin_threads.into()));
        envs.push(("VICTORY_LAND_THREADS".into(), land_threads.into()));

        if !self.settings.sound {
            envs.push(("VICTORY_AUDIO".into(), "off".into()));
        }

        // Old Wolf v0.3.5 supports native VIctory frame generation on either
        // the primary adapter ("same") or a distinct secondary hardware adapter.
        match self.settings.frame_generation.as_str() {
            "2x" | "3x" => {
                let multiplier = if self.settings.frame_generation == "2x" { "2" } else { "3" };
                envs.push(("VICTORY_IGPU_FG".into(), multiplier.into()));
                if self.settings.frame_generation_device == "same" {
                    envs.push(("VICTORY_IGPU_FG_DEVICE".into(), "same".into()));
                } else if self.settings.frame_generation_secondary_gpu != "Auto" {
                    envs.push((
                        "VICTORY_IGPU_ADAPTER".into(),
                        self.settings.frame_generation_secondary_gpu.clone(),
                    ));
                }
            }
            _ => {}
        }

        // Lossless Scaling uses its own independent frame-generation settings.
        envs
    }

    fn play_game(&mut self) {
        let game = PathBuf::from(self.settings.game_exe.trim());
        if !game.is_file() {
            self.push_log("Select a valid game_scarlett_master.exe before pressing PLAY.".into());
            return;
        }

        let args = vec![
            "run".into(),
            "--execute".into(),
            "--console".into(),
            self.settings.console.clone(),
            game.display().to_string(),
        ];
        let envs = self.build_game_environment();
        self.save_settings();
        self.start_engine(args, envs, "Starting game");
    }

    fn stop_engine(&mut self) {
        if let Some(mut child) = self.child.take() {
            self.push_log("Stopping the current VIctory operation...".into());
            if let Err(error) = child.kill() {
                self.push_log(format!("Stop request returned: {error}"));
            }
            let _ = child.wait();
            self.status = "Stopped".into();
            self.task_name.clear();
            self.push_log("Operation stopped.".into());
        }
    }

    fn check_process(&mut self) {
        if self.settings.memory_watchdog
            && self.child.is_some()
            && self.last_watchdog_check.elapsed() >= Duration::from_secs(2)
        {
            self.last_watchdog_check = Instant::now();

            let process_id = self.child.as_ref().map(Child::id);
            let private_bytes = process_id.and_then(memory::process_private_bytes);
            let free_ram_gb = memory::system_snapshot()
                .map(|snapshot| snapshot.physical_available_bytes as f64 / 1_073_741_824.0);

            let max_private_bytes =
                self.settings.watchdog_max_private_gb as u64 * 1_073_741_824;
            let stop_reason = if private_bytes.is_some_and(|used| used > max_private_bytes) {
                private_bytes.map(|used| format!(
                    "private memory reached {:.1} GB (limit {} GB)",
                    used as f64 / 1_073_741_824.0,
                    self.settings.watchdog_max_private_gb
                ))
            } else if free_ram_gb.is_some_and(|free| free < self.settings.watchdog_min_free_ram_gb) {
                free_ram_gb.map(|free| format!(
                    "available physical RAM fell to {:.2} GB (minimum {:.2} GB)",
                    free,
                    self.settings.watchdog_min_free_ram_gb
                ))
            } else {
                None
            };

            if let Some(reason) = stop_reason {
                self.push_log(format!("MEMORY WATCHDOG: closing the runtime to protect Windows: {reason}."));
                self.stop_engine();
                self.status = "Stopped by memory watchdog".into();
                self.push_log("The game/runtime was stopped by the configured memory safeguard.".into());
                return;
            }
        }

        let finished = match self.child.as_mut() {
            Some(child) => match child.try_wait() {
                Ok(Some(status)) => Some(format!("Process finished: {status}")),
                Ok(None) => None,
                Err(error) => Some(format!("Could not monitor process: {error}")),
            },
            None => None,
        };

        if let Some(message) = finished {
            self.child = None;
            self.task_name.clear();
            self.status = "Idle".into();
            self.push_log(message);
        }
    }

    fn refresh_live_metrics(&mut self) {
        if self.last_metrics_refresh.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_metrics_refresh = Instant::now();

        // Refresh only volatile RAM/commit counters; GPU registry enumeration stays static.
        self.hardware.refresh_memory();
        self.runtime_private_bytes = self
            .child
            .as_ref()
            .and_then(|child| memory::process_private_bytes(child.id()));
        if let Some(system) = self.monitor_system.as_mut() {
            system.refresh_cpu_usage();
            self.cpu_usage_percent = Some(system.global_cpu_usage());
        }
    }

    fn open_virtual_memory_settings(&mut self) {
        match Command::new("control.exe").arg("sysdm.cpl,,3").spawn() {
            Ok(_) => self.push_log("Opened Windows Virtual Memory settings. Review the page file on an SSD, then restart Windows after changes.".into()),
            Err(error) => self.push_log(format!("Could not open Virtual Memory settings: {error}")),
        }
    }

    fn open_launcher_folder(&mut self) {
        let folder = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        if let Err(error) = std::fs::create_dir_all(&folder) {
            self.push_log(format!("Could not open launcher folder: {error}"));
            return;
        }
        match Command::new("explorer.exe").arg(&folder).spawn() {
            Ok(_) => self.push_log(format!("Opened settings folder: {}", folder.display())),
            Err(error) => self.push_log(format!("Could not open folder: {error}")),
        }
    }
}

fn find_runtime_near_launcher() -> Option<PathBuf> {
    let base = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let candidates = [
        base.join("victory.exe"),
        base.join("simo").join("victory.exe"),
        base.join("runtime").join("victory.exe"),
        base.join("bin").join("SimLauncherCore.exe"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}

fn setting_combo(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    value: &mut String,
    options: &[&str],
) {
    ui.horizontal(|ui| {
        ui.label(label);
        egui::ComboBox::from_id_salt(id)
            .selected_text(value.as_str())
            .width(150.0)
            .show_ui(ui, |ui| {
                for option in options {
                    ui.selectable_value(value, (*option).to_string(), *option);
                }
            });
    });
}

impl eframe::App for LauncherApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(line) = self.log_receiver.try_recv() {
            self.push_log(line);
        }
        self.check_process();
        self.refresh_live_metrics();
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if self.show_system_guide {
            let mut show_system_guide = self.show_system_guide;
            egui::Window::new("System Check & Guide")
                .open(&mut show_system_guide)
                .resizable(true)
                .show(&ctx, |ui| {
                    ui.label(egui::RichText::new("Detected hardware").strong().color(egui::Color32::from_rgb(139, 185, 254)));
                    ui.label(self.hardware.summary());
                    ui.separator();
                    ui.label(format!("Physical RAM: {:.1} GB total, {:.1} GB available", self.hardware.ram_gb, self.hardware.available_ram_gb));
                    ui.label(format!("Active page-file capacity (estimated): {:.1} GB", self.hardware.page_file_gb));
                    ui.label(format!("System commit limit (RAM + page file): {:.1} GB", self.hardware.commit_limit_gb));
                    ui.label(format!("Available commit: {:.1} GB", self.hardware.available_commit_gb));
                    ui.label("For a dynamically sized page file, this is the currently active capacity; the configured maximum may only be reached as Windows expands the file.");
                    ui.label(format!("Logical CPU threads: {}", self.hardware.logical_threads));
                    if self.hardware.ram_gb > 0.0 && self.hardware.ram_gb < 20.0 {
                        ui.colored_label(
                            egui::Color32::YELLOW,
                            "Low system memory: upstream Old Wolf recommends 32 GB RAM. A page file increases commit capacity, but does not replace physical RAM.",
                        );
                    }
                    if self.hardware.commit_limit_gb > 0.0 && self.hardware.commit_limit_gb < 56.0 {
                        ui.colored_label(
                            egui::Color32::YELLOW,
                            "System commit is below the 56 GB readiness target used by the upstream v0.3.5 launcher guide.",
                        );
                    } else if self.hardware.commit_limit_gb >= 56.0 {
                        ui.colored_label(
                            egui::Color32::LIGHT_GREEN,
                            "System commit limit meets the 56 GB target in the upstream v0.3.5 launcher guide.",
                        );
                    } else if self.hardware.commit_limit_gb == 0.0 {
                        ui.colored_label(egui::Color32::YELLOW, "Could not read the Windows commit limit. Verify Virtual Memory settings manually.");
                    }
                    ui.separator();
                    ui.label("Page-file guidance from Old Wolf v0.3.5 is not fully consistent: its README gives 24 GB or more (or System Managed) as a general minimum; its detailed 16 GB RAM guide suggests 48 GB initial / 64 GB maximum on an SSD and checks for 56 GB total commit. We show the measured commit limit rather than changing your page file automatically.");
                    ui.horizontal(|ui| {
                        if ui.button("Open Virtual Memory Settings").clicked() {
                            self.open_virtual_memory_settings();
                        }
                        ui.label("Changes normally require a Windows restart.");
                    });
                    if self.hardware.has_4gb_or_less_gpu() {
                        ui.colored_label(
                            egui::Color32::YELLOW,
                            "A GPU with around 4 GB or less dedicated memory was detected. The launcher starts with reduced texture and pool settings.",
                        );
                    }
                    ui.separator();
                    ui.separator();
                    ui.label("Lossless Scaling dual-GPU: set Preferred GPU inside Lossless Scaling → Settings → GPU & Display. Its output display should be connected to the secondary GPU (for the Vega 11, use the motherboard video output).");
                    ui.label("The launcher's native VIctory Frame Generation is separate: it can run on the same GPU or a selected secondary adapter. Do not enable both native FG and Lossless Scaling FG at the same time.");
                });
            self.show_system_guide = show_system_guide;
        }

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.heading(
                        egui::RichText::new("Old Wolf")
                            .size(23.0)
                            .strong()
                            .color(egui::Color32::from_rgb(240, 246, 252)),
                    );
                    ui.label(
                        egui::RichText::new("RX 560 Edition  •  Rust Launcher")
                            .size(12.0)
                            .color(egui::Color32::from_rgb(159, 176, 199)),
                    );
                    ui.label(
                        egui::RichText::new(self.hardware.summary())
                            .size(11.0)
                            .color(egui::Color32::from_rgb(139, 185, 254)),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Open Launcher Folder").clicked() {
                        self.open_launcher_folder();
                    }
                    if ui.button("Save Settings").clicked() {
                        self.save_settings();
                    }
                    if ui.button("Auto-Detect PC").clicked() {
                        self.auto_detect_pc();
                    }
                    if ui.button("System Check & Guide").clicked() {
                        self.show_system_guide = true;
                    }
                });
            });

            ui.add_space(6.0);
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("LIVE SYSTEM MONITOR")
                            .strong()
                            .color(egui::Color32::from_rgb(139, 185, 254)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new("refreshes about every 1 second")
                                .small()
                                .color(egui::Color32::from_rgb(159, 176, 199)),
                        );
                    });
                });

                let ram_total = self.hardware.ram_gb;
                let ram_available = self.hardware.available_ram_gb;
                let ram_used = (ram_total - ram_available).max(0.0);
                let ram_fraction = if ram_total > 0.0 {
                    (ram_used / ram_total).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };

                let commit_limit = self.hardware.commit_limit_gb;
                let commit_available = self.hardware.available_commit_gb;
                let commit_used = (commit_limit - commit_available).max(0.0);
                let commit_fraction = if commit_limit > 0.0 {
                    (commit_used / commit_limit).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };

                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("Physical RAM").strong());
                        if ram_total > 0.0 {
                            ui.label(format!("{ram_used:.1} / {ram_total:.1} GB used"));
                            ui.add(
                                egui::ProgressBar::new(ram_fraction)
                                    .text(format!("{:.0}% used", ram_fraction * 100.0)),
                            );
                            ui.label(
                                egui::RichText::new(format!("{ram_available:.1} GB available"))
                                    .small()
                                    .color(egui::Color32::from_rgb(159, 176, 199)),
                            );
                        } else {
                            ui.label("Not available");
                        }
                    });

                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("System commit").strong());
                        if commit_limit > 0.0 {
                            ui.label(format!("{commit_used:.1} / {commit_limit:.1} GB committed"));
                            ui.add(
                                egui::ProgressBar::new(commit_fraction)
                                    .text(format!("{:.0}% committed", commit_fraction * 100.0)),
                            );
                            ui.label(
                                egui::RichText::new(format!("{commit_available:.1} GB available"))
                                    .small()
                                    .color(egui::Color32::from_rgb(159, 176, 199)),
                            );
                        } else {
                            ui.label("Not available");
                        }
                    });

                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("Active page file").strong());
                        ui.label(format!("{:.1} GB currently active", self.hardware.page_file_gb));
                        ui.label(
                            egui::RichText::new("Configured maximum may be higher")
                                .small()
                                .color(egui::Color32::from_rgb(159, 176, 199)),
                        );
                    });

                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("VIctory process").strong());
                        match self.runtime_private_bytes {
                            Some(bytes) => {
                                ui.label(format!("{:.2} GB private memory", bytes as f64 / 1_073_741_824.0));
                            }
                            None if self.child.is_some() => {
                                ui.label("Reading process memory...");
                            }
                            None => {
                                ui.label("Not running");
                            }
                        }
                        ui.label(
                            egui::RichText::new("System RAM includes the whole PC and game")
                                .small()
                                .color(egui::Color32::from_rgb(159, 176, 199)),
                        );
                    });

                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("CPU usage").strong());
                        match self.cpu_usage_percent {
                            Some(percent) => {
                                let fraction = (percent / 100.0).clamp(0.0, 1.0);
                                ui.label(format!("{percent:.0}% total CPU"));
                                ui.add(
                                    egui::ProgressBar::new(fraction)
                                        .text(format!("{percent:.0}%")),
                                );
                            }
                            None => {
                                ui.label("Collecting first sample...");
                            }
                        }
                        ui.label(
                            egui::RichText::new("All logical processors")
                                .small()
                                .color(egui::Color32::from_rgb(159, 176, 199)),
                        );
                    });
                });

                ui.label(
                    egui::RichText::new("GPU entries show detected dedicated-memory capacity, not live VRAM usage. VIctory process memory is reported separately; total system RAM includes all processes.")
                        .small()
                        .color(egui::Color32::from_rgb(210, 153, 34)),
                );
            });

            ui.add_space(8.0);
            ui.group(|ui| {
                ui.label(
                    egui::RichText::new("Quick Presets:")
                        .strong()
                        .color(egui::Color32::from_rgb(139, 185, 254)),
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button("RX 560 Safe").clicked() {
                        self.apply_preset("RX 560 Safe");
                    }
                    if ui.button("Maximum Saving").clicked() {
                        self.apply_preset("Maximum Saving");
                    }
                    if ui.button("More Detail").clicked() {
                        self.apply_preset("More Detail");
                    }
                });
            });

            egui::ScrollArea::vertical()
                .max_height(435.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.group(|ui| {
                        ui.label(egui::RichText::new("Game Location").strong().color(egui::Color32::from_rgb(139, 185, 254)));
                        ui.horizontal(|ui| {
                            ui.label("Game EXE:");
                            ui.add(egui::TextEdit::singleline(&mut self.settings.game_exe).desired_width(470.0));
                            if ui.button("Browse Folder...").clicked() {
                                self.pick_game_folder();
                            }
                            if ui.button("Pick .exe...").clicked() {
                                self.pick_game_exe();
                            }
                        });
                        let game_path = PathBuf::from(self.settings.game_exe.trim());
                        if game_path.is_file() {
                            ui.colored_label(egui::Color32::LIGHT_GREEN, "Game executable found.");
                        } else {
                            ui.colored_label(egui::Color32::YELLOW, "Select the folder containing game_scarlett_master.exe.");
                        }
                    });

                    ui.group(|ui| {
                        ui.label(egui::RichText::new("Runtime and Lossless Scaling").strong().color(egui::Color32::from_rgb(139, 185, 254)));
                        ui.horizontal(|ui| {
                            ui.label("VIctory runtime:");
                            ui.add(egui::TextEdit::singleline(&mut self.settings.runtime_exe).desired_width(470.0));
                            if ui.button("Browse Runtime...").clicked() {
                                self.pick_runtime_exe();
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Lossless Scaling:");
                            ui.add(egui::TextEdit::singleline(&mut self.settings.lossless_scaling_exe).desired_width(470.0));
                            if ui.button("Browse .exe...").clicked() {
                                self.pick_lossless_scaling_exe();
                            }
                            if ui.button("Launch LS").clicked() {
                                self.open_lossless_scaling();
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Preferred GPU hint in LS:");
                            egui::ComboBox::from_id_salt("ls_gpu_hint")
                                .selected_text(self.settings.ls_gpu_hint.as_str())
                                .width(300.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.settings.ls_gpu_hint, "Auto".into(), "Auto");
                                    for gpu in &self.hardware.gpus {
                                        ui.selectable_value(
                                            &mut self.settings.ls_gpu_hint,
                                            gpu.name.clone(),
                                            gpu.name.as_str(),
                                        );
                                    }
                                });
                            ui.label(
                                egui::RichText::new("Manual setting inside Lossless Scaling")
                                    .small()
                                    .color(egui::Color32::from_rgb(159, 176, 199)),
                            );
                        });
                        if self.hardware.vega_adapter_name().is_some() {
                            ui.colored_label(
                                egui::Color32::LIGHT_GREEN,
                                "Radeon Vega 11 detected. Select it as Preferred GPU in Lossless Scaling for a dual-GPU test.",
                            );
                        } else {
                            ui.colored_label(
                                egui::Color32::YELLOW,
                                "Vega 11 was not detected in the Windows display-adapter registry.",
                            );
                        }
                    });

                    ui.group(|ui| {
                        ui.label(egui::RichText::new("Display, GPU and Memory Settings").strong().color(egui::Color32::from_rgb(139, 185, 254)));
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Primary GPU:");
                            egui::ComboBox::from_id_salt("adapter-list")
                                .selected_text(if self.settings.adapter == "Auto (Primary GPU)" { "Auto (Primary GPU)" } else { self.settings.adapter.as_str() })
                                .width(180.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.settings.adapter, "Auto (Primary GPU)".into(), "Auto (Primary GPU)");
                                    for gpu in &self.hardware.gpus {
                                        ui.selectable_value(&mut self.settings.adapter, gpu.name.clone(), gpu.name.as_str());
                                    }
                                });
                            setting_combo(ui, "console", "Console:", &mut self.settings.console, &["series-s", "series-x"]);
                        });
                        ui.horizontal_wrapped(|ui| {
                            setting_combo(ui, "output", "Output:", &mut self.settings.output, &["1280x720", "1664x936", "1920x1080", "2560x1440"]);
                            setting_combo(ui, "scale", "Render Scale:", &mut self.settings.render_scale, &["0.5", "0.6", "0.67", "0.75", "0.85", "1.0"]);
                            setting_combo(ui, "upscaler", "Upscaler:", &mut self.settings.upscaler, &["6 (FSR)", "7", "Off"]);
                        });
                        ui.separator();
                        ui.separator();
                        ui.label(egui::RichText::new("Native VIctory Frame Generation").strong());
                        ui.horizontal_wrapped(|ui| {
                            setting_combo(ui, "native_fg", "Frame Generation:", &mut self.settings.frame_generation, &["Off", "2x", "3x"]);
                            setting_combo(ui, "native_fg_device", "Compute device:", &mut self.settings.frame_generation_device, &["same", "secondary"]);
                        });
                        if self.settings.frame_generation_device == "secondary" {
                            ui.horizontal(|ui| {
                                ui.label("Secondary adapter:");
                                egui::ComboBox::from_id_salt("native_fg_adapter")
                                    .selected_text(self.settings.frame_generation_secondary_gpu.as_str())
                                    .width(260.0)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut self.settings.frame_generation_secondary_gpu, "Auto".into(), "Auto (runtime chooses)");
                                        let primary_name = if self.settings.adapter == "Auto (Primary GPU)" {
                                            self.hardware.gpus.iter().find(|gpu| !gpu.likely_integrated).map(|gpu| gpu.name.as_str()).unwrap_or("")
                                        } else {
                                            self.settings.adapter.as_str()
                                        };
                                        for gpu in &self.hardware.gpus {
                                            if !gpu.name.eq_ignore_ascii_case(primary_name) {
                                                ui.selectable_value(
                                                    &mut self.settings.frame_generation_secondary_gpu,
                                                    gpu.name.clone(),
                                                    gpu.name.as_str(),
                                                );
                                            }
                                        }
                                    });
                            });
                        }
                        ui.label(
                            egui::RichText::new("Same GPU uses VIctory_IGPU_FG_DEVICE=same. Secondary mode can select a Vega 11. This is separate from Lossless Scaling.")
                                .small()
                                .color(egui::Color32::from_rgb(159, 176, 199)),
                        );
                        if self.settings.frame_generation != "Off" && !self.settings.lossless_scaling_exe.trim().is_empty() {
                            ui.colored_label(egui::Color32::YELLOW, "Choose only one frame-generation system per run: native VIctory FG or Lossless Scaling FG.");
                        }

                        ui.label(egui::RichText::new("Texture and memory safeguards").strong());
                        ui.horizontal_wrapped(|ui| {
                            egui::ComboBox::from_id_salt("texture_max")
                                .selected_text(if self.settings.texture_max == 0 { "Texture size: Uncapped".to_string() } else { format!("Texture size: {} px", self.settings.texture_max) })
                                .show_ui(ui, |ui| {
                                    for value in [256_u32, 512, 1024, 0] {
                                        let label = if value == 0 { String::from("Uncapped") } else { format!("{value} px") };
                                        ui.selectable_value(&mut self.settings.texture_max, value, label);
                                    }
                                });
                            egui::ComboBox::from_id_salt("pool_block")
                                .selected_text(format!("Pool block: {} MB", self.settings.pool_block_mb))
                                .show_ui(ui, |ui| {
                                    for value in [8_u32, 16, 32, 64] {
                                        ui.selectable_value(&mut self.settings.pool_block_mb, value, format!("{value} MB"));
                                    }
                                });
                            egui::ComboBox::from_id_salt("l0_max")
                                .selected_text(format!("L0 overflow: {} MB", self.settings.l0_max_mb))
                                .show_ui(ui, |ui| {
                                    for value in [1024_u32, 1536, 2048, 2560, 4096] {
                                        ui.selectable_value(&mut self.settings.l0_max_mb, value, format!("{value} MB"));
                                    }
                                });
                        });
                        ui.label(
                            egui::RichText::new("These are VIctory runtime allocation controls, not a hard Windows-wide VRAM cap.")
                                .small()
                                .color(egui::Color32::from_rgb(210, 153, 34)),
                        );
                    });

                    ui.group(|ui| {
                        ui.label(egui::RichText::new("Performance and HUD Options").strong().color(egui::Color32::from_rgb(139, 185, 254)));
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut self.settings.placed_order, "Placed Order Sync Optimization");
                            ui.checkbox(&mut self.settings.texture_pool, "Texture Pool");
                            ui.checkbox(&mut self.settings.fast_mode, "Fast Command Submission");
                            ui.checkbox(&mut self.settings.show_panel, "Show Compact HUD");
                            ui.checkbox(&mut self.settings.save_log, "Save Log File");
                            ui.checkbox(&mut self.settings.sound, "Enable game audio");
                            ui.checkbox(&mut self.settings.memory_watchdog, "Memory watchdog (recommended)");
                        });
                        ui.horizontal(|ui| {
                            ui.label("Mesh Batch Size:");
                            ui.add(egui::Slider::new(&mut self.settings.mesh_batch, 1..=16));
                            ui.label("Ambient Light:");
                            ui.add(egui::TextEdit::singleline(&mut self.settings.ambient).desired_width(70.0));
                        });
                        if self.settings.memory_watchdog {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Stop above private memory:");
                                egui::ComboBox::from_id_salt("watchdog_max_private")
                                    .selected_text(format!("{} GB", self.settings.watchdog_max_private_gb))
                                    .show_ui(ui, |ui| {
                                        for value in [24_u32, 25, 26, 27, 28, 29, 30] {
                                            ui.selectable_value(&mut self.settings.watchdog_max_private_gb, value, format!("{value} GB"));
                                        }
                                    });
                                ui.label("Keep at least:");
                                egui::ComboBox::from_id_salt("watchdog_min_free")
                                    .selected_text(format!("{:.1} GB RAM free", self.settings.watchdog_min_free_ram_gb))
                                    .show_ui(ui, |ui| {
                                        for value in [1.0_f64, 1.5, 2.0, 2.5, 3.0] {
                                            ui.selectable_value(&mut self.settings.watchdog_min_free_ram_gb, value, format!("{value:.1} GB"));
                                        }
                                    });
                            });
                            ui.label(
                                egui::RichText::new("The watchdog checks every 2 seconds and stops the VIctory runtime if either limit is crossed.")
                                    .small()
                                    .color(egui::Color32::from_rgb(159, 176, 199)),
                            );
                        } else {
                            ui.colored_label(egui::Color32::YELLOW, "Warning: disabling the watchdog can let Windows run out of memory and freeze.");
                        }
                    });
                });

            ui.group(|ui| {
                ui.label(egui::RichText::new("Live Output").strong().color(egui::Color32::from_rgb(139, 185, 254)));
                egui::ScrollArea::vertical()
                    .max_height(135.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.logs {
                            ui.label(
                                egui::RichText::new(line)
                                    .monospace()
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(201, 209, 217)),
                            );
                        }
                    });
            });

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&self.status).strong().color(egui::Color32::from_rgb(159, 176, 199)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("PLAY").clicked() && self.child.is_none() {
                        self.play_game();
                    }
                    if ui.button("STOP").clicked() {
                        self.stop_engine();
                    }
                    if ui.button("Prepare Shaders").clicked() && self.child.is_none() {
                        self.prepare_shaders();
                    }
                    if ui.button("Clear Log").clicked() {
                        self.logs.clear();
                    }
                });
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 820.0])
            .with_min_inner_size([820.0, 640.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Old Wolf RX560",
        options,
        Box::new(|cc| Ok(Box::new(LauncherApp::new(cc)))),
    )
}
