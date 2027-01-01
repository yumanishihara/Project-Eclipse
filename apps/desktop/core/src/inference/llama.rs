//! llama.cpp as a managed `llama-server` child process.
//!
//! A separate process keeps a crash or an out-of-memory error in the native runtime
//! away from Eclipse, frees all memory reliably, and lets the runtime be replaced
//! without rebuilding the application. The server listens on the loopback interface
//! only and requires a random key that exists for one run and is passed through the
//! environment, not the command line.

use super::prompt;
use super::resources::{ProcessMemory, SEPARATE_TOKENS};
use super::{
    gguf, Attempt, ClassificationInput, Classifier, ConfigProblem, Device, DeviceReport, InferenceError, ModelInfo,
    RuntimeFactory, Subject,
};
use crate::model::{BackendMode, ModelConfig, ResourceConfig};
use crate::platform;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

/// The llama.cpp release Eclipse is developed against and ships with.
pub const PINNED_RELEASE: &str = "b13735";

/// Only these three answers can be generated.
const GRAMMAR: &str = r#"root ::= "{\"classification\":\"" ("PRODUCTIVE" | "NEUTRAL" | "UNPRODUCTIVE") "\"}""#;

pub fn runtime_file_name() -> &'static str {
    if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}

pub struct LlamaFactory {
    bundled: Option<PathBuf>,
    models: gguf::Inspector,
    ending: Arc<Ending>,
}

/// Processes that were told to end. A new one starts only after they are gone, because two
/// copies of the model could need more memory than there is.
#[derive(Default)]
struct Ending(Mutex<Vec<(Child, Option<platform::ChildGuard>)>>);

impl Ending {
    async fn finish(&self) -> Result<(), String> {
        loop {
            let Some((mut child, guard)) = self.0.lock().unwrap().pop() else { return Ok(()) };
            if tokio::time::timeout(END_LIMIT, child.wait()).await.is_err() {
                self.0.lock().unwrap().push((child, guard));
                return Err("An earlier llama.cpp process did not end.".into());
            }
        }
    }
}

const END_LIMIT: Duration = Duration::from_secs(10);

/// A llama.cpp process. It ends when this value is dropped, for example because loading was
/// cancelled, and when Eclipse itself ends.
struct Process {
    child: Option<Child>,
    guard: Option<platform::ChildGuard>,
    ending: Arc<Ending>,
}

impl Process {
    fn child(&mut self) -> &mut Child {
        self.child.as_mut().expect("present until it is dropped")
    }

    async fn end(&mut self) {
        let _ = self.child().start_kill();
        let _ = tokio::time::timeout(END_LIMIT, self.child().wait()).await;
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.start_kill();
                self.ending.0.lock().unwrap().push((child, self.guard.take()));
            }
        }
    }
}

impl LlamaFactory {
    /// `bundled` is where the installer puts the runtime.
    pub fn new(bundled: Option<PathBuf>) -> Self {
        Self { bundled, models: Default::default(), ending: Default::default() }
    }

    fn runtime(&self, config: &ModelConfig) -> Result<PathBuf, String> {
        let path = match &config.runtime_path {
            Some(path) => PathBuf::from(path),
            None => self.bundled.clone().ok_or("The llama.cpp runtime is not installed.")?,
        };
        validate_runtime(&path)?;
        Ok(path)
    }
}

/// Eclipse starts this file, so nothing but a llama-server is accepted.
pub fn validate_runtime(path: &Path) -> Result<(), String> {
    let name = path.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase());
    if !path.is_absolute() || name.as_deref() != Some(runtime_file_name()) {
        return Err(format!("Select the file {}.", runtime_file_name()));
    }
    if !path.is_file() {
        return Err("The llama.cpp runtime was not found.".into());
    }
    Ok(())
}

fn command(runtime: &Path) -> Command {
    let mut command = Command::new(runtime);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    // Settings for other llama.cpp installations must not change this one.
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("LLAMA_") {
            command.env_remove(name);
        }
    }
    // llama.cpp also loads libraries from the current folder, which could be anywhere.
    if let Some(folder) = runtime.parent() {
        command.current_dir(folder);
    }
    platform::prepare_background_process(&mut command);
    command
}

