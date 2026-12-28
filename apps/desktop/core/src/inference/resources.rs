//! Memory monitoring and the decision to suspend or resume AI.
//!
//! Decisions use measured memory only. No application is recognized by name.

use super::{Attempt, Device, DeviceReport, Layout};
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
/// GPU memory besides the weights: driver, context and working buffers. Ollama took 741 MiB
/// with Qwen3.5-4B and 4096 tokens on an RTX 5050 (evaluations/results).
const GPU_WORK_MIB: u64 = 768;
/// A GPU that can hold less of the model than this is not worth the transfers.
const MIN_USEFUL_VRAM_MIB: u64 = 512;
/// Usually CUDA and Vulkan on the same GPU, and a share with the CPU.
const MAX_GPU_ATTEMPTS: usize = 3;

/// The ways to start the model that are worth trying at the moment, best first.
#[derive(Debug, PartialEq)]
pub struct Plan {
    pub attempts: Vec<Attempt>,
    /// What the user should know about the choice, for example why no GPU is used.
    pub note: Option<String>,
}

/// Why the model cannot be started.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// It may work later without any change, when more memory is free.
    Memory(String),
    /// No usable GPU.
    Hardware(String),
}

/// What [`plan`] needs to know about the model and its settings.
pub struct Request<'a> {
    pub mode: BackendMode,
    pub resources: &'a ResourceConfig,
    pub model_mib: u64,
    pub layout: Layout,
    pub context_tokens: u32,
    /// Fixed by the user.
    pub gpu_layers: Option<u32>,
    pub whole_model_supported: bool,
}

/// Compares every way to run the model with the memory it uses: RAM for the part on the
/// CPU, dedicated GPU memory for the part on the GPU. `Gpu` never includes the CPU alone.
pub fn plan(request: &Request, memory: &MemorySample, report: &DeviceReport) -> Result<Plan, Refusal> {
    let floor = request.resources.ram_floor_mib;
    let fits_in_ram = |attempt: &Attempt| memory.ram_available_mib >= attempt.ram_mib + floor;
    let cpu = Attempt { device: None, whole: false, ram_mib: request.model_mib + CONTEXT_OVERHEAD_MIB, vram_mib: 0 };
    let mut attempts = Vec::new();
    let mut note = None;
    let mut refusal = None;
    if request.mode != BackendMode::Cpu {
        let mut devices: Vec<&Device> = report.devices.iter().collect();
        // A dedicated GPU before an integrated one, and CUDA before another way to use the same GPU.
        devices.sort_by_key(|device| {
            (is_integrated(&device.name), !device.id.starts_with("CUDA"), std::cmp::Reverse(device.free_mib))
        });
        for device in devices {
            match gpu_attempts(request, device, cpu.ram_mib) {
                Ok(possible) => {
                    // The first one needs the least RAM.
                    let least = possible[0].ram_mib;
                    let fitting: Vec<Attempt> = possible.into_iter().filter(&fits_in_ram).collect();
                    if fitting.is_empty() {
                        refusal.get_or_insert_with(|| {
                            Refusal::Memory(format!(
                                "Not enough system RAM for the GPU: about {} MB must be free ({least} MB for the model \
                                 and {floor} MB reserve), {} MB are. {} has {} MB of free GPU memory.",
                                least + floor,
                                memory.ram_available_mib,
                                device.label(),
                                device.free_mib,
                            ))
                        });
                    }
                    attempts.extend(fitting);
                }
                Err(message) => {
                    refusal.get_or_insert(Refusal::Memory(message));
                }
            }
        }
        // Another way to put everything on the GPU is better than sharing.
        attempts.sort_by_key(|attempt| !attempt.whole);
        attempts.truncate(MAX_GPU_ATTEMPTS);
        if report.devices.is_empty() {
            let reason = report.problem.clone();
            // Nothing to report if there is simply no GPU and the user did not ask for it.
            note = reason.clone();
            refusal = Some(Refusal::Hardware(reason.unwrap_or_else(|| "No compatible GPU was found.".into())));
        } else if attempts.is_empty() {
            note = refusal.as_ref().map(|refusal| refusal.message().to_string());
        } else if !report.devices.iter().any(|device| device.id.starts_with("CUDA")) {
            note = report.problem.clone();
        }
    }
    if request.mode == BackendMode::Gpu {
        return match refusal {
            Some(refusal) if attempts.is_empty() => Err(match refusal {
                Refusal::Hardware(reason) => {
                    Refusal::Hardware(format!("{reason} To use the CPU, choose Automatic or CPU only."))
                }
                memory => memory,
            }),
            _ => Ok(Plan { attempts, note }),
        };
    }
    if fits_in_ram(&cpu) {
        attempts.push(cpu);
    } else if attempts.is_empty() {
        let reason = format!(
            "Not enough system RAM for the CPU: about {} MB must be free ({} MB for the model and {floor} MB reserve), \
             {} MB are.",
            cpu.ram_mib + floor,
            cpu.ram_mib,
            memory.ram_available_mib
        );
        return Err(Refusal::Memory(note.map_or(reason.clone(), |note| format!("{note} {reason}"))));
    }
    Ok(Plan { attempts, note })
}

