//! Memory monitoring and the decision to suspend or resume AI.
//!
//! Decisions use measured memory only. No application is recognized by name.

use super::{Attempt, Device, DeviceReport, GpuMemory, Layout};
use crate::model::{BackendMode, ResourceConfig};
use serde::Serialize;
use std::time::Duration;
use tokio::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemorySample {
    pub ram_total_mib: u64,
    pub ram_available_mib: u64,
    /// Free dedicated memory of the GPU that was asked for, if the platform reports it.
    /// Never the memory of another GPU, and never shared or unified memory.
    pub vram_free_mib: Option<u64>,
    pub vram_total_mib: Option<u64>,
    /// How short the system itself says that memory is. Only macOS does.
    pub pressure: Option<Pressure>,
}

/// macOS keeps little memory free on purpose: it compresses what idle programs hold. The free
/// amount alone therefore says little about a loaded model, and this says more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Pressure {
    Normal,
    Warning,
    Critical,
}

/// Implemented per platform. Tests and future platforms provide their own.
pub trait ResourceMonitor: Send + Sync {
    /// System RAM, and the dedicated memory of `gpu`.
    fn sample(&self, gpu: Option<&Device>) -> MemorySample;
}

/// Memory of the llama.cpp process, measured by the operating system. It contains everything
/// in RAM; memory of a dedicated GPU is not part of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessMemory {
    pub current_mib: u64,
    /// The highest value since the process started, which includes loading.
    pub peak_mib: u64,
}

/// Whether llama.cpp and the operating system mean the same GPU. Vulkan drivers add details in
/// parentheses, for example "AMD Radeon RX 7600 (RADV NAVI33)".
pub fn same_gpu(system_name: &str, runtime_name: &str) -> bool {
    let normal = |name: &str| {
        let name = name.to_lowercase().replace("(r)", " ").replace("(tm)", " ");
        let name = name.split('(').next().unwrap_or_default();
        name.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let name = normal(system_name);
    !name.is_empty() && name == normal(runtime_name)
}

/// RAM for the program, working buffers and copies of the model state besides the weights and
/// the context. Measured with a model that has the layers and sizes of Qwen3.5-4B Q4_K_M:
/// 281 MiB on the CPU (tests/manual/phase-ii-validation.md).
const WORK_MIB: u64 = 384;
/// The state of Qwen3.5-4B. Three copies of it are part of WORK_MIB, and of SEPARATE_MIB.
const KNOWN_STATE_MIB: u64 = 50;
const STATES: u64 = 3;
/// RAM for a second prompt besides its context: the state of the model and two copies of it, each
/// 50 MiB. Measured with Qwen3.5-4B Q4_K_M: 183 MiB including the context.
const SEPARATE_MIB: u64 = 160;
/// RAM that must be free to load a model completely onto a dedicated GPU while Eclipse is running.
/// Measured on Windows 11 with Qwen3.5-4B Q4_K_M and 8 GB of GPU memory: Eclipse takes about
/// 250 MB before and 800 to 850 MB at the peak of loading, so loading adds 600 MB at most.
/// Nothing is added for other programs, and nothing is required once the model is loaded.
pub const GPU_START_MIB: u64 = 600;
/// What Eclipse itself takes before the model.
const ECLIPSE_MIB: u64 = 250;
/// RAM that should be free before Eclipse starts, so that GPU_START_MIB are left afterwards.
pub const LAUNCH_MIB: u64 = ECLIPSE_MIB + GPU_START_MIB;
/// The context for questions about applications and tasks, which are short.
pub const SEPARATE_TOKENS: u32 = 1024;
/// Context memory for each token if the file does not tell: more than Qwen3.5-4B needs (32 KiB).
const DEFAULT_KV_BYTES: u64 = 128 * 1024;
/// GPU memory besides the weights: driver, context and working buffers. Ollama took 741 MiB
/// with Qwen3.5-4B and 4096 tokens on an RTX 5050 (evaluations/results).
const GPU_WORK_MIB: u64 = 768;
/// A GPU that can hold less of the model than this is not worth the transfers.
const MIN_USEFUL_VRAM_MIB: u64 = 512;
/// Usually CUDA and Vulkan on the same GPU, and a share with the CPU.
const MAX_GPU_ATTEMPTS: usize = 3;

/// RAM that must be left when a model is loaded while macOS reports that memory is getting short
/// (yellow). It takes the place of the reserve of the settings there.
const WARNING_RESERVE_MIB: u64 = 256;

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
    /// The runtime is the release Eclipse was developed with, so all its options are known.
    pub pinned_runtime: bool,
}