/// llama.cpp loads the drivers of every GPU and asks each one for its memory, also with `--device`.
/// With CUDA this creates a context in RAM and GPU memory. So a start does not see the GPU
/// interfaces it does not use. The search for GPUs still sees all of them.
fn unused_gpu_interfaces(device: Option<&Device>) -> Vec<(&'static str, &'static str)> {
    let uses = |interface: &str| device.is_some_and(|device| device.id.starts_with(interface));
    let mut hidden = Vec::new();
    if !uses("CUDA") {
        hidden.push(("CUDA_VISIBLE_DEVICES", "-1"));
    }
    if !uses("Vulkan") {
        // Read by the Vulkan loader, which ignores it if it is older than 2023.
        hidden.push(("VK_LOADER_DRIVERS_DISABLE", "*"));
    }
    hidden
}

#[async_trait]
impl RuntimeFactory for LlamaFactory {
    fn check(&self, config: &ModelConfig) -> Result<ModelInfo, ConfigProblem> {
        let model = config.model_path.as_ref().ok_or(ConfigProblem::NoModel)?;
        let info = self.models.inspect(Path::new(model)).map_err(ConfigProblem::BadModel)?;
        self.runtime(config).map_err(ConfigProblem::NoRuntime)?;
        Ok(info)
    }

    fn is_pinned(&self, config: &ModelConfig) -> bool {
        config.runtime_path.is_none()
    }

    async fn devices(&self, config: &ModelConfig) -> DeviceReport {
        let problem = |text: &str| DeviceReport { devices: Vec::new(), problem: Some(text.into()) };
        let runtime = match self.runtime(config) {
            Ok(runtime) => runtime,
            Err(message) => return problem(&message),
        };
        let run = async {
            let child = command(&runtime).args(["--log-verbosity", "4", "--list-devices"]).spawn()?;
            // The first look at a GPU can take long. After a crash, this process must end too.
            let _guard = platform::bind_child_lifetime(&child);
            child.wait_with_output().await
        };
        // The first start after an installation reads several hundred megabytes of GPU libraries.
        let output = match tokio::time::timeout(Duration::from_secs(60), run).await {
            Ok(Ok(output)) => output,
            Ok(Err(error)) => return problem(&format!("llama.cpp could not look for GPUs: {error}.")),
            Err(_) => return problem("llama.cpp took too long to look for GPUs."),
        };
        if !output.status.success() {
            return problem(&format!("llama.cpp could not look for GPUs ({}).", output.status));
        }
        let devices = parse_devices(&String::from_utf8_lossy(&output.stdout));
        if devices.is_empty() && !has_gpu_backend(&runtime) {
            return problem("The llama.cpp version in use has no GPU support.");
        }
        let log = String::from_utf8_lossy(&output.stderr);
        DeviceReport { devices, problem: log.lines().find_map(gpu_start_problem) }
    }

