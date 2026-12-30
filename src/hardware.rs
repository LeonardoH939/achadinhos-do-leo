use sysinfo::System;

#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub name: String,
    pub vram_gb: Option<f64>,
    pub likely_integrated: bool,
}

#[derive(Debug, Clone)]
pub struct HardwareInfo {
    pub ram_gb: f64,
    pub logical_threads: usize,
    pub gpus: Vec<GpuInfo>,
}

pub fn detect() -> HardwareInfo {
    let mut system = System::new_all().or_else(|_| System::new()).ok();
    let ram_gb = if let Some(system) = system.as_mut() {
        system.refresh_memory();
        system.total_memory() as f64 / 1_073_741_824.0
    } else {
        0.0
    };
    let logical_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    HardwareInfo {
        ram_gb,
        logical_threads,
        gpus: detect_gpus(),
    }
}

#[cfg(windows)]
fn detect_gpus() -> Vec<GpuInfo> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};

    const DISPLAY_CLASS: &str =
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(class_key) = hklm.open_subkey(DISPLAY_CLASS) else {
        return Vec::new();
    };

    let mut gpus = Vec::new();
    for subkey_name in class_key.enum_keys().flatten() {
        // Display adapters are normally stored in numbered keys such as 0000.
        if subkey_name.len() != 4 || !subkey_name.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }

        let Ok(adapter_key) = class_key.open_subkey(&subkey_name) else {
            continue;
        };
        let name: String = adapter_key.get_value("DriverDesc").unwrap_or_default();
        if name.trim().is_empty() || name.to_ascii_lowercase().contains("microsoft basic") {
            continue;
        }

        let bytes = adapter_key
            .get_value::<u64, _>("HardwareInformation.qwMemorySize")
            .ok()
            .or_else(|| {
                adapter_key
                    .get_value::<u32, _>("HardwareInformation.MemorySize")
                    .ok()
                    .map(u64::from)
            });

        let vram_gb = bytes
            .filter(|value| *value > 0)
            .map(|value| value as f64 / 1_073_741_824.0);

        let lower = name.to_ascii_lowercase();
        let likely_integrated = lower.contains("vega")
            || lower.contains("apu")
            || lower.contains("integrated")
            || lower.contains("uhd graphics")
            || lower.contains("iris");

        if !gpus.iter().any(|gpu: &GpuInfo| gpu.name.eq_ignore_ascii_case(&name)) {
            gpus.push(GpuInfo {
                name,
                vram_gb,
                likely_integrated,
            });
        }
    }

    gpus.sort_by(|a, b| {
        a.likely_integrated
            .cmp(&b.likely_integrated)
            .then_with(|| a.name.cmp(&b.name))
    });
    gpus
}

#[cfg(not(windows))]
fn detect_gpus() -> Vec<GpuInfo> {
    Vec::new()
}

impl HardwareInfo {
    pub fn summary(&self) -> String {
        let gpu_text = if self.gpus.is_empty() {
            "GPU adapters not detected".to_string()
        } else {
            self.gpus
                .iter()
                .map(|gpu| {
                    let memory = gpu
                        .vram_gb
                        .map(|v| format!(" ({v:.1} GB reported)"))
                        .unwrap_or_default();
                    format!("{}{}", gpu.name, memory)
                })
                .collect::<Vec<_>>()
                .join(" | ")
        };

        format!(
            "{:.1} GB RAM  |  {} logical threads  |  {}",
            self.ram_gb, self.logical_threads, gpu_text
        )
    }

    pub fn has_4gb_or_less_gpu(&self) -> bool {
        self.gpus
            .iter()
            .filter_map(|gpu| gpu.vram_gb)
            .any(|vram| vram <= 4.5)
    }

    pub fn vega_adapter_name(&self) -> Option<String> {
        self.gpus
            .iter()
            .find(|gpu| {
                let name = gpu.name.to_ascii_lowercase();
                name.contains("vega 11") || name.contains("radeon vega")
            })
            .map(|gpu| gpu.name.clone())
    }
}