/// RAM of the whole model on the CPU, including the context. By default llama.cpp arranges
/// the weights for faster calculation, and a model without an own output layer then has its
/// token embeddings twice.
fn cpu_ram(request: &Request, compact: bool, separate: bool) -> u64 {
    let copy = if request.layout.tied && !compact { request.layout.embedding_mib } else { 0 };
    let second = if separate { with_state(SEPARATE_MIB, request) + tokens_mib(request, SEPARATE_TOKENS) } else { 0 };
    request.model_mib + copy + with_state(WORK_MIB, request) + context_mib(request) + second
}

/// An amount measured with Qwen3.5-4B, for a model whose state has another size.
fn with_state(mib: u64, request: &Request) -> u64 {
    match request.layout.state_mib {
        0 => mib,
        state => mib - STATES * KNOWN_STATE_MIB + STATES * state,
    }
}

fn context_mib(request: &Request) -> u64 {
    tokens_mib(request, request.context_tokens)
}

fn tokens_mib(request: &Request, tokens: u32) -> u64 {
    let bytes = match request.layout.kv_bytes_per_token {
        0 => DEFAULT_KV_BYTES,
        bytes => bytes,
    };
    (bytes * u64::from(tokens)).div_ceil(1024 * 1024)
}

/// Compares every way to run the model with the memory it uses: RAM for the part on the
/// CPU, dedicated GPU memory for the part on the GPU. `Gpu` never includes the CPU alone.
pub fn plan(request: &Request, memory: &MemorySample, report: &DeviceReport) -> Result<Plan, Refusal> {
    let floor = ram_floor(request.resources, Usage::Cpu, memory);
    let fits_in_ram = |attempt: &Attempt| memory.ram_available_mib >= required_ram(request.resources, attempt, memory);
    let cpu = |compact, separate| Attempt {
        device: None,
        whole: false,
        host_weights: true,
        compact,
        separate,
        ram_mib: cpu_ram(request, compact, separate),
        vram_mib: 0,
    };
    // Other versions of llama.cpp may not know the options for the others.
    let cpus: Vec<Attempt> = if request.pinned_runtime {
        vec![cpu(false, true), cpu(true, true), cpu(true, false)]
    } else {
        vec![cpu(false, false)]
    };
    let least_cpu = cpus.last().expect("not empty").ram_mib;
    let mut attempts = Vec::new();
    let mut note = None;
    let mut refusal = None;
    let mut shared_ram_is_short = false;
    if request.mode != BackendMode::Cpu {
        let mut devices: Vec<&Device> = report.devices.iter().collect();
        // A dedicated GPU before an integrated one, and CUDA before another way to use the same GPU.
        devices.sort_by_key(|device| {
            (device.is_integrated(), !device.id.starts_with("CUDA"), std::cmp::Reverse(device.free_mib))
        });
        for device in devices {
            match gpu_attempts(request, device, least_cpu) {
                Ok(possible) => {
                    // The first one needs the least RAM.
                    let least = possible[0].ram_mib;
                    let needed = required_ram(request.resources, &possible[0], memory);
                    let possible_on_gpu = possible[0].only_on_gpu();
                    let fitting: Vec<Attempt> = possible.into_iter().filter(&fits_in_ram).collect();
                    if fitting.is_empty() {
                        shared_ram_is_short |= refusal.is_none() && device.is_integrated();
                        refusal.get_or_insert_with(|| {
                            if possible_on_gpu {
                                return Refusal::Memory(format!(
                                    "Not enough system RAM to load the model on the GPU: {needed} MB must be free, {} MB \
                                     are. The GPU memory is sufficient: {} has {} MB free.",
                                    memory.ram_available_mib,
                                    device.label(),
                                    device.free_mib,
                                ));
                            }
                            if device.is_integrated() {
                                return Refusal::Memory(format!(
                                    "Not enough memory: about {needed} MB of system RAM must be available ({least} MB for \
                                     the model and {} MB reserve{}), {} MB are. The GPU has no memory of its own. {}.",
                                    needed - least,
                                    if memory.pressure.is_some() && needed > least {
                                        ", because macOS reports that memory is short"
                                    } else {
                                        ""
                                    },
                                    memory.ram_available_mib,
                                    device.describe(),
                                ));
                            }
                            // Two resources are short: GPU memory for all of it, RAM for the rest.
                            let whole = match request.gpu_layers.is_some() {
                                true => String::new(),
                                false => format!(
                                    " All of the model would need {} MB of free GPU memory.",
                                    whole_vram(request) + request.resources.vram_margin_mib
                                ),
                            };
                            Refusal::Memory(format!(
                                "Not enough system RAM for the GPU: about {} MB must be free ({least} MB for the model \
                                 and {} MB reserve), {} MB are. {} has {} MB of free GPU memory.{whole}",
                                needed,
                                needed - least,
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
    // The first one that fits. The other one would not work better.
    if let Some(cpu) = cpus.into_iter().find(&fits_in_ram) {
        attempts.push(cpu);
    } else if attempts.is_empty() {
        let reason = format!(
            "Not enough system RAM for the CPU: about {} MB must be free ({} MB for the model and {floor} MB reserve), \
             {} MB are.",
            least_cpu + floor,
            least_cpu,
            memory.ram_available_mib
        );
        // The CPU needs the same RAM as a GPU without its own, so one explanation is enough.
        let same = refusal.is_some() && report.devices.iter().all(Device::is_integrated) && shared_ram_is_short;
        return Err(Refusal::Memory(match note {
            Some(note) if same => note,
            Some(note) => format!("{note} {reason}"),
            None => reason,
        }));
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

/// GPU memory for all of the model. The output layer uses the embeddings where they are, so there
/// is no second copy of them.
fn whole_vram(request: &Request) -> u64 {
    request.model_mib.saturating_sub(request.layout.ram_only_mib) + GPU_WORK_MIB + context_mib(request)
}

/// RAM for the processor alone, and memory of a dedicated GPU that holds the whole model. Estimated
/// in the same way as before a start.
pub fn needs(request: &Request) -> (u64, u64) {
    (cpu_ram(request, request.pinned_runtime, false), whole_vram(request))
}

/// The ways to use one GPU, the one with the least RAM first. An error explains a lack of
/// GPU memory.
fn gpu_attempts(request: &Request, device: &Device, cpu_ram_mib: u64) -> Result<Vec<Attempt>, String> {
    let Request { resources, model_mib, layout, .. } = *request;
    let margin = resources.vram_margin_mib;
    let work = GPU_WORK_MIB + context_mib(request);
    let integrated = device.is_integrated();
    let unified = device.is_unified();
    // Memory of an integrated GPU is ordinary RAM, so the whole model counts.
    let ram = |mib: u64| if integrated { cpu_ram_mib } else { mib.min(cpu_ram_mib) };
    let mut attempts = Vec::new();

    let whole_vram = whole_vram(request);
    let all_layers = request.gpu_layers.is_none_or(|layers| layout.layers > 0 && layers > layout.layers);
    if request.pinned_runtime && (!integrated || unified) && all_layers && device.free_mib >= whole_vram + margin {
        attempts.push(Attempt {
            device: Some(device.clone()),
            whole: true,
            host_weights: integrated || layout.ram_only_mib > 0,
            compact: false,
            separate: false,
            // Weights that stay in RAM are not part of the measured need.
            ram_mib: ram(match layout.ram_only_mib {
                0 => GPU_START_MIB,
                weights => resources.gpu_host_ram_mib + weights,
            }),
            vram_mib: whole_vram,
        });
    }

    let room = device.free_mib.saturating_sub(margin + work);
    // The embeddings stay in RAM; the output layer then has its own copy on the GPU.
    let copy = if layout.tied { layout.embedding_mib } else { 0 };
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
            host_weights: true,
            compact: false,
            separate: false,
            // With unified memory, the copy of the embeddings is in the same RAM.
            ram_mib: ram(resources.gpu_host_ram_mib + layout.embedding_mib + layout.ram_only_mib + shareable - on_gpu)
                + if unified { copy } else { 0 },
            vram_mib: on_gpu + work,
        });
    }
    if attempts.is_empty() {
        let needed = work + margin + if request.gpu_layers.is_some() { on_gpu } else { MIN_USEFUL_VRAM_MIB };
        let whole = whole_vram + margin;
        if integrated {
            return Err(format!(
                "The model does not fit into the memory that the GPU may use. {}. At least {needed} MB are needed \
                 for a part of the model and {whole} MB for all of it.",
                device.describe(),
            ));
        }
        return Err(format!(
            "Not enough GPU memory: {} has {} MB free, at least {needed} MB are needed for a part of the model and \
             {whole} MB for all of it.",
            device.label(),
            device.free_mib,
        ));
    }
    Ok(attempts)
}

impl Device {
    pub fn memory(&self) -> GpuMemory {
        match (self.is_unified(), self.is_integrated()) {
            (true, _) => GpuMemory::Unified,
            (_, true) => GpuMemory::Shared,
            _ => GpuMemory::Dedicated,
        }
    }

    /// Uses the same memory as the CPU, so its free memory must not be counted in addition.
    pub fn is_integrated(&self) -> bool {
        is_integrated(&self.name)
    }

    /// A GPU of Apple. Unlike other integrated ones, it uses the weights where they are, so the whole
    /// model can be its own without a second copy of any part.
    pub fn is_unified(&self) -> bool {
        self.id.starts_with("MTL") || self.name.to_lowercase().contains("apple")
    }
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

/// RAM that stays free for other programs when a model is loaded. A model that is completely on the
/// GPU needs none: unloading it would free little, so Windows manages the rest. Nor does a system
/// need it that says itself that memory is not short. Nothing is loaded while it is critical.
pub fn ram_floor(config: &ResourceConfig, usage: Usage, memory: &MemorySample) -> u64 {
    match memory.pressure {
        _ if usage == Usage::Gpu => 0,
        Some(Pressure::Normal) => 0,
        Some(_) => WARNING_RESERVE_MIB,
        None => config.ram_floor_mib,
    }
}

/// Free RAM needed to start an attempt. Eclipse itself is already running, so its own memory is
/// missing from the free RAM and must not be added.
pub fn required_ram(config: &ResourceConfig, attempt: &Attempt, memory: &MemorySample) -> u64 {
    attempt.ram_mib + ram_floor(config, if attempt.only_on_gpu() { Usage::Gpu } else { Usage::Shared }, memory)
}

/// Whether RAM is nearly used up while a model is being loaded into it.
pub fn starves(config: &ResourceConfig, memory: &MemorySample) -> bool {
    match memory.pressure {
        Some(pressure) => pressure == Pressure::Critical,
        None => memory.ram_available_mib < config.ram_floor_mib / 2,
    }
}

/// For the log. Too little RAM never stops Eclipse itself, because everything besides AI works.
pub fn describe_launch(available_mib: u64) -> String {
    if cfg!(target_os = "macos") {
        return format!("Eclipse starts with {available_mib} MB of free RAM, which programs and the GPU share.");
    }
    let result = if available_mib >= LAUNCH_MIB { "enough for the" } else { "less than the" };
    format!(
        "Eclipse starts with {available_mib} MB of free RAM, {result} {LAUNCH_MIB} MB for itself and a model on a \
         dedicated GPU."
    )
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
        // A system that reports its pressure decides alone. Little free RAM is normal there.
        let short = match memory.pressure {
            Some(pressure) => usage != Usage::Gpu && pressure == Pressure::Critical,
            None => memory.ram_available_mib < ram_floor(config, usage, memory),
        };
        let reason = if short {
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
        MemorySample { ram_total_mib: 16000, ram_available_mib: ram, ..Default::default() }
    }

    fn device(id: &str, name: &str, free: u64) -> Device {
        Device { id: id.into(), name: name.into(), total_mib: 8000, free_mib: free }
    }

    fn found(devices: &[Device]) -> DeviceReport {
        DeviceReport { devices: devices.to_vec(), problem: None }
    }

    /// The user's file: 2891 MiB with 515 MiB of embeddings.
    const LAYOUT: Layout = Layout {
        embedding_mib: 515,
        ram_only_mib: 0,
        tied: true,
        layers: 32,
        kv_bytes_per_token: 32768,
        state_mib: 50,
    };
    const RTX: &str = "NVIDIA GeForce RTX 5050 Laptop GPU";

    fn try_plan(mode: BackendMode, ram: u64, report: &DeviceReport, gpu_layers: Option<u32>) -> Result<Plan, Refusal> {
        let request = Request {
            mode,
            resources: &ResourceConfig::default(),
            model_mib: 2891,
            layout: LAYOUT,
            context_tokens: 2048,
            gpu_layers,
            pinned_runtime: true,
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
        assert_eq!(attempt.ram_mib, GPU_START_MIB);
        assert!(attempt.vram_mib > 2891 && attempt.vram_mib < 8192 - 768);
        // The number in the old message was the need of the CPU.
        let error = refusal(BackendMode::Cpu, 1708, &gpu);
        assert!(error.contains("system RAM for the CPU: about 4107 MB") && error.contains("1708 MB are"), "{error}");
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
        let error = refusal(Gpu, 1708, &small);
        assert!(error.contains("Not enough system RAM for the GPU"), "{error}");
        assert!(error.contains("All of the model would need 4491 MB of free GPU memory"), "{error}");
        // Too little RAM even for the program itself.
        let error = refusal(Gpu, 599, &gpu);
        assert!(error.contains("system RAM") && error.contains("600 MB must be free, 599 MB are"), "{error}");
        assert!(error.contains("GPU memory is sufficient") && !error.contains("reserve"), "{error}");
    }

    #[test]
    fn a_model_on_a_dedicated_gpu_needs_600_mb_and_no_reserve() {
        let gpu = [device("CUDA0", RTX, 8192)];
        for mode in [BackendMode::Gpu, BackendMode::Auto] {
            assert_eq!(order(mode, 600, &gpu), "CUDA0");
            assert_eq!(order(mode, 599, &gpu), "none");
        }
        // The reserve for models in RAM changes nothing here, whatever the user chose.
        let whole = try_plan(BackendMode::Gpu, 600, &found(&gpu), None).unwrap().attempts.remove(0);
        for ram_floor_mib in [256, 768, 60000] {
            let own = ResourceConfig { ram_floor_mib, ..Default::default() };
            assert_eq!(required_ram(&own, &whole, &memory(600)), 600);
        }
        // RAM does not replace GPU memory.
        assert_eq!(order(BackendMode::Auto, 9000, &[device("CUDA0", RTX, 1000)]), "CPU");
        assert!(refusal(BackendMode::Gpu, 9000, &[device("CUDA0", RTX, 1000)]).contains("Not enough GPU memory"));
    }

    /// 850 MB before Eclipse starts are its own 250 MB and the 600 MB for the model, once each.
    #[test]
    fn the_memory_of_eclipse_counts_once() {
        let gpu = [device("CUDA0", RTX, 8192)];
        assert_eq!(LAUNCH_MIB, 850);
        assert_eq!(order(BackendMode::Gpu, 850 - 250, &gpu), "CUDA0");
        assert_eq!(order(BackendMode::Gpu, 849 - 250, &gpu), "none");
        #[cfg(not(target_os = "macos"))]
        assert!(describe_launch(850).contains("enough for the 850 MB"));
        #[cfg(not(target_os = "macos"))]
        assert!(describe_launch(849).contains("849 MB of free RAM, less than the 850 MB"));
    }

    #[test]
    fn weights_in_ram_keep_the_estimate_and_the_reserve() {
        let config = ResourceConfig::default();
        // A part on the CPU, or an integrated GPU.
        for devices in [[device("CUDA0", RTX, 4000)], [device("Vulkan0", "AMD Radeon(TM) 860M Graphics", 7000)]] {
            let part = try_plan(BackendMode::Gpu, 9000, &found(&devices), None).unwrap().attempts.remove(0);
            assert!(!part.only_on_gpu());
            let need = part.ram_mib + 768;
            assert_eq!(required_ram(&config, &part, &memory(9000)), need);
            assert!(order(BackendMode::Gpu, need, &devices).ends_with("/CPU"));
            assert_eq!(order(BackendMode::Gpu, need - 1, &devices), "none");
        }
        // The CPU alone.
        assert_eq!(order(BackendMode::Cpu, 4107, &[]), "CPU");
        assert_eq!(order(BackendMode::Cpu, 4106, &[]), "none");
        // All layers on the GPU, but the file has weights that always stay in RAM.
        let request = Request {
            mode: BackendMode::Gpu,
            resources: &config,
            model_mib: 2891,
            layout: Layout { ram_only_mib: 1000, ..LAYOUT },
            context_tokens: 2048,
            gpu_layers: None,
            pinned_runtime: true,
        };
        let whole = gpu_attempts(&request, &device("CUDA0", RTX, 8192), 9000).unwrap().remove(0);
        assert!(whole.whole && !whole.only_on_gpu());
        assert_eq!(required_ram(&config, &whole, &memory(9000)), 640 + 1000 + 768);
    }

    /// Reported by the pinned release for Qwen3.5-4B Q4_K_M with everything on a GPU: 2603 MiB of
    /// weights with the embeddings once, 64 MiB of context, 50 MiB of state and 58 MiB for
    /// calculating. The driver took 742 MiB more on an RTX 5050 (evaluations/results).
    #[test]
    fn the_embeddings_count_once_when_everything_is_on_the_gpu() {
        let resources = ResourceConfig::default();
        let request = Request {
            mode: BackendMode::Gpu,
            resources: &resources,
            model_mib: 2614,
            layout: LAYOUT,
            context_tokens: 2048,
            gpu_layers: None,
            pinned_runtime: true,
        };
        let measured = 2603 + 64 + 50 + 58 + 742;
        let whole = |free| gpu_attempts(&request, &device("CUDA0", RTX, free), 9000).unwrap().remove(0);
        let estimate = whole(8192).vram_mib;
        assert_eq!(estimate, 2614 + 768 + 64);
        // The margin that must stay free covers the difference and leaves more than 600 MiB.
        let spare = estimate + resources.vram_margin_mib - measured;
        assert!((600..768).contains(&spare), "{spare}");
        assert!(whole(estimate + resources.vram_margin_mib).whole);
        assert!(!whole(estimate + resources.vram_margin_mib - 1).whole, "the margin stays");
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

    /// Measured with the pinned release: 3068 MiB with the faster arrangement of the weights
    /// and 2731 MiB without it, for a file of 2386 MiB with 308 MiB of embeddings.
    #[test]
    fn the_estimate_for_the_cpu_covers_the_measured_need() {
        let resources = ResourceConfig::default();
        let layout = Layout { embedding_mib: 308, ..LAYOUT };
        let request = |context_tokens, pinned_runtime| Request {
            mode: BackendMode::Cpu,
            resources: &resources,
            model_mib: 2386,
            layout,
            context_tokens,
            gpu_layers: None,
            pinned_runtime,
        };
        for (compact, measured) in [(false, 3068), (true, 2731)] {
            let estimate = cpu_ram(&request(2048, true), compact, false);
            assert!(estimate >= measured && estimate < measured + 200, "{estimate} {measured}");
        }
        assert_eq!(cpu_ram(&request(4096, true), true, false) - cpu_ram(&request(2048, true), true, false), 64);
        let second = cpu_ram(&request(2048, true), true, true) - cpu_ram(&request(2048, true), true, false);
        assert!((183..220).contains(&second), "{second}");
        // The larger arrangement is used only if there is room for it.
        let floor = resources.ram_floor_mib;
        let choice =
            |ram, pinned| plan(&request(2048, pinned), &memory(ram), &found(&[])).map(|plan| plan.attempts[0].compact);
        let need = |compact, separate| cpu_ram(&request(2048, true), compact, separate) + floor;
        let (fast, compact) = (need(false, true), need(true, false));
        assert_eq!(choice(fast, true), Ok(false));
        assert_eq!(choice(fast - 1, true), Ok(true));
        assert_eq!(choice(compact, true), Ok(true));
        let separate = |ram| plan(&request(2048, true), &memory(ram), &found(&[])).unwrap().attempts[0].separate;
        assert!(separate(fast) && separate(need(true, true)));
        assert!(!separate(need(true, true) - 1), "little RAM needs no more than before");
        assert!(choice(compact - 1, true).is_err());
        let other = need(false, false);
        assert_eq!(choice(other, false), Ok(false));
        assert!(choice(other - 1, false).is_err(), "other releases may not know the option");
    }

    #[test]
    fn gpus_are_recognized_by_name() {
        for (system, runtime) in [
            (RTX, RTX),
            ("AMD Radeon RX 7600", "AMD Radeon RX 7600 (RADV NAVI33)"),
            ("Intel(R) Arc(TM) A770 Graphics", "Intel(R) Arc(tm) A770 Graphics (DG2)"),
        ] {
            assert!(same_gpu(system, runtime), "{system}");
        }
        for (system, runtime) in [
            ("NVIDIA GeForce RTX 4060", "NVIDIA GeForce RTX 4060 Ti"),
            ("NVIDIA GeForce RTX 4060", "NVIDIA GeForce RTX 4060 Laptop GPU"),
            ("Intel(R) UHD Graphics 770", RTX),
            ("", ""),
        ] {
            assert!(!same_gpu(system, runtime), "{system} {runtime}");
        }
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

    /// A Mac with 8 GB, whose GPU may use two thirds of it.
    #[test]
    fn unified_memory_counts_once_and_holds_one_copy() {
        let resources = ResourceConfig::default();
        let request = Request {
            mode: BackendMode::Auto,
            resources: &resources,
            model_mib: 2614,
            layout: LAYOUT,
            context_tokens: 2048,
            gpu_layers: None,
            pinned_runtime: true,
        };
        let mac = device("MTL0", "Apple M2", 5461);
        let with = |ram, pressure| {
            plan(
                &request,
                &MemorySample { pressure: Some(pressure), ..memory(ram) },
                &found(std::slice::from_ref(&mac)),
            )
        };
        let plan = with(6000, Pressure::Normal).unwrap();
        let [whole, shared, cpu] = &plan.attempts[..] else { panic!("{plan:?}") };
        assert!(whole.whole && !whole.only_on_gpu(), "all layers, but the weights are in RAM");
        // The weights once, the context and room for work. Nothing is added for GPU memory.
        assert_eq!(whole.ram_mib, 2614 + 64 + WORK_MIB);
        assert_eq!(shared.ram_mib, whole.ram_mib + 515, "llama.cpp copies the embeddings when it shares");
        assert!(cpu.device.is_none());
        assert!(whole.estimate().contains("shares with the CPU"), "{}", whole.estimate());
        // The reserve is asked for only if macOS says that memory is short.
        let need = whole.ram_mib;
        assert!(with(need, Pressure::Normal).is_ok() && with(need - 1, Pressure::Normal).is_err());
        assert!(with(need + 256, Pressure::Warning).is_ok() && with(need + 255, Pressure::Warning).is_err());
        // Other integrated GPUs are used as before.
        let other = device("Vulkan0", "AMD Radeon(TM) 860M Graphics", 7000);
        assert!(!gpu_attempts(&request, &other, 3062).unwrap()[0].whole);
        // The memory that the GPU may use is a limit of its own.
        assert!(!gpu_attempts(&request, &device("MTL0", "Apple M2", 4000), 3062).unwrap()[0].whole);
    }

    /// Reported on a MacBook Air M1 with 8 GB: 6.80 GB used, yellow pressure, "3829 MB" needed and
    /// "5460 MB of free GPU memory".
    #[test]
    fn the_limit_of_metal_is_not_called_free_memory() {
        let resources = ResourceConfig::default();
        let mac = Device { total_mib: 5461, ..device("MTL0", "Apple M1", 5460) };
        let request = |mode, model_mib, layout| Request {
            mode,
            resources: &resources,
            model_mib,
            layout,
            context_tokens: 2048,
            gpu_layers: None,
            pinned_runtime: true,
        };
        let sample = |ram, pressure| MemorySample { ram_total_mib: 8192, pressure: Some(pressure), ..memory(ram) };
        for mode in [BackendMode::Auto, BackendMode::Gpu] {
            let request = request(mode, 2613, LAYOUT);
            let refused = plan(&request, &sample(1229, Pressure::Warning), &found(std::slice::from_ref(&mac)));
            let text = refused.unwrap_err().message().to_string();
            for part in [
                "about 3317 MB of system RAM must be available (3061 MB for the model and 256 MB reserve, because macOS",
                "1229 MB are",
                "The GPU has no memory of its own",
                "Metal recommends at most 5460 MB for one program",
            ] {
                assert!(text.contains(part), "{text}");
            }
            assert!(!text.contains("free GPU memory") && !text.contains("for the CPU"), "one explanation: {text}");
            // Without a reserve there would not be enough either, and the limit of the GPU adds nothing.
            assert!(plan(&request, &sample(3060, Pressure::Normal), &found(std::slice::from_ref(&mac))).is_err());
            assert!(plan(&request, &sample(3061, Pressure::Normal), &found(std::slice::from_ref(&mac))).is_ok());
            // On yellow, 256 MB have to be left.
            assert!(plan(&request, &sample(3316, Pressure::Warning), &found(std::slice::from_ref(&mac))).is_err());
            assert!(plan(&request, &sample(3317, Pressure::Warning), &found(std::slice::from_ref(&mac))).is_ok());
        }
        // The limit itself can be the reason, and is then explained as one.
        let small = Device { free_mib: 1000, ..mac };
        let text = plan(&request(BackendMode::Gpu, 2613, LAYOUT), &sample(7000, Pressure::Normal), &found(&[small]));
        let text = text.unwrap_err().message().to_string();
        assert!(text.contains("the GPU may use") && !text.contains("free"), "{text}");
    }

    /// A smaller state needs less memory. The numbers for Qwen3.5-4B stay as they were measured.
    #[test]
    fn the_estimate_follows_the_size_of_the_state() {
        let resources = ResourceConfig::default();
        let need = |model_mib, layout| {
            let request = Request {
                mode: BackendMode::Cpu,
                resources: &resources,
                model_mib,
                layout,
                context_tokens: 2048,
                gpu_layers: None,
                pinned_runtime: true,
            };
            (cpu_ram(&request, true, false), cpu_ram(&request, true, true) - cpu_ram(&request, true, false))
        };
        assert_eq!(need(2613, LAYOUT), need(2613, Layout { state_mib: 0, ..LAYOUT }));
        let small = Layout { layers: 24, kv_bytes_per_token: 12288, state_mib: 19, ..LAYOUT };
        assert_eq!(need(1221, small), (1221 + 384 - 3 * 31 + 24, 160 - 3 * 31 + 12));
    }

    #[test]
    fn each_gpu_is_described_by_the_memory_it_uses() {
        for (id, name, kind, text) in [
            ("CUDA0", RTX, GpuMemory::Dedicated, "7000 of 8000 MB of its own memory are free"),
            ("Vulkan0", "AMD Radeon 780M Graphics", GpuMemory::Shared, "uses system RAM, at most 7000 MB"),
            ("MTL0", "Apple M1", GpuMemory::Unified, "Metal recommends at most 7000 MB"),
        ] {
            let device = device(id, name, 7000);
            assert_eq!(device.memory(), kind);
            assert!(device.describe().contains(text) && device.describe().starts_with(name), "{}", device.describe());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_pressure_of_the_system_counts_more_than_free_memory() {
        let config = ResourceConfig::default();
        for (ram, pressure, pauses) in [
            (100, Pressure::Normal, false),
            (100, Pressure::Warning, false),
            (3000, Pressure::Warning, false),
            (3000, Pressure::Critical, true),
        ] {
            let sample = MemorySample { pressure: Some(pressure), ..memory(ram) };
            let mut gauge = PressureGauge::default();
            gauge.update(&config, &sample, Usage::Shared, Instant::now());
            tokio::time::advance(Duration::from_secs(6)).await;
            let reason = gauge.update(&config, &sample, Usage::Shared, Instant::now());
            assert_eq!(reason.is_some(), pauses, "{ram} {pressure:?}");
            assert_eq!(starves(&config, &sample), pressure == Pressure::Critical);
        }
        assert!(starves(&config, &memory(383)) && !starves(&config, &memory(384)));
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
        // A model on the GPU stays, however little RAM is left. A shared one does not.
        for (usage, ram, pauses) in
            [(Usage::Gpu, 599, false), (Usage::Gpu, 10, false), (Usage::Shared, 760, true), (Usage::Shared, 770, false)]
        {
            gauge.reset();
            gauge.update(&config, &memory(ram), usage, Instant::now());
            tokio::time::advance(Duration::from_secs(6)).await;
            assert_eq!(gauge.update(&config, &memory(ram), usage, Instant::now()).is_some(), pauses, "{usage:?} {ram}");
        }
        let mut low_vram = memory(5000);
        low_vram.vram_free_mib = Some(10);
        gauge.reset();
        gauge.update(&config, &low_vram, Usage::Shared, Instant::now());
        tokio::time::advance(Duration::from_secs(6)).await;
        assert!(gauge.update(&config, &low_vram, Usage::Cpu, Instant::now()).is_none());
    }
}