    async fn start(
        &self,
        config: &ModelConfig,
        resources: &ResourceConfig,
        attempt: &Attempt,
    ) -> Result<Arc<dyn Classifier>, String> {
        let device = attempt.device.as_ref();
        let begin = std::time::Instant::now();
        let runtime = self.runtime(config)?;
        let model = config.model_path.as_ref().ok_or("No model is selected.")?;
        self.ending.finish().await?;
        let port = free_port().map_err(|_| "No local port is available.")?;
        let key = crate::util::random_hex(32);
        let mut command = command(&runtime);
        command.env("LLAMA_API_KEY", &key).args(arguments(config, resources, attempt, model, port));
        command.envs(unused_gpu_interfaces(device));
        let mut child = command.spawn().map_err(|error| format!("llama.cpp could not be started: {error}."))?;
        // Fails only if the system refuses it. The model is still usable then, but the log
        // must explain a process that remains after a crash.
        let guard = platform::bind_child_lifetime(&child);
        let unguarded =
            guard.as_ref().err().map(|error| format!("; not bound to Eclipse: {error}")).unwrap_or_default();
        let id = child.id();

        let log = Arc::new(Mutex::new(StartLog::default()));
        if let Some(stderr) = child.stderr.take() {
            watch_output(stderr, log.clone());
        }
        if let Some(stdout) = child.stdout.take() {
            watch_output(stdout, log.clone());
        }
        let mut process = Process { child: Some(child), guard: guard.ok(), ending: self.ending.clone() };
        let client = reqwest::Client::builder()
            // System proxy settings must never see page content.
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "The local connection could not be prepared.")?;
        let base = format!("http://127.0.0.1:{port}");
        let deadline = tokio::time::Instant::now() + Duration::from_secs(config.load_timeout_seconds.into());
        loop {
            if let Ok(Some(status)) = process.child().try_wait() {
                let detail = log.lock().unwrap().error.clone();
                return Err(detail.unwrap_or_else(|| format!("llama.cpp stopped while loading ({status}).")));
            }
            let health = client.get(format!("{base}/health")).timeout(Duration::from_secs(2)).send().await;
            // 503 means that the model is still loading.
            if health.is_ok_and(|response| response.status().is_success()) {
                break;
            }
            if tokio::time::Instant::now() > deadline {
                process.end().await;
                return Err("Loading the model took too long.".into());
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let (layers, buffers, on_device, elsewhere) = {
            let log = log.lock().unwrap();
            let on_device = device.is_some_and(|device| log.uses(&device.id));
            (log.layers, log.buffers(), on_device, device.and_then(|device| log.mostly_elsewhere(&device.id)))
        };
        if device.is_some() && matches!(layers, Some((0, _))) {
            process.end().await;
            return Err("Not enough GPU memory: llama.cpp put no part of the model on the GPU.".into());
        }
        // Another version may report this differently. "GPU only" needs evidence.
        if device.is_some() && layers.is_none() && !on_device && config.backend == BackendMode::Gpu {
            process.end().await;
            return Err("llama.cpp did not confirm that the model is on the GPU.".into());
        }
        let loaded = begin.elapsed();
        let mut server = LlamaServer {
            process: tokio::sync::Mutex::new(process),
            id,
            client,
            base,
            key,
            backend: match (device, elsewhere) {
                (Some(device), Some((used, total))) => format!(
                    "GPU and CPU: {used} of {total} MB of the model on {}, which cannot calculate with the rest",
                    device.label()
                ),
                _ => describe(layers, device),
            },
            details: String::new(),
            context_tokens: config.context_tokens,
            output_tokens: config.max_output_tokens,
            separate: attempt.separate,
            reused: AtomicU64::new(u64::MAX),
            starting: Default::default(),
        };
        // Fills the prompt cache, so that the first page is not slower than the others.
        match tokio::time::timeout_at(deadline, server.warm()).await {
            Ok(Ok(())) => {
                server.details = format!(
                    "layers on the GPU: {}; memory: {buffers}; context {} tokens; batch: llama.cpp default; \
                     loaded in {:.1} s; first answer in {:.1} s{unguarded}",
                    layers.map_or("unknown".into(), |(used, total)| format!("{used} of {total}")),
                    config.context_tokens,
                    loaded.as_secs_f32(),
                    (begin.elapsed() - loaded).as_secs_f32(),
                );
                Ok(Arc::new(server))
            }
            // The log explains a crash better than the lost connection.
            Ok(Err(InferenceError::Runtime(message))) => Err(log.lock().unwrap().error.clone().unwrap_or(message)),
            _ => Err("The model did not answer a test question.".into()),
        }
    }
}

fn arguments(
    config: &ModelConfig,
    resources: &ResourceConfig,
    attempt: &Attempt,
    model: &str,
    port: u16,
) -> Vec<String> {
    let mut arguments: Vec<String> =
        ["--host", "127.0.0.1", "--no-ui", "--no-slots", "--offline", "--jinja"].map(String::from).to_vec();
    let mut option = |name: &str, value: String| arguments.extend([name.to_string(), value]);
    option("--model", model.to_string());
    option("--port", port.to_string());
    // Otherwise each question about an application or a task replaces the instructions for pages,
    // and on a slow processor the next page alone would take longer than its time limit.
    let (slots, more) = if attempt.separate { (2, SEPARATE_TOKENS) } else { (1, 0) };
    option("--parallel", slots.to_string());
    option("--ctx-size", (config.context_tokens + more).to_string());
    option("--threads", threads(config).to_string());
    option("--reasoning", "off".into());
    option("--cache-ram", "0".into());
    // Level 4 reports how many layers are on the GPU. It does not contain prompts.
    option("--log-verbosity", "4".into());
    match &attempt.device {
        None => {
            option("--device", "none".into());
            option("--gpu-layers", "0".into());
        }
        Some(device) => {
            // Without this, llama.cpp could spread the model over several GPUs.
            option("--device", device.id.clone());
            match config.gpu_layers {
                _ if attempt.whole => {
                    option("--fit", "off".into());
                    option("--gpu-layers", "all".into());
                    // llama.cpp keeps the token embeddings in RAM otherwise, 515 MiB with Qwen3.5-4B.
                    option("--override-tensor", format!("^token_embd\\.weight$={}", device.id));
                }
                Some(layers) => option("--gpu-layers", layers.to_string()),
                None => {
                    option("--fit", "on".into());
                    option("--fit-target", resources.vram_margin_mib.to_string());
                }
            }
        }
    }
    if config.runtime_path.is_none() {
        // Other versions may not know these options. By default llama.cpp maps the file, and then
        // a second copy of the model occupies RAM besides the one in use. "dio" also keeps it out
        // of the file cache but needs 256 MiB for transfers to a GPU, where "none" needs 4 MiB.
        option("--load-mode", if attempt.device.is_some() { "none" } else { "dio" }.into());
        // Copies of the model state in RAM, 50 MiB each with Qwen3.5-4B. Two are enough to reuse
        // the instructions, which are the same for every page.
        option("--ctx-checkpoints", "2".into());
        if attempt.separate {
            arguments.push("--kv-unified".into());
        }
        if attempt.compact {
            arguments.push("--no-repack".into());
        }
    }
    arguments
}

fn threads(config: &ModelConfig) -> u32 {
    config.threads.or_else(platform::fast_cores).unwrap_or_else(|| {
        let logical = std::thread::available_parallelism().map_or(4, |count| count.get() as u32);
        (logical / 2).clamp(1, 8)
    })
}

fn free_port() -> std::io::Result<u16> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr().map(|address| address.port())
}

