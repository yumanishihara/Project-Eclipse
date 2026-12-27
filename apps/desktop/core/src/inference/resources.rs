//! Memory monitoring and the decision to suspend or resume AI.
//!
//! Decisions use measured memory only. No application is recognized by name.

use super::{Device, DeviceReport};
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

/// RAM for the program, the context and working buffers besides the model file. Measured:
/// 843 MiB with a model of the size of Qwen3.5-4B Q4_K_M on the CPU.
const CONTEXT_OVERHEAD_MIB: u64 = 896;
/// A GPU with less free memory is not worth the transfers.
const MIN_USEFUL_VRAM_MIB: u64 = 1024;
/// Usually CUDA and Vulkan on the same GPU. More would only delay the CPU fallback.
const MAX_GPU_ATTEMPTS: usize = 2;

/// The ways to start the model that are worth trying at the moment.
#[derive(Debug, PartialEq)]
pub struct Plan {
    /// The GPUs to try, best first. `None` stands for the CPU alone.
    pub attempts: Vec<Option<Device>>,
    /// What the user should know about the choice, for example why no GPU is used.
    pub note: Option<String>,
}

/// Prefers the GPU and always offers the CPU as a fallback if the model fits into RAM.
/// An error explains why the model cannot run at all at the moment.
pub fn plan(
    mode: BackendMode,
    config: &ResourceConfig,
    model_mib: u64,
    memory: &MemorySample,
    report: &DeviceReport,
) -> Result<Plan, String> {
    let fits_in_ram = |needed: u64| memory.ram_available_mib >= needed + config.ram_floor_mib;
    let cpu_need = model_mib + CONTEXT_OVERHEAD_MIB;
    let mut attempts = Vec::new();
    let mut note = None;
    if mode != BackendMode::Cpu {
        let mut devices: Vec<&Device> = report.devices.iter().collect();
        // A dedicated GPU before an integrated one, and CUDA before another way to use the same GPU.
        devices.sort_by_key(|device| {
            (is_integrated(&device.name), !device.id.starts_with("CUDA"), std::cmp::Reverse(device.free_mib))
        });
        for device in devices {
            // Layers that do not fit on the GPU stay in RAM.
            let spill = (cpu_need + config.vram_margin_mib).saturating_sub(device.free_mib);
            let needed = if is_integrated(&device.name) {
                // Memory of an integrated GPU is ordinary RAM, so the whole model counts.
                cpu_need
            } else {
                (config.gpu_ram_overhead_mib + spill).min(cpu_need)
            };
            if device.free_mib >= MIN_USEFUL_VRAM_MIB + config.vram_margin_mib && fits_in_ram(needed) {
                attempts.push(Some(device.clone()));
            }
        }
        attempts.truncate(MAX_GPU_ATTEMPTS);
        if attempts.is_empty() {
            note = match report.devices.is_empty() {
                true if report.problem.is_some() => report.problem.clone(),
                // Nothing to report if the user did not ask for the GPU.
                true => (mode == BackendMode::Gpu).then(|| "No compatible GPU was found.".into()),
                false => Some("There is not enough free memory to use the GPU.".into()),
            };
        }
    }
    if fits_in_ram(cpu_need) {
        attempts.push(None);
    }
    if attempts.is_empty() {
        let reason = format!(
            "There is not enough free memory: about {} MB needed, {} MB available.",
            cpu_need + config.ram_floor_mib,
            memory.ram_available_mib
        );
        return Err(note.map_or(reason.clone(), |note| format!("{note} {reason}")));
    }
    Ok(Plan { attempts, note })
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

    fn device(id: &str, name: &str, free: u64) -> Device {
        Device { id: id.into(), name: name.into(), total_mib: 8000, free_mib: free }
    }

    fn found(devices: &[Device]) -> DeviceReport {
        DeviceReport { devices: devices.to_vec(), problem: None }
    }

    /// The chosen devices in order, for example "CUDA0 CPU".
    fn order(plan: Result<Plan, String>) -> String {
        let name = |attempt: &Option<Device>| attempt.as_ref().map_or("CPU".into(), |device| device.id.clone());
        plan.map(|plan| plan.attempts.iter().map(name).collect::<Vec<_>>().join(" ")).unwrap_or("none".into())
    }

    const RTX: &str = "NVIDIA GeForce RTX 5050";

    #[test]
    fn plan_prefers_gpu_and_falls_back_to_cpu() {
        let config = ResourceConfig::default();
        let gpu = [device("CUDA0", RTX, 7000)];
        for mode in [BackendMode::Auto, BackendMode::Gpu] {
            let plan = |ram, devices: &[Device]| order(plan(mode, &config, 3200, &memory(ram), &found(devices)));
            assert_eq!(plan(8000, &gpu), "CUDA0 CPU");
            assert_eq!(plan(3000, &gpu), "CUDA0");
            assert_eq!(plan(8000, &[]), "CPU");
            assert_eq!(plan(2000, &gpu), "none");
            assert_eq!(plan(8000, &[device("CUDA0", RTX, 500)]), "CPU");
        }
        assert_eq!(order(plan(BackendMode::Cpu, &config, 3200, &memory(8000), &found(&gpu))), "CPU");
    }

    #[test]
    fn the_best_gpu_comes_first() {
        let config = ResourceConfig::default();
        let devices = [
            device("Vulkan0", "AMD Radeon(TM) 860M Graphics", 12000),
            device("Vulkan1", RTX, 7100),
            device("CUDA0", RTX, 7000),
        ];
        let plan = |devices: &[Device]| plan(BackendMode::Auto, &config, 2800, &memory(9000), &found(devices)).unwrap();
        assert_eq!(order(Ok(plan(&devices))), "CUDA0 Vulkan1 CPU");
        assert_eq!(order(Ok(plan(&devices[..2]))), "Vulkan1 Vulkan0 CPU");
    }

    #[test]
    fn the_user_learns_why_the_gpu_is_not_used() {
        let config = ResourceConfig::default();
        let note = |mode, report: &DeviceReport| plan(mode, &config, 3200, &memory(8000), report).unwrap().note;
        let broken = DeviceReport { devices: vec![], problem: Some("The runtime has no GPU support.".into()) };
        assert_eq!(note(BackendMode::Auto, &found(&[])), None);
        assert!(note(BackendMode::Gpu, &found(&[])).unwrap().contains("No compatible GPU"));
        assert_eq!(note(BackendMode::Auto, &broken), broken.problem);
        assert_eq!(note(BackendMode::Cpu, &broken), None);
        assert!(note(BackendMode::Auto, &found(&[device("CUDA0", RTX, 500)])).unwrap().contains("not enough"));
        let error = plan(BackendMode::Gpu, &config, 3200, &memory(1000), &broken).unwrap_err();
        assert!(error.contains("no GPU support") && error.contains("1000 MB available"));
    }

    #[test]
    fn integrated_gpus_need_ram_for_the_whole_model() {
        let config = ResourceConfig::default();
        let gpu = found(&[device("Vulkan0", "AMD Radeon(TM) 860M Graphics", 7000)]);
        assert!(plan(BackendMode::Auto, &config, 3200, &memory(3000), &gpu).is_err());
        assert_eq!(order(plan(BackendMode::Gpu, &config, 3200, &memory(8000), &gpu)), "Vulkan0 CPU");
        for name in [
            "Intel(R) Iris(R) Xe Graphics",
            "Intel(R) UHD Graphics 770",
            "AMD Radeon(TM) Graphics",
            "AMD Radeon 780M Graphics",
        ] {
            assert!(is_integrated(name), "{name}");
        }
        for name in
            [RTX, "NVIDIA GeForce RTX 4060 Laptop GPU", "AMD Radeon RX 7600M XT", "Intel(R) Arc(TM) A770 Graphics"]
        {
            assert!(!is_integrated(name), "{name}");
        }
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
