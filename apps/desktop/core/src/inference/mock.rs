//! A simulated classifier for tests and the `headless` development example.
//!
//! It is compiled only for tests or with the `mock-provider` feature, which the
//! desktop application does not enable.

use super::resources::{MemorySample, ResourceMonitor};
use super::{
    Attempt, ClassificationInput, Classifier, ConfigProblem, Device, DeviceReport, InferenceError, ModelInfo,
    PageContent, RuntimeFactory,
};
use crate::model::{BackendMode, ModelConfig, ResourceConfig};
use async_trait::async_trait;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the next request does instead of the keyword rule.
#[derive(Clone, Debug)]
pub enum Script {
    Raw(String),
    Hang,
    Fail,
}

#[derive(Default)]
struct Shared {
    script: Mutex<VecDeque<Script>>,
    delay: Mutex<Duration>,
    requests: AtomicUsize,
    parallel: AtomicUsize,
    max_parallel: AtomicUsize,
    running: AtomicUsize,
    last: Mutex<Option<ClassificationInput>>,
}

pub struct MockFactory {
    shared: Arc<Shared>,
    problem: Mutex<Option<ConfigProblem>>,
    failing: Mutex<Vec<BackendMode>>,
    gpu: AtomicBool,
    gpu_problem: Mutex<Option<String>>,
    model_mib: AtomicU64,
    load_time: Mutex<Duration>,
    starts: AtomicUsize,
    current: Mutex<Option<Arc<AtomicBool>>>,
}

impl Default for MockFactory {
    fn default() -> Self {
        Self {
            shared: Default::default(),
            problem: Default::default(),
            failing: Default::default(),
            gpu: Default::default(),
            gpu_problem: Default::default(),
            model_mib: AtomicU64::new(1000),
            load_time: Default::default(),
            starts: Default::default(),
            current: Default::default(),
        }
    }
}

impl MockFactory {
    pub fn set_model_size(&self, mib: u64) {
        self.model_mib.store(mib, Ordering::SeqCst);
    }
    pub fn set_gpu_problem(&self, problem: &str) {
        *self.gpu_problem.lock().unwrap() = Some(problem.into());
    }
    pub fn script(&self, script: Script) {
        self.shared.script.lock().unwrap().push_back(script);
    }
    pub fn set_delay(&self, delay: Duration) {
        *self.shared.delay.lock().unwrap() = delay;
    }
    pub fn set_load_time(&self, time: Duration) {
        *self.load_time.lock().unwrap() = time;
    }
    pub fn set_problem(&self, problem: Option<ConfigProblem>) {
        *self.problem.lock().unwrap() = problem;
    }
    pub fn add_gpu(&self) {
        self.gpu.store(true, Ordering::SeqCst);
    }
    pub fn fail_backend(&self, backend: BackendMode) {
        self.failing.lock().unwrap().push(backend);
    }
    pub fn clear_failures(&self) {
        self.failing.lock().unwrap().clear();
    }
    pub fn crash(&self) {
        if let Some(alive) = &*self.current.lock().unwrap() {
            alive.store(false, Ordering::SeqCst);
        }
    }
    pub fn starts(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }
    pub fn requests(&self) -> usize {
        self.shared.requests.load(Ordering::SeqCst)
    }
    pub fn max_parallel(&self) -> usize {
        self.shared.max_parallel.load(Ordering::SeqCst)
    }
    pub fn running(&self) -> usize {
        self.shared.running.load(Ordering::SeqCst)
    }
    pub fn last_input(&self) -> Option<ClassificationInput> {
        self.shared.last.lock().unwrap().clone()
    }
}

#[async_trait]
impl RuntimeFactory for MockFactory {
    fn check(&self, config: &ModelConfig) -> Result<ModelInfo, ConfigProblem> {
        if let Some(problem) = self.problem.lock().unwrap().clone() {
            return Err(problem);
        }
        let path = config.model_path.clone().ok_or(ConfigProblem::NoModel)?;
        Ok(ModelInfo {
            name: "Simulated model (testing only)".into(),
            architecture: "mock".into(),
            size_mib: self.model_mib.load(Ordering::SeqCst),
            layout: Default::default(),
            fingerprint: format!("mock:{path}"),
        })
    }