fn describe(layers: Option<(u32, u32)>, device: Option<&Device>) -> String {
    match (layers, device) {
        (Some((0, _)), _) | (_, None) => "CPU".into(),
        (None, Some(device)) => format!("GPU: {} (llama.cpp did not confirm the layers)", device.label()),
        (Some((used, total)), Some(device)) if used >= total => format!("GPU: {}", device.label()),
        (Some((used, total)), Some(device)) => {
            format!("GPU and CPU: {used} of {total} layers on {}", device.label())
        }
    }
}

/// Official Windows builds have one library per backend next to the program. A build
/// without any `ggml-*` library may contain GPU support in the program itself.
fn has_gpu_backend(runtime: &Path) -> bool {
    let Some(Ok(entries)) = runtime.parent().map(std::fs::read_dir) else { return true };
    let names: Vec<String> =
        entries.flatten().map(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase()).collect();
    let has = |backends: &[&str]| {
        names.iter().any(|name| backends.iter().any(|backend| name.contains(&format!("ggml-{backend}"))))
    };
    has(&["cuda", "vulkan", "hip", "sycl", "opencl", "openvino", "metal"]) || !has(&["cpu"])
}

/// The few facts Eclipse needs from the runtime's log. The log itself is discarded.
#[derive(Default)]
struct StartLog {
    layers: Option<(u32, u32)>,
    /// Sizes in MiB by use, for example "CUDA0 model".
    buffers: BTreeMap<String, f64>,
    error: Option<String>,
}

/// Why a GPU backend did not start. A computer without such a GPU is not a problem.
fn gpu_start_problem(line: &str) -> Option<String> {
    let (_, reason) = line.split_once("failed to initialize CUDA: ")?;
    let expected = ["(null)", "no CUDA-capable device"].iter().any(|text| reason.contains(text));
    (!expected).then(|| format!("CUDA could not be started: {}. Update the NVIDIA driver.", reason.trim()))
}

fn memory_problem(line: &str) -> Option<&'static str> {
    let failed = [
        "unable to allocate",
        "failed to allocate",
        "malloc failed",
        "out of memory",
        "bad_alloc",
        "outofdevicememory",
    ];
    if !failed.iter().any(|text| line.contains(text)) {
        return None;
    }
    let host = ["_host", "cpu", "bad_alloc", "pinned"].iter().any(|text| line.contains(text));
    let gpu = ["cuda", "vulkan", "outofdevicememory", "vk::"].iter().any(|text| line.contains(text));
    Some(match (host, gpu) {
        (false, true) => "The GPU ran out of memory while the model was loading.",
        (true, _) => "Not enough system RAM to load the model.",
        (false, false) => "llama.cpp could not get the memory it needs.",
    })
}

impl StartLog {
    fn read(&mut self, line: &str) {
        if let Some((_, rest)) = line.split_once("offloaded ") {
            let numbers: Vec<u32> = rest.split(['/', ' ']).take(2).filter_map(|number| number.parse().ok()).collect();
            if let [used, total] = numbers[..] {
                self.layers = Some((used, total));
            }
        }
        // For example "load_tensors:  CUDA0 model buffer size =  2380.10 MiB". The first ones can
        // belong to a trial run without real memory, so the last value counts.
        if let Some((name, size)) = line.split_once(" buffer size = ") {
            let name = name.rsplit_once(": ").map_or(name, |(_, name)| name).trim();
            if let Some(size) = size.trim().strip_suffix(" MiB").and_then(|size| size.parse().ok()) {
                self.buffers.insert(name.split_whitespace().collect::<Vec<_>>().join(" "), size);
            }
        }
        let lower = line.to_ascii_lowercase();
        if self.error.is_none() {
            self.error = gpu_start_problem(line).or_else(|| memory_problem(&lower).map(String::from));
        }
        let known = [
            ("unknown model architecture", "This llama.cpp version does not support the model."),
            ("couldn't bind", "The local port was already in use."),
            ("failed to load model", "llama.cpp could not load the model."),
            ("invalid argument", "This llama.cpp version does not support an option Eclipse needs."),
        ];
        // The first problem is usually the cause of the later ones.
        if self.error.is_none() {
            self.error = known.iter().find(|(text, _)| lower.contains(text)).map(|(_, message)| message.to_string());
        }
    }
}

