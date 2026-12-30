use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub game_exe: String,
    pub runtime_exe: String,
    pub lossless_scaling_exe: String,
    pub adapter: String,
    pub ls_gpu_hint: String,
    pub console: String,
    pub output: String,
    pub render_scale: String,
    pub upscaler: String,
    pub texture_max: u32,
    pub pool_block_mb: u32,
    pub l0_max_mb: u32,
    pub mesh_batch: u32,
    pub ambient: String,
    pub placed_order: bool,
    pub texture_pool: bool,
    pub fast_mode: bool,
    pub show_panel: bool,
    pub save_log: bool,
    pub sound: bool,
    pub memory_watchdog: bool,
    pub watchdog_max_private_gb: u32,
    pub watchdog_min_free_ram_gb: f64,
    pub frame_generation: String,
    pub frame_generation_device: String,
    pub frame_generation_secondary_gpu: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            game_exe: String::new(),
            runtime_exe: String::new(),
            lossless_scaling_exe: String::new(),
            adapter: "Auto (Primary GPU)".into(),
            ls_gpu_hint: "Auto".into(),
            console: "series-s".into(),
            output: "1280x720".into(),
            render_scale: "0.5".into(),
            upscaler: "6 (FSR)".into(),
            texture_max: 512,
            pool_block_mb: 8,
            // Conservative starting point for a 4 GB GPU and 16 GB system RAM.
            l0_max_mb: 1536,
            mesh_batch: 8,
            ambient: "0.6".into(),
            placed_order: true,
            texture_pool: true,
            fast_mode: true,
            show_panel: true,
            save_log: true,
            sound: false,
            memory_watchdog: true,
            watchdog_max_private_gb: 27,
            watchdog_min_free_ram_gb: 1.5,
            frame_generation: "Off".into(),
            frame_generation_device: "secondary".into(),
            frame_generation_secondary_gpu: "Auto".into(),
        }
    }
}

pub fn settings_path() -> PathBuf {
    let base = env::var_os("LOCALAPPDATA")
        .or_else(|| env::var_os("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    base.join("OldWolfRX560").join("settings.json")
}

pub fn load() -> Settings {
    fs::read_to_string(settings_path())
        .ok()
        .and_then(|contents| serde_json::from_str::<Settings>(&contents).ok())
        .unwrap_or_default()
}

pub fn save(settings: &Settings) -> Result<(), String> {
    let path = settings_path();
    let parent = path.parent().ok_or("Could not determine settings folder")?;
    fs::create_dir_all(parent).map_err(|e| format!("Could not create settings folder: {e}"))?;
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Could not serialize settings: {e}"))?;
    fs::write(path, json).map_err(|e| format!("Could not save settings: {e}"))
}