    async fn devices(&self, _: &ModelConfig) -> DeviceReport {
        let device = Device { id: "Mock0".into(), name: "Mock GPU".into(), total_mib: 8192, free_mib: 8192 };
        let devices = if self.gpu.load(Ordering::SeqCst) { vec![device] } else { Vec::new() };
        DeviceReport { devices, problem: self.gpu_problem.lock().unwrap().clone() }
    }

    fn can_place_whole_model(&self, _: &ModelConfig) -> bool {
        true
    }

    async fn start(
        &self,
        _: &ModelConfig,
        _: &ResourceConfig,
        attempt: &Attempt,
    ) -> Result<Arc<dyn Classifier>, String> {
        let backend = if attempt.device.is_some() { BackendMode::Gpu } else { BackendMode::Cpu };
        self.starts.fetch_add(1, Ordering::SeqCst);
        let load_time = *self.load_time.lock().unwrap();
        tokio::time::sleep(load_time).await;
        if self.failing.lock().unwrap().contains(&backend) {
            return Err("Simulated start failure.".into());
        }
        let alive = Arc::new(AtomicBool::new(true));
        *self.current.lock().unwrap() = Some(alive.clone());
        self.shared.running.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(MockClassifier { shared: self.shared.clone(), alive, backend }))
    }
}

struct MockClassifier {
    shared: Arc<Shared>,
    alive: Arc<AtomicBool>,
    backend: BackendMode,
}

struct Running<'a>(&'a AtomicUsize);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl Classifier for MockClassifier {
    async fn classify(&self, input: &ClassificationInput) -> Result<String, InferenceError> {
        self.shared.requests.fetch_add(1, Ordering::SeqCst);
        let parallel = self.shared.parallel.fetch_add(1, Ordering::SeqCst) + 1;
        let _running = Running(&self.shared.parallel);
        self.shared.max_parallel.fetch_max(parallel, Ordering::SeqCst);
        *self.shared.last.lock().unwrap() = Some(input.clone());
        let delay = *self.shared.delay.lock().unwrap();
        tokio::time::sleep(delay).await;
        let script = self.shared.script.lock().unwrap().pop_front();
        match script {
            Some(Script::Raw(raw)) => return Ok(raw),
            Some(Script::Hang) => std::future::pending::<()>().await,
            Some(Script::Fail) => return Err(InferenceError::Runtime("Simulated failure.".into())),
            None => {}
        }
        // Keyword rule: "good" and "bad" in the title, "because" in an explanation.
        let title = input.page.title.to_lowercase();
        let accepted = input.explanation.as_ref().is_some_and(|text| text.contains("because"));
        let label = if title.contains("good") || accepted {
            "PRODUCTIVE"
        } else if title.contains("bad") {
            "UNPRODUCTIVE"
        } else {
            "NEUTRAL"
        };
        Ok(format!(r#"{{"classification":"{label}"}}"#))
    }

    async fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn backend(&self) -> String {
        if self.backend == BackendMode::Cpu { "CPU" } else { "GPU: Mock GPU (Mock)" }.into()
    }

    async fn shutdown(&self) {
        self.shared.running.fetch_sub(1, Ordering::SeqCst);
    }
}

pub struct MockMonitor {
    available: AtomicU64,
}

impl Default for MockMonitor {
    fn default() -> Self {
        Self { available: AtomicU64::new(12000) }
    }
}

impl MockMonitor {
    pub fn set_available(&self, mib: u64) {
        self.available.store(mib, Ordering::SeqCst);
    }
}

impl ResourceMonitor for MockMonitor {
    fn sample(&self) -> MemorySample {
        MemorySample {
            ram_total_mib: 16000,
            ram_available_mib: self.available.load(Ordering::SeqCst),
            ..Default::default()
        }
    }
}

pub fn input(title: &str) -> ClassificationInput {
    ClassificationInput {
        tasks: vec!["Task".into()],
        url: "https://example.com/".into(),
        host: "example.com".into(),
        page: PageContent { title: title.into(), ..Default::default() },
        explanation: None,
    }
}