impl StartLog {
    /// Whether a part of the model itself is in the memory of this device.
    fn uses(&self, device: &str) -> bool {
        self.buffers.iter().any(|(name, size)| *name == format!("{device} model") && *size >= 1.0)
    }

    /// The weights on this device and all weights in MiB, if most of them are not on it. llama.cpp
    /// counts every layer as "offloaded" that it assigned to a GPU, but keeps weights in RAM that the
    /// GPU cannot calculate with. The GPU of a virtual Mac has nearly all of them there.
    fn mostly_elsewhere(&self, device: &str) -> Option<(u64, u64)> {
        let own = format!("{device} model");
        let weights = |own_only: bool| -> f64 {
            let all = self.buffers.iter().filter(|(name, _)| name.ends_with(" model"));
            all.filter(|(name, _)| !own_only || **name == own).map(|(_, size)| size).sum()
        };
        let (used, total) = (weights(true), weights(false));
        (used < total / 2.0 && self.layers.is_some_and(|(used, total)| used >= total))
            .then_some((used as u64, total as u64))
    }

    fn buffers(&self) -> String {
        let list: Vec<String> = self
            .buffers
            .iter()
            .filter(|(_, size)| **size >= 0.5)
            .map(|(name, size)| format!("{name} {size:.0} MiB"))
            .collect();
        if list.is_empty() {
            "not reported".into()
        } else {
            list.join(", ")
        }
    }
}

fn watch_output(stream: impl AsyncRead + Unpin + Send + 'static, log: Arc<Mutex<StartLog>>) {
    // Must run for the whole lifetime of the process: a full pipe would stop it.
    tokio::spawn(async move {
        let mut lines = BufReader::new(stream).split(b'\n');
        while let Ok(Some(line)) = lines.next_segment().await {
            log.lock().unwrap().read(&String::from_utf8_lossy(&line));
        }
    });
}

/// Lines such as `  Vulkan0: NVIDIA GeForce RTX 4060 (8188 MiB, 7500 MiB free)`.
/// On macOS the list also contains `BLAS: Accelerate (0 MiB, 0 MiB free)`, which is the CPU.
fn parse_devices(output: &str) -> Vec<Device> {
    output
        .lines()
        .filter_map(|line| {
            let (id, rest) = line.strip_prefix("  ")?.split_once(": ").filter(|(id, _)| *id != "BLAS")?;
            let (name, memory) = rest.rsplit_once(" (")?;
            let (total, free) = memory.strip_suffix(" MiB free)")?.split_once(" MiB, ")?;
            Some(Device {
                id: id.into(),
                name: name.into(),
                total_mib: total.parse().ok()?,
                free_mib: free.parse().ok()?,
            })
        })
        .collect()
}

struct LlamaServer {
    process: tokio::sync::Mutex<Process>,
    id: Option<u32>,
    client: reqwest::Client,
    base: String,
    key: String,
    backend: String,
    details: String,
    context_tokens: u32,
    output_tokens: u32,
    /// Pages use the first of two slots, and all other questions use the second one.
    separate: bool,
    reused: AtomicU64,
    /// Held while the server has not reported the start of a request about an Incognito page.
    starting: Arc<tokio::sync::Mutex<()>>,
}

