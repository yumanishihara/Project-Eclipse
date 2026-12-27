//! llama.cpp as a managed `llama-server` child process.
//!
//! A separate process keeps a crash or an out-of-memory error in the native runtime
//! away from Eclipse, frees all memory reliably, and lets the runtime be replaced
//! without rebuilding the application. The server listens on the loopback interface
//! only and requires a random key that exists for one run and is passed through the
//! environment, not the command line.

use super::prompt;
use super::{
    gguf, ClassificationInput, Classifier, ConfigProblem, Device, DeviceReport, InferenceError, ModelInfo,
    RuntimeFactory,
};
use crate::model::{ModelConfig, ResourceConfig};
use crate::platform;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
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
    /// Where the installer puts the runtime.
    pub bundled: Option<PathBuf>,
}

impl LlamaFactory {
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

#[async_trait]
impl RuntimeFactory for LlamaFactory {
    fn check(&self, config: &ModelConfig) -> Result<ModelInfo, ConfigProblem> {
        let model = config.model_path.as_ref().ok_or(ConfigProblem::NoModel)?;
        let info = gguf::inspect(Path::new(model)).map_err(ConfigProblem::BadModel)?;
        self.runtime(config).map_err(ConfigProblem::NoRuntime)?;
        Ok(info)
    }

    async fn devices(&self, config: &ModelConfig) -> DeviceReport {
        let problem = |text: &str| DeviceReport { devices: Vec::new(), problem: Some(text.into()) };
        let runtime = match self.runtime(config) {
            Ok(runtime) => runtime,
            Err(message) => return problem(&message),
        };
        let run = command(&runtime).arg("--list-devices").output();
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
        DeviceReport { devices, problem: None }
    }

    async fn start(
        &self,
        config: &ModelConfig,
        resources: &ResourceConfig,
        device: Option<&Device>,
    ) -> Result<Arc<dyn Classifier>, String> {
        let runtime = self.runtime(config)?;
        let model = config.model_path.as_ref().ok_or("No model is selected.")?;
        let port = free_port().map_err(|_| "No local port is available.")?;
        let key = crate::util::random_hex(32);
        let mut command = command(&runtime);
        command.env("LLAMA_API_KEY", &key).args(arguments(config, resources, device, model, port));
        let mut child = command.spawn().map_err(|error| format!("llama.cpp could not be started: {error}."))?;
        let guard = platform::bind_child_lifetime(&child);

        let log = Arc::new(Mutex::new(StartLog::default()));
        if let Some(stderr) = child.stderr.take() {
            watch_output(stderr, log.clone());
        }
        if let Some(stdout) = child.stdout.take() {
            watch_output(stdout, log.clone());
        }
        let client = reqwest::Client::builder()
            // System proxy settings must never see page content.
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "The local connection could not be prepared.")?;
        let base = format!("http://127.0.0.1:{port}");
        let deadline = tokio::time::Instant::now() + Duration::from_secs(config.load_timeout_seconds.into());
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                let detail = log.lock().unwrap().error.clone();
                return Err(detail.unwrap_or_else(|| format!("llama.cpp stopped while loading ({status}).")));
            }
            let health = client.get(format!("{base}/health")).timeout(Duration::from_secs(2)).send().await;
            // 503 means that the model is still loading.
            if health.is_ok_and(|response| response.status().is_success()) {
                break;
            }
            if tokio::time::Instant::now() > deadline {
                let _ = child.kill().await;
                return Err("Loading the model took too long.".into());
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let layers = log.lock().unwrap().layers;
        if device.is_some() && config.gpu_layers.is_none() && matches!(layers, Some((0, _))) {
            let _ = child.kill().await;
            return Err("No part of the model fits into the free GPU memory.".into());
        }
        let server = LlamaServer {
            child: tokio::sync::Mutex::new(child),
            _guard: guard,
            client,
            base,
            key,
            backend: describe(layers, device),
            context_tokens: config.context_tokens,
            output_tokens: config.max_output_tokens,
        };
        // Fills the prompt cache, so that the first page is not slower than the others.
        let warm_up = ClassificationInput {
            tasks: vec!["Study".into()],
            url: "https://example.com/".into(),
            host: "example.com".into(),
            page: Default::default(),
            explanation: None,
        };
        match tokio::time::timeout_at(deadline, server.classify(&warm_up)).await {
            Ok(Ok(_)) => Ok(Arc::new(server)),
            Ok(Err(InferenceError::Runtime(message))) => Err(message),
            _ => Err("The model did not answer a test question.".into()),
        }
    }
}