impl Refusal {
    pub fn message(&self) -> &str {
        match self {
            Self::Memory(message) | Self::Hardware(message) => message,
        }
    }
}

/// The ways to use one GPU, the one with the least RAM first. An error explains a lack of
/// GPU memory.
fn gpu_attempts(request: &Request, device: &Device, cpu_ram_mib: u64) -> Result<Vec<Attempt>, String> {
    let Request { resources, model_mib, layout, .. } = *request;
    let margin = resources.vram_margin_mib;
    // 256 MiB with 2048 tokens is more than any model of a suitable size needs.
    let work = GPU_WORK_MIB + u64::from(request.context_tokens) / 8;
    let integrated = is_integrated(&device.name);
    // Memory of an integrated GPU is ordinary RAM, so the whole model counts.
    let ram = |mib: u64| if integrated { cpu_ram_mib } else { mib.min(cpu_ram_mib) };
    let mut attempts = Vec::new();

    let copy = if layout.tied { layout.embedding_mib } else { 0 };
    let whole_vram = model_mib - layout.ram_only_mib.min(model_mib) + copy + work;
    let all_layers = request.gpu_layers.is_none_or(|layers| layout.layers > 0 && layers > layout.layers);
    if request.whole_model_supported && !integrated && all_layers && device.free_mib >= whole_vram + margin {
        attempts.push(Attempt {
            device: Some(device.clone()),
            whole: true,
            ram_mib: ram(resources.gpu_host_ram_mib + layout.ram_only_mib),
            vram_mib: whole_vram,
        });
    }

    let room = device.free_mib.saturating_sub(margin + work);
    // The embeddings stay in RAM; the output layer has its own copy on the GPU.
    let shareable = (model_mib + copy).saturating_sub(layout.embedding_mib + layout.ram_only_mib);
    let on_gpu = match request.gpu_layers {
        Some(layers) if layout.layers > 0 => {
            shareable * u64::from(layers.min(layout.layers + 1)) / u64::from(layout.layers + 1)
        }
        _ => shareable.min(room),
    };
    if room >= on_gpu && (request.gpu_layers.is_some() || on_gpu >= MIN_USEFUL_VRAM_MIB.min(shareable)) {
        attempts.push(Attempt {
            device: Some(device.clone()),
            whole: false,
            ram_mib: ram(resources.gpu_host_ram_mib + layout.embedding_mib + layout.ram_only_mib + shareable - on_gpu),
            vram_mib: on_gpu + work,
        });
    }
    if attempts.is_empty() {
        let needed = work + margin + if request.gpu_layers.is_some() { on_gpu } else { MIN_USEFUL_VRAM_MIB };
        return Err(format!(
            "Not enough GPU memory: {} has {} MB free, at least {needed} MB are needed for a part of the model and \
             {whole} MB for all of it.",
            device.label(),
            device.free_mib,
            whole = whole_vram + margin,
        ));
    }
    Ok(attempts)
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

/// Where the loaded model is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Usage {
    #[default]
    Cpu,
    Shared,
    /// Only the program itself is in RAM.
    Gpu,
}