impl LlamaServer {
    /// Sends a request with `return_progress`. The headers arrive when the slot starts to work
    /// on it. Until then the request is not cancelled, even if nobody waits any more.
    async fn begin(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response, InferenceError> {
        let lost = || InferenceError::Runtime("The connection to llama.cpp was lost.".into());
        let guard = self.starting.clone().lock_owned().await;
        let started = tokio::spawn(async move {
            let response = request.send().await;
            drop(guard);
            response
        });
        started.await.map_err(|_| lost())?.map_err(|_| lost())
    }
}

/// Turns the parts of a streamed answer into the form of an ordinary one.
fn joined(stream: &str) -> Value {
    let (mut content, mut timings) = (String::new(), Value::Null);
    for line in stream.lines().filter_map(|line| line.strip_prefix("data: ")) {
        let part: Value = serde_json::from_str(line).unwrap_or_default();
        content += part["choices"][0]["delta"]["content"].as_str().unwrap_or_default();
        if part["timings"].is_object() {
            timings = part["timings"].clone();
        }
    }
    json!({ "choices": [{ "message": { "content": content } }], "timings": timings })
}

#[async_trait]
impl Classifier for LlamaServer {
    async fn classify(&self, input: &ClassificationInput) -> Result<String, InferenceError> {
        let mut input = input.clone();
        loop {
            let prompt = prompt::build(&input, self.context_tokens, self.output_tokens);
            let mut body = json!({
                "messages": [
                    { "role": "system", "content": prompt.system },
                    { "role": "user", "content": prompt.user },
                ],
                "temperature": 0,
                "max_tokens": self.output_tokens,
                "cache_prompt": !input.incognito,
                "stream": input.incognito,
                "return_progress": input.incognito,
                "grammar": GRAMMAR,
                "chat_template_kwargs": { "enable_thinking": false },
            });
            if self.separate {
                body["id_slot"] = json!(if input.subject == Subject::Page { 0 } else { 1 });
            }
            // Dropping this future closes the connection, which cancels the generation.
            let lost = |_| InferenceError::Runtime("The connection to llama.cpp was lost.".into());
            let request = self.client.post(format!("{}/v1/chat/completions", self.base)).bearer_auth(&self.key);
            let response = if input.incognito {
                self.begin(request.json(&body)).await?
            } else {
                request.json(&body).send().await.map_err(lost)?
            };
            let status = response.status();
            let value: Value = if input.incognito && status.is_success() {
                joined(&response.text().await.map_err(lost)?)
            } else {
                response.json().await.map_err(|_| InferenceError::InvalidOutput)?
            };
            if status.is_success() {
                let reused = value["timings"]["cache_n"].as_u64();
                self.reused.store(reused.unwrap_or(u64::MAX), Ordering::Relaxed);
                return value["choices"][0]["message"]["content"]
                    .as_str()
                    .map(String::from)
                    .ok_or(InferenceError::InvalidOutput);
            }
            // The token estimate was too low. The title and tasks are enough for an answer.
            if value["error"]["type"] == "exceed_context_size_error"
                && !(input.page.excerpt.is_empty() && input.page.headings.is_empty())
            {
                input.page.excerpt.clear();
                input.page.headings.clear();
                continue;
            }
            return Err(InferenceError::Runtime(format!("llama.cpp reported error {}.", status.as_u16())));
        }
    }

    async fn warm(&self) -> Result<(), InferenceError> {
        let page = ClassificationInput {
            subject: Subject::Page,
            tasks: vec!["Study".into()],
            url: "https://example.com/".into(),
            host: "example.com".into(),
            program: String::new(),
            page: Default::default(),
            explanation: None,
            incognito: false,
        };
        self.classify(&page).await.map(|_| ())
    }

    /// The slot for pages holds the state of the last one. A new prompt without reuse
    /// replaces the state and its checkpoints. The server has no other cache (`--cache-ram 0`),
    /// and it cannot save slots to a file without an option that Eclipse does not set.
    ///
    /// A request that was cancelled at once may not have reached the slot yet. It has to start
    /// first, otherwise it would come after the clearing. See [`LlamaServer::begin`].
    async fn clear(&self) -> bool {
        let _started = self.starting.clone().lock_owned().await;
        let mut body = json!({ "prompt": "-", "n_predict": 1, "temperature": 0, "cache_prompt": false });
        if self.separate {
            body["id_slot"] = json!(0);
        }
        let answer =
            self.client.post(format!("{}/completion", self.base)).bearer_auth(&self.key).json(&body).send().await;
        answer.is_ok_and(|answer| answer.status().is_success())
    }

    fn reused_tokens(&self) -> Option<u64> {
        Some(self.reused.load(Ordering::Relaxed)).filter(|count| *count != u64::MAX)
    }

    async fn is_alive(&self) -> bool {
        matches!(self.process.lock().await.child().try_wait(), Ok(None))
    }

    fn backend(&self) -> String {
        self.backend.clone()
    }

    fn details(&self) -> String {
        self.details.clone()
    }

    fn memory(&self) -> Option<ProcessMemory> {
        self.id.and_then(platform::process_memory)
    }

