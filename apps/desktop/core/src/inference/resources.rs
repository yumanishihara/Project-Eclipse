//! Memory monitoring and the decision to suspend or resume AI.
//!
//! Decisions use measured memory only. No application is recognized by name.

use super::Device;
use crate::model::{BackendMode, ResourceConfig};
use serde::Serialize;
use std::time::Duration;
use tokio::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemorySample {
    pub ram_total_mib: u64,
    pub ram_available_mib: u64,
    /// Free dedicated memory of the main GPU, if the platform reports it.
    pub vram_free_mib: Option<u64>,
    pub vram_total_mib: Option<u64>,
}

/// Implemented per platform. Tests and future platforms provide their own.
pub trait ResourceMonitor: Send + Sync {
    fn sample(&self) -> MemorySample;
}

/// RAM for the context and working buffers besides the model file.
const CONTEXT_OVERHEAD_MIB: u64 = 512;
/// A GPU with less free memory is not worth the transfers.
const MIN_USEFUL_VRAM_MIB: u64 = 1024;

/// The backends worth trying at the moment, best first, or the reason why there are none.
pub fn plan(
    mode: BackendMode,
    config: &ResourceConfig,
    model_mib: u64,
    memory: &MemorySample,
    devices: &[Device],
) -> Result<Vec<BackendMode>, String> {
    let fits = |needed: u64| memory.ram_available_mib >= needed + config.ram_floor_mib;
    let cpu_need = model_mib + CONTEXT_OVERHEAD_MIB;
    let gpu = devices.iter().any(|device| {
        let needed = if is_integrated(&device.name) {
            // Memory of an integrated GPU is ordinary RAM, so the whole model counts.
            cpu_need
        } else {
            // Layers that do not fit on the GPU stay in RAM.
            let spill = (cpu_need + config.vram_margin_mib).saturating_sub(device.free_mib);
            (config.gpu_ram_overhead_mib + spill).min(cpu_need)
        };
        device.free_mib >= MIN_USEFUL_VRAM_MIB + config.vram_margin_mib && fits(needed)
    });
    let mut backends = Vec::new();
    if gpu && mode != BackendMode::Cpu {
        backends.push(BackendMode::Gpu);
    }
    if mode != BackendMode::Gpu && fits(cpu_need) {
        backends.push(BackendMode::Cpu);
    }
    if !backends.is_empty() {
        return Ok(backends);
    }
    Err(match mode {
        BackendMode::Gpu if devices.is_empty() => "No compatible GPU was found.".into(),
        BackendMode::Gpu => "There is not enough free GPU memory or RAM for the model.".into(),
        _ => format!(
            "There is not enough free memory: about {} MB needed, {} MB available.",
            cpu_need + config.ram_floor_mib,
            memory.ram_available_mib
        ),
    })
}

fn is_integrated(name: &str) -> bool {
    let name = name.to_lowercase();
    let intel_integrated = name.contains("intel") && !name.contains("arc(tm) a") && !name.contains("arc(tm) b");
    let radeon_integrated = name.contains("radeon")
        && (name.contains("radeon(tm) graphics")
            || name.contains("vega")
            // Radeon 780M, 860M: integrated. Radeon RX 7600M: dedicated.
            || (!name.contains("rx") && name.split_whitespace().any(|word| {
                word.len() == 4 && word.ends_with('m') && word[..3].chars().all(|c| c.is_ascii_digit())
            })));
    intel_integrated || radeon_integrated || name.contains("apple") || name.contains("adreno")
}

/// Reports pressure only after a limit was exceeded for the configured time, so a
/// short peak does not unload the model.
#[derive(Default)]
pub struct PressureGauge {
    since: Option<Instant>,
}