fn arguments(
    config: &ModelConfig,
    resources: &ResourceConfig,
    device: Option<&Device>,
    model: &str,
    port: u16,
) -> Vec<String> {
    let mut arguments: Vec<String> =
        ["--host", "127.0.0.1", "--parallel", "1", "--no-ui", "--no-slots", "--offline", "--jinja"]
            .map(String::from)
            .to_vec();
    let mut option = |name: &str, value: String| arguments.extend([name.to_string(), value]);
    option("--model", model.to_string());
    option("--port", port.to_string());
    option("--ctx-size", config.context_tokens.to_string());
    option("--threads", threads(config).to_string());
    option("--reasoning", "off".into());
    option("--cache-ram", "0".into());
    // Level 4 reports how many layers are on the GPU. It does not contain prompts.
    option("--log-verbosity", "4".into());
    match device {
        None => {
            option("--device", "none".into());
            option("--gpu-layers", "0".into());
        }
        Some(device) => {
            // Without this, llama.cpp could spread the model over several GPUs.
            option("--device", device.id.clone());
            match config.gpu_layers {
                Some(layers) => option("--gpu-layers", layers.to_string()),
                None => {
                    option("--fit", "on".into());
                    option("--fit-target", resources.vram_margin_mib.to_string());
                }
            }
        }
    }
    if config.runtime_path.is_none() {
        // Reads the file in small pieces. By default llama.cpp maps it, and then a second copy
        // of the model occupies RAM besides the one in use. Other versions may not know this.
        option("--load-mode", "dio".into());
    }
    arguments
}

fn threads(config: &ModelConfig) -> u32 {
    config.threads.unwrap_or_else(|| {
        let logical = std::thread::available_parallelism().map_or(4, |count| count.get() as u32);
        (logical / 2).clamp(1, 8)
    })
}

fn free_port() -> std::io::Result<u16> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr().map(|address| address.port())
}