    async fn shutdown(&self) {
        self.process.lock().await.end().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_list_is_parsed() {
        let output = "Available devices:\n  Vulkan0: NVIDIA GeForce RTX 4060 (Laptop) (8188 MiB, 7500 MiB free)\n  Vulkan1: AMD Radeon(TM) 860M Graphics (7900 MiB, 7000 MiB free)\n";
        let devices = parse_devices(output);
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].name, "NVIDIA GeForce RTX 4060 (Laptop)");
        assert_eq!((devices[0].total_mib, devices[0].free_mib), (8188, 7500));
        assert!(parse_devices("Available devices:\n  (none)\n").is_empty());
        let mac =
            "  MTL0: Apple Paravirtual device (4778 MiB, 4778 MiB free)\n  BLAS: Accelerate (0 MiB, 0 MiB free)\n";
        assert_eq!(parse_devices(mac).iter().map(|device| device.id.as_str()).collect::<Vec<_>>(), ["MTL0"]);
    }

    #[test]
    fn a_start_sees_only_the_gpu_interface_it_uses() {
        let hidden = |id: Option<&str>| {
            let device = id.map(|id| Device { id: id.into(), name: "GPU".into(), total_mib: 0, free_mib: 0 });
            unused_gpu_interfaces(device.as_ref())
        };
        let (cuda, vulkan) = (("CUDA_VISIBLE_DEVICES", "-1"), ("VK_LOADER_DRIVERS_DISABLE", "*"));
        assert_eq!(hidden(Some("CUDA0")), [vulkan]);
        assert_eq!(hidden(Some("Vulkan1")), [cuda]);
        assert_eq!(hidden(None), [cuda, vulkan]);
    }