impl PressureGauge {
    pub fn update(
        &mut self,
        config: &ResourceConfig,
        memory: &MemorySample,
        uses_gpu: bool,
        now: Instant,
    ) -> Option<String> {
        let reason = if memory.ram_available_mib < config.ram_floor_mib {
            Some("Your computer is low on memory.")
        } else if uses_gpu && memory.vram_free_mib.is_some_and(|free| free < config.vram_floor_mib) {
            Some("Another application needs the graphics memory.")
        } else {
            None
        };
        let Some(reason) = reason else {
            self.since = None;
            return None;
        };
        let since = *self.since.get_or_insert(now);
        (now - since >= Duration::from_secs(config.sustained_seconds.into())).then(|| reason.to_string())
    }

    pub fn reset(&mut self) {
        self.since = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory(ram: u64) -> MemorySample {
        MemorySample { ram_total_mib: 16000, ram_available_mib: ram, vram_free_mib: None, vram_total_mib: None }
    }

    fn device(name: &str, free: u64) -> Device {
        Device { id: "Vulkan0".into(), name: name.into(), total_mib: 8000, free_mib: free }
    }

    #[test]
    fn plan_prefers_gpu_and_falls_back_to_cpu() {
        let config = ResourceConfig::default();
        let gpu = [device("NVIDIA GeForce RTX 4060", 7000)];
        let auto = |ram, devices: &[Device]| plan(BackendMode::Auto, &config, 3200, &memory(ram), devices);
        assert_eq!(auto(8000, &gpu), Ok(vec![BackendMode::Gpu, BackendMode::Cpu]));
        assert_eq!(auto(3000, &gpu), Ok(vec![BackendMode::Gpu]));
        assert_eq!(auto(8000, &[]), Ok(vec![BackendMode::Cpu]));
        assert!(auto(2000, &gpu).is_err());
        assert_eq!(auto(8000, &[device("NVIDIA GeForce RTX 4060", 500)]), Ok(vec![BackendMode::Cpu]));
    }

    #[test]
    fn integrated_gpus_need_ram_for_the_whole_model() {
        let config = ResourceConfig::default();
        let gpu = [device("AMD Radeon(TM) 860M Graphics", 7000)];
        assert!(plan(BackendMode::Auto, &config, 3200, &memory(3000), &gpu).is_err());
        assert!(plan(BackendMode::Gpu, &config, 3200, &memory(8000), &gpu).is_ok());
        for name in [
            "Intel(R) Iris(R) Xe Graphics",
            "Intel(R) UHD Graphics 770",
            "AMD Radeon(TM) Graphics",
            "AMD Radeon 780M Graphics",
        ] {
            assert!(is_integrated(name), "{name}");
        }
        for name in ["NVIDIA GeForce RTX 4060 Laptop GPU", "AMD Radeon RX 7600M XT", "Intel(R) Arc(TM) A770 Graphics"] {
            assert!(!is_integrated(name), "{name}");
        }
    }

    #[test]
    fn explicit_modes_are_respected() {
        let config = ResourceConfig::default();
        let gpu = [device("NVIDIA GeForce RTX 4060", 7000)];
        assert_eq!(plan(BackendMode::Cpu, &config, 3200, &memory(8000), &gpu), Ok(vec![BackendMode::Cpu]));
        assert!(plan(BackendMode::Gpu, &config, 3200, &memory(8000), &[]).unwrap_err().contains("No compatible GPU"));
    }

    #[tokio::test(start_paused = true)]
    async fn only_sustained_pressure_counts() {
        let config = ResourceConfig::default();
        let mut gauge = PressureGauge::default();
        assert!(gauge.update(&config, &memory(100), false, Instant::now()).is_none());
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(gauge.update(&config, &memory(100), false, Instant::now()).is_none());
        assert!(gauge.update(&config, &memory(5000), false, Instant::now()).is_none());
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(gauge.update(&config, &memory(100), false, Instant::now()).is_none());
        tokio::time::advance(Duration::from_secs(6)).await;
        assert!(gauge.update(&config, &memory(100), false, Instant::now()).is_some());
        let mut low_vram = memory(5000);
        low_vram.vram_free_mib = Some(10);
        gauge.reset();
        gauge.update(&config, &low_vram, true, Instant::now());
        tokio::time::advance(Duration::from_secs(6)).await;
        assert!(gauge.update(&config, &low_vram, false, Instant::now()).is_none());
    }
}