fn describe(layers: Option<(u32, u32)>, device: Option<&Device>) -> String {
    match (layers, device) {
        (Some((0, _)) | None, _) | (_, None) => "CPU".into(),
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
    error: Option<String>,
}

impl StartLog {
    fn read(&mut self, line: &str) {
        if let Some((_, rest)) = line.split_once("offloaded ") {
            let numbers: Vec<u32> = rest.split(['/', ' ']).take(2).filter_map(|number| number.parse().ok()).collect();
            if let [used, total] = numbers[..] {
                self.layers = Some((used, total));
            }
        }
        let lower = line.to_ascii_lowercase();
        let known = [
            ("unknown model architecture", "This llama.cpp version does not support the model."),
            ("unable to allocate", "There was not enough memory to load the model."),
            ("failed to allocate", "There was not enough memory to load the model."),
            ("out of memory", "There was not enough memory to load the model."),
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
fn parse_devices(output: &str) -> Vec<Device> {
    output
        .lines()
        .filter_map(|line| {
            let (id, rest) = line.strip_prefix("  ")?.split_once(": ")?;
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
    child: tokio::sync::Mutex<Child>,
    /// Ends the process if Eclipse itself ends unexpectedly.
    _guard: platform::ChildGuard,
    client: reqwest::Client,
    base: String,
    key: String,
    backend: String,
    context_tokens: u32,
    output_tokens: u32,
}

#[async_trait]
impl Classifier for LlamaServer {
    async fn classify(&self, input: &ClassificationInput) -> Result<String, InferenceError> {
        let mut input = input.clone();
        loop {
            let prompt = prompt::build(&input, self.context_tokens, self.output_tokens);
            let body = json!({
                "messages": [
                    { "role": "system", "content": prompt.system },
                    { "role": "user", "content": prompt.user },
                ],
                "temperature": 0,
                "max_tokens": self.output_tokens,
                "cache_prompt": true,
                "grammar": GRAMMAR,
                "chat_template_kwargs": { "enable_thinking": false },
            });
            // Dropping this future closes the connection, which cancels the generation.
            let response = self
                .client
                .post(format!("{}/v1/chat/completions", self.base))
                .bearer_auth(&self.key)
                .json(&body)
                .send()
                .await
                .map_err(|_| InferenceError::Runtime("The connection to llama.cpp was lost.".into()))?;
            let status = response.status();
            let value: Value = response.json().await.map_err(|_| InferenceError::InvalidOutput)?;
            if status.is_success() {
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

    async fn is_alive(&self) -> bool {
        matches!(self.child.lock().await.try_wait(), Ok(None))
    }

    fn backend(&self) -> String {
        self.backend.clone()
    }

    async fn shutdown(&self) {
        let _ = self.child.lock().await.kill().await;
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

    #[test]
    fn log_facts_are_recognized() {
        let mut log = StartLog::default();
        log.read("0.00 I load_tensors: offloaded 20/33 layers to GPU");
        assert_eq!(log.layers, Some((20, 33)));
        let device = parse_devices("  CUDA0: NVIDIA GeForce RTX 5050 (8151 MiB, 7000 MiB free)").remove(0);
        let device = Some(&device);
        assert_eq!(describe(log.layers, device), "GPU and CPU: 20 of 33 layers on NVIDIA GeForce RTX 5050 (CUDA)");
        assert_eq!(describe(Some((33, 33)), device), "GPU: NVIDIA GeForce RTX 5050 (CUDA)");
        assert_eq!(describe(None, device), "CPU");
        assert_eq!(describe(Some((0, 33)), None), "CPU");
        log.read("error loading model: unknown model architecture: 'future'");
        log.read("failed to load model");
        assert!(log.error.unwrap().contains("does not support the model"));
    }

    #[test]
    fn server_is_local_and_the_key_is_not_an_argument() {
        let config = ModelConfig::default();
        let resources = ResourceConfig::default();
        let device = parse_devices("  CUDA0: NVIDIA GeForce RTX 5050 (8151 MiB, 7000 MiB free)").remove(0);
        let gpu = arguments(&config, &resources, Some(&device), "m.gguf", 1234).join(" ");
        assert!(gpu.contains("--device CUDA0") && gpu.contains("--load-mode dio"));
        assert!(gpu.contains("--host 127.0.0.1") && gpu.contains("--fit on") && gpu.contains("--ctx-size 2048"));
        assert!(!gpu.contains("api-key"));
        let cpu = arguments(&config, &resources, None, "m.gguf", 1234).join(" ");
        assert!(cpu.contains("--gpu-layers 0") && cpu.contains("--device none") && !cpu.contains("--fit"));
        assert!(cpu.contains("--load-mode dio"));
        let other = ModelConfig { runtime_path: Some("other".into()), ..config.clone() };
        assert!(!arguments(&other, &resources, None, "m.gguf", 1234).join(" ").contains("--load-mode"));
        let fixed = ModelConfig { gpu_layers: Some(12), ..config };
        let fixed = arguments(&fixed, &resources, Some(&device), "m.gguf", 1234).join(" ");
        assert!(fixed.contains("--gpu-layers 12"));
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