    #[test]
    fn a_runtime_without_gpu_support_is_recognized() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = directory.path().join(runtime_file_name());
        assert!(has_gpu_backend(&runtime), "a single file may contain everything");
        std::fs::write(directory.path().join("ggml-cpu-haswell.dll"), "").unwrap();
        assert!(!has_gpu_backend(&runtime));
        std::fs::write(directory.path().join("ggml-cuda.dll"), "").unwrap();
        assert!(has_gpu_backend(&runtime));
    }

    /// Reported by the pinned release for Qwen3.5-4B on the GPU of a virtual Mac.
    #[test]
    fn layers_on_a_gpu_do_not_prove_that_the_weights_are_there() {
        let log = |lines: &[&str]| {
            let mut log = StartLog::default();
            lines.iter().for_each(|line| log.read(line));
            log
        };
        let offloaded = "load_tensors: offloaded 33/33 layers to GPU";
        let virtual_mac = log(&[
            offloaded,
            "load_tensors:   CPU model buffer size =     3.00 MiB",
            "load_tensors:   CPU_REPACK model buffer size =  2103.00 MiB",
            "load_tensors:   MTL0 model buffer size =   498.00 MiB",
            "llama_context:   MTL0 compute buffer size =    60.00 MiB",
        ]);
        assert_eq!(virtual_mac.mostly_elsewhere("MTL0"), Some((498, 2604)));
        let gpu = log(&[
            offloaded,
            "load_tensors:   CPU_Mapped model buffer size =   515.00 MiB",
            "load_tensors:   CUDA0 model buffer size =  2380.10 MiB",
        ]);
        assert_eq!(gpu.mostly_elsewhere("CUDA0"), None, "the embeddings are in RAM on purpose");
        // A part was planned, and the number of layers says so already. Or nothing is known.
        let part = log(&[
            "offloaded 8/33 layers to GPU",
            "CPU model buffer size = 2000.00 MiB",
            "CUDA0 model buffer size = 500.00 MiB",
        ]);
        assert_eq!(part.mostly_elsewhere("CUDA0"), None);
        assert_eq!(log(&[offloaded]).mostly_elsewhere("CUDA0"), None);
    }

    #[test]
    fn log_facts_are_recognized() {
        let mut log = StartLog::default();
        log.read("0.00 I load_tensors: offloaded 20/33 layers to GPU");
        assert_eq!(log.layers, Some((20, 33)));
        let device = parse_devices("  CUDA0: NVIDIA GeForce RTX 5050 (8151 MiB, 7000 MiB free)").remove(0);
        let device = Some(&device);
        assert_eq!(describe(log.layers, device), "GPU and CPU: 20 of 33 layers on NVIDIA GeForce RTX 5050 (CUDA)");
        assert_eq!(describe(Some((33, 33)), device), "GPU: NVIDIA GeForce RTX 5050 (CUDA)");
        assert!(describe(None, device).contains("did not confirm"));
        assert_eq!(describe(Some((0, 33)), None), "CPU");
        log.read("0.00.374 I load_tensors:        CUDA0 model buffer size =     0.00 MiB");
        log.read("0.00.374 I load_tensors:        CUDA0 model buffer size =  2379.83 MiB");
        log.read("0.00.374 I sched_reserve:  CUDA_Host compute buffer size =    22.02 MiB\r");
        assert_eq!(log.buffers(), "CUDA0 model 2380 MiB, CUDA_Host compute 22 MiB");
        assert_eq!(log.error, None);
        log.read("error loading model: unknown model architecture: 'future'");
        log.read("failed to load model");
        assert!(log.error.unwrap().contains("does not support the model"));
    }

    #[test]
    fn memory_problems_are_told_apart() {
        let error = |line: &str| {
            let mut log = StartLog::default();
            log.read(line);
            log.error.unwrap_or_default()
        };
        for line in [
            "alloc_buffer: allocating 2379.83 MiB on device 0: cudaMalloc failed: out of memory",
            "error loading model: unable to allocate CUDA0 buffer",
            "ggml_vulkan: Device memory allocation failed: vk::Device::allocateMemory: ErrorOutOfDeviceMemory",
        ] {
            assert!(error(line).contains("GPU ran out of memory"), "{line}: {}", error(line));
        }
        for line in ["unable to allocate CPU buffer", "std::bad_alloc", "unable to allocate CUDA_Host buffer"] {
            assert!(error(line).contains("system RAM"), "{line}: {}", error(line));
        }
        assert!(error("failed to initialize CUDA: driver is insufficient").contains("Update the NVIDIA driver"));
        for harmless in ["(null)", "no CUDA-capable device is detected"] {
            assert_eq!(error(&format!("ggml_cuda_init: failed to initialize CUDA: {harmless}")), "");
        }
    }

    #[test]
    fn server_is_local_and_the_key_is_not_an_argument() {
        let config = ModelConfig::default();
        let resources = ResourceConfig::default();
        let device = parse_devices("  CUDA0: NVIDIA GeForce RTX 5050 (8151 MiB, 7000 MiB free)").remove(0);
        let line = |config: &ModelConfig, device: Option<&Device>, whole| {
            let attempt = Attempt {
                device: device.cloned(),
                whole,
                host_weights: !whole,
                compact: false,
                separate: false,
                ram_mib: 0,
                vram_mib: 0,
            };
            arguments(config, &resources, &attempt, "m.gguf", 1234).join(" ")
        };
        let gpu = line(&config, Some(&device), false);
        assert!(gpu.contains("--device CUDA0") && gpu.contains("--load-mode none") && !gpu.contains("override"));
        assert!(gpu.contains("--host 127.0.0.1") && gpu.contains("--fit on") && gpu.contains("--ctx-size 2048"));
        assert!(!gpu.contains("api-key"));
        let whole = line(&config, Some(&device), true);
        assert!(whole.contains("--gpu-layers all") && whole.contains("--fit off"));
        assert!(whole.contains(r"--override-tensor ^token_embd\.weight$=CUDA0"), "{whole}");
        let cpu = line(&config, None, false);
        assert!(cpu.contains("--gpu-layers 0") && cpu.contains("--device none") && !cpu.contains("--fit"));
        assert!(cpu.contains("--load-mode dio"));
        let other = ModelConfig { runtime_path: Some("other".into()), ..config.clone() };
        let other = line(&other, None, false);
        assert!(!other.contains("--load-mode") && !other.contains("--ctx-checkpoints"));
        assert!(cpu.contains("--parallel 1 --ctx-size 2048") && !cpu.contains("--kv-unified"));
        let two = Attempt {
            device: None,
            whole: false,
            host_weights: true,
            compact: true,
            separate: true,
            ram_mib: 0,
            vram_mib: 0,
        };
        let two = arguments(&config, &resources, &two, "m.gguf", 1234).join(" ");
        assert!(two.contains("--parallel 2 --ctx-size 3072") && two.contains("--kv-unified --no-repack"));
        let fixed = ModelConfig { gpu_layers: Some(12), ..config };
        assert!(line(&fixed, Some(&device), false).contains("--gpu-layers 12"));
    }

    #[test]
    fn only_a_llama_server_is_accepted_as_runtime() {
        let directory = tempfile::tempdir().unwrap();
        let other = directory.path().join("cmd.exe");
        std::fs::write(&other, "").unwrap();
        assert!(validate_runtime(&other).is_err());
        assert!(validate_runtime(Path::new(runtime_file_name())).is_err());
        let server = directory.path().join(runtime_file_name());
        assert!(validate_runtime(&server).unwrap_err().contains("not found"));
        std::fs::write(&server, "").unwrap();
        assert!(validate_runtime(&server).is_ok());
    }
}