/// Unloading a model that is on the GPU frees little RAM, so it is worth less. Half of the
/// normal limit is also the emergency limit in evaluations/models.json.
pub fn ram_floor(config: &ResourceConfig, usage: Usage) -> u64 {
    if usage == Usage::Gpu {
        config.ram_floor_mib / 2
    } else {
        config.ram_floor_mib
    }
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
        usage: Usage,
        now: Instant,
    ) -> Option<String> {
        let reason = if memory.ram_available_mib < ram_floor(config, usage) {
            Some("Your computer is low on system RAM.")
        } else if usage != Usage::Cpu && memory.vram_free_mib.is_some_and(|free| free < config.vram_floor_mib) {
            Some("Another application needs the GPU memory.")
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

    /// The user's file: 2891 MiB with 515 MiB of embeddings.
    const LAYOUT: Layout = Layout { embedding_mib: 515, ram_only_mib: 0, tied: true, layers: 32 };
    const RTX: &str = "NVIDIA GeForce RTX 5050 Laptop GPU";

    fn try_plan(mode: BackendMode, ram: u64, report: &DeviceReport, gpu_layers: Option<u32>) -> Result<Plan, Refusal> {
        let request = Request {
            mode,
            resources: &ResourceConfig::default(),
            model_mib: 2891,
            layout: LAYOUT,
            context_tokens: 2048,
            gpu_layers,
            whole_model_supported: true,
        };
        plan(&request, &memory(ram), report)
    }

    /// The choices in order, for example "CUDA0 CUDA0/CPU CPU".
    fn order(mode: BackendMode, ram: u64, devices: &[Device]) -> String {
        let name = |attempt: &Attempt| match &attempt.device {
            None => "CPU".to_string(),
            Some(device) if attempt.whole => device.id.clone(),
            Some(device) => format!("{}/CPU", device.id),
        };
        try_plan(mode, ram, &found(devices), None)
            .map(|plan| plan.attempts.iter().map(name).collect::<Vec<_>>().join(" "))
            .unwrap_or("none".into())
    }

    fn refusal(mode: BackendMode, ram: u64, devices: &[Device]) -> String {
        try_plan(mode, ram, &found(devices), None).unwrap_err().message().to_string()
    }

    /// The reported case: "about 4555 MB needed, 1708 MB available" with 8 GB of GPU memory.
    #[test]
    fn little_ram_does_not_prevent_the_use_of_the_gpu() {
        let gpu = [device("CUDA0", RTX, 8192)];
        for mode in [BackendMode::Gpu, BackendMode::Auto] {
            for ram in [1708, 1500] {
                assert_eq!(order(mode, ram, &gpu), "CUDA0", "{ram} MB");
            }
        }
        let attempt = try_plan(BackendMode::Gpu, 1708, &found(&gpu), None).unwrap().attempts.remove(0);
        assert_eq!(attempt.ram_mib, ResourceConfig::default().gpu_host_ram_mib);
        assert!(attempt.vram_mib > 2891 && attempt.vram_mib < 8192 - 768);
        // The number in the old message was the need of the CPU.
        let error = refusal(BackendMode::Cpu, 1708, &gpu);
        assert!(error.contains("system RAM for the CPU: about 4555 MB") && error.contains("1708 MB are"), "{error}");
    }

    #[test]
    fn each_mode_uses_only_what_it_may() {
        use BackendMode::*;
        let gpu = [device("CUDA0", RTX, 7000)];
        assert_eq!(order(Auto, 9000, &gpu), "CUDA0 CUDA0/CPU CPU");
        assert_eq!(order(Gpu, 9000, &gpu), "CUDA0 CUDA0/CPU");
        assert_eq!(order(Cpu, 9000, &gpu), "CPU");
        // No GPU.
        assert_eq!(order(Auto, 9000, &[]), "CPU");
        assert!(refusal(Gpu, 9000, &[]).contains("No compatible GPU was found"));
        // Enough RAM, little GPU memory: shared, or the CPU alone if almost nothing fits.
        let small = [device("CUDA0", RTX, 4000)];
        assert_eq!(order(Auto, 9000, &small), "CUDA0/CPU CPU");
        assert_eq!(order(Gpu, 9000, &small), "CUDA0/CPU");
        let full = [device("CUDA0", RTX, 1500)];
        assert_eq!(order(Auto, 9000, &full), "CPU");
        assert!(refusal(Gpu, 9000, &full).contains("Not enough GPU memory"));
        // Little of both.
        let error = refusal(Auto, 1708, &full);
        assert!(error.contains("Not enough GPU memory") && error.contains("system RAM for the CPU"), "{error}");
        assert!(refusal(Gpu, 1708, &small).contains("Not enough system RAM for the GPU"));
        // Too little RAM even for the program itself.
        let error = refusal(Gpu, 1300, &gpu);
        assert!(error.contains("about 1408 MB") && error.contains("7000 MB of free GPU memory"), "{error}");
    }

    #[test]
    fn the_best_gpu_comes_first() {
        let devices = [
            device("Vulkan0", "AMD Radeon(TM) 860M Graphics", 12000),
            device("Vulkan1", RTX, 7100),
            device("CUDA0", RTX, 7000),
        ];
        assert_eq!(order(BackendMode::Auto, 9000, &devices), "CUDA0 Vulkan1 CUDA0/CPU CPU");
        assert_eq!(order(BackendMode::Auto, 9000, &devices[..2]), "Vulkan1 Vulkan1/CPU Vulkan0/CPU CPU");
        assert_eq!(order(BackendMode::Gpu, 1708, &devices), "CUDA0 Vulkan1");
    }

    #[test]
    fn a_fixed_number_of_layers_is_respected() {
        let plan = |layers, ram, free| {
            try_plan(BackendMode::Gpu, ram, &found(&[device("CUDA0", RTX, free)]), Some(layers))
                .map(|plan| plan.attempts)
        };
        assert!(plan(99, 1708, 8000).unwrap()[0].whole);
        let few = plan(8, 9000, 8000).unwrap();
        assert!(!few[0].whole && few[0].ram_mib > 2500, "{few:?}");
        assert!(plan(8, 1708, 8000).unwrap_err().message().contains("system RAM"));
        assert!(plan(99, 9000, 2500).unwrap_err().message().contains("GPU memory"));
    }

    #[test]
    fn the_user_learns_why_the_gpu_is_not_used() {
        let note = |mode, report: &DeviceReport| try_plan(mode, 9000, report, None).unwrap().note;
        let broken = DeviceReport { devices: vec![], problem: Some("The runtime has no GPU support.".into()) };
        assert_eq!(note(BackendMode::Auto, &found(&[])), None);
        assert_eq!(note(BackendMode::Auto, &broken), broken.problem);
        assert_eq!(note(BackendMode::Cpu, &broken), None);
        assert!(note(BackendMode::Auto, &found(&[device("CUDA0", RTX, 500)])).unwrap().contains("GPU memory"));
        // CUDA failed, but the same GPU works with Vulkan.
        let vulkan = DeviceReport { devices: vec![device("Vulkan0", RTX, 7000)], ..broken.clone() };
        assert_eq!(note(BackendMode::Gpu, &vulkan), broken.problem);
        let error = try_plan(BackendMode::Gpu, 9000, &broken, None).unwrap_err();
        assert!(matches!(&error, Refusal::Hardware(text) if text.contains("no GPU support")), "{error:?}");
    }

    #[test]
    fn integrated_gpus_need_ram_for_the_whole_model() {
        let gpu = [device("Vulkan0", "AMD Radeon(TM) 860M Graphics", 7000)];
        assert_eq!(order(BackendMode::Auto, 3000, &gpu), "none");
        assert_eq!(order(BackendMode::Gpu, 8000, &gpu), "Vulkan0/CPU");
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
        assert!(gauge.update(&config, &memory(100), Usage::Cpu, Instant::now()).is_none());
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(gauge.update(&config, &memory(100), Usage::Cpu, Instant::now()).is_none());
        assert!(gauge.update(&config, &memory(5000), Usage::Cpu, Instant::now()).is_none());
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(gauge.update(&config, &memory(100), Usage::Cpu, Instant::now()).is_none());
        tokio::time::advance(Duration::from_secs(6)).await;
        assert!(gauge.update(&config, &memory(100), Usage::Cpu, Instant::now()).is_some());
        // A model on the GPU stays until there is really little RAM.
        for (ram, pauses) in [(700, false), (300, true)] {
            gauge.reset();
            gauge.update(&config, &memory(ram), Usage::Gpu, Instant::now());
            tokio::time::advance(Duration::from_secs(6)).await;
            assert_eq!(gauge.update(&config, &memory(ram), Usage::Gpu, Instant::now()).is_some(), pauses);
        }
        let mut low_vram = memory(5000);
        low_vram.vram_free_mib = Some(10);
        gauge.reset();
        gauge.update(&config, &low_vram, Usage::Shared, Instant::now());
        tokio::time::advance(Duration::from_secs(6)).await;
        assert!(gauge.update(&config, &low_vram, Usage::Cpu, Instant::now()).is_none());
    }
}
