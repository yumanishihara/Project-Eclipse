//! A simulated classifier for tests and the `headless` development example.
//!
//! It is compiled only for tests or with the `mock-provider` feature, which the
//! desktop application does not enable.

use super::resources::{MemorySample, Pressure, ResourceMonitor};
use super::{
    Attempt, ClassificationInput, Classifier, ConfigProblem, Device, DeviceReport, InferenceError, ModelInfo,
    PageContent, RuntimeFactory, Subject,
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
    task_checks: AtomicUsize,
    task_delay: Mutex<Duration>,
    parallel: AtomicUsize,
    max_parallel: AtomicUsize,
    running: AtomicUsize,
    last: Mutex<Option<ClassificationInput>>,
    /// What a real runtime would still hold: the title of the last page.
    held: Mutex<Option<String>>,
    held_before: Mutex<Option<String>>,
    /// The runtime runs, but does not answer any more.
    stuck: AtomicBool,
    keeps: AtomicBool,
}

pub struct MockFactory {
    shared: Arc<Shared>,
    problem: Mutex<Option<ConfigProblem>>,
    failing: Mutex<Vec<BackendMode>>,
    failure: Mutex<String>,
    gpus: Mutex<Vec<Device>>,
    discovery_time: Mutex<Duration>,
    searches: AtomicUsize,
    checks: AtomicUsize,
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
            failure: Mutex::new("Simulated start failure.".into()),
            gpus: Default::default(),
            discovery_time: Default::default(),
            searches: Default::default(),
            checks: Default::default(),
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
        self.add_device("Mock0", "Mock GPU", 8192);
    }
    pub fn add_device(&self, id: &str, name: &str, free_mib: u64) {
        let device = Device { id: id.into(), name: name.into(), total_mib: 8192, free_mib };
        self.gpus.lock().unwrap().push(device);
    }
    pub fn set_discovery_time(&self, time: Duration) {
        *self.discovery_time.lock().unwrap() = time;
    }
    /// How often GPUs were looked for.
    pub fn searches(&self) -> usize {
        self.searches.load(Ordering::SeqCst)
    }
    /// How often the model file was looked at.
    pub fn checks(&self) -> usize {
        self.checks.load(Ordering::SeqCst)
    }
    pub fn fail_backend(&self, backend: BackendMode) {
        self.failing.lock().unwrap().push(backend);
    }
    /// What a failing start reports.
    pub fn set_failure(&self, message: &str) {
        *self.failure.lock().unwrap() = message.into();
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
    pub fn task_checks(&self) -> usize {
        self.shared.task_checks.load(Ordering::SeqCst)
    }
    pub fn set_task_delay(&self, delay: Duration) {
        *self.shared.task_delay.lock().unwrap() = delay;
    }
    /// Requests that should clear the runtime fail.
    pub fn set_keeps(&self, keeps: bool) {
        self.shared.keeps.store(keeps, Ordering::SeqCst);
    }
    pub fn set_stuck(&self, stuck: bool) {
        self.shared.stuck.store(stuck, Ordering::SeqCst);
    }
    pub fn max_parallel(&self) -> usize {
        self.shared.max_parallel.load(Ordering::SeqCst)
    }
    pub fn running(&self) -> usize {
        self.shared.running.load(Ordering::SeqCst)
    }
    pub fn held(&self) -> Option<String> {
        self.shared.held.lock().unwrap().clone()
    }
    /// What the runtime held when the last request started.
    pub fn held_before(&self) -> Option<String> {
        self.shared.held_before.lock().unwrap().clone()
    }
    pub fn last_input(&self) -> Option<ClassificationInput> {
        self.shared.last.lock().unwrap().clone()
    }
}

#[async_trait]
impl RuntimeFactory for MockFactory {
    fn check(&self, config: &ModelConfig) -> Result<ModelInfo, ConfigProblem> {
        self.checks.fetch_add(1, Ordering::SeqCst);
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
        self.searches.fetch_add(1, Ordering::SeqCst);
        let time = *self.discovery_time.lock().unwrap();
        tokio::time::sleep(time).await;
        let devices = self.gpus.lock().unwrap().clone();
        DeviceReport { devices, problem: self.gpu_problem.lock().unwrap().clone() }
    }

    fn is_pinned(&self, _: &ModelConfig) -> bool {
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
            return Err(self.failure.lock().unwrap().clone());
        }
        let alive = Arc::new(AtomicBool::new(true));
        *self.current.lock().unwrap() = Some(alive.clone());
        self.shared.running.fetch_add(1, Ordering::SeqCst);
        let name = attempt.device.as_ref().map_or("CPU".into(), |device| format!("GPU: {}", device.label()));
        Ok(Arc::new(MockClassifier { shared: self.shared.clone(), alive, ended: AtomicBool::new(false), name }))
    }
}

struct MockClassifier {
    shared: Arc<Shared>,
    alive: Arc<AtomicBool>,
    ended: AtomicBool,
    name: String,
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
        if input.subject == Subject::Task {
            // Keyword rule: "unclear" and "fun" in the task. Counted apart from pages.
            self.shared.task_checks.fetch_add(1, Ordering::SeqCst);
            let delay = *self.shared.task_delay.lock().unwrap();
            tokio::time::sleep(delay).await;
            let has = |word| input.tasks[0].to_lowercase().contains(word);
            let label = if has("unclear") {
                "NEUTRAL"
            } else if has("fun") {
                "UNPRODUCTIVE"
            } else {
                "PRODUCTIVE"
            };
            return Ok(format!(r#"{{"classification":"{label}"}}"#));
        }
        self.shared.requests.fetch_add(1, Ordering::SeqCst);
        let parallel = self.shared.parallel.fetch_add(1, Ordering::SeqCst) + 1;
        let _running = Running(&self.shared.parallel);
        self.shared.max_parallel.fetch_max(parallel, Ordering::SeqCst);
        *self.shared.last.lock().unwrap() = Some(input.clone());
        let before = self.shared.held.lock().unwrap().replace(input.page.title.clone());
        *self.shared.held_before.lock().unwrap() = before;
        if self.shared.stuck.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        let delay = *self.shared.delay.lock().unwrap();
        tokio::time::sleep(delay).await;
        let script = self.shared.script.lock().unwrap().pop_front();
        match script {
            Some(Script::Raw(raw)) => return Ok(raw),
            Some(Script::Hang) => std::future::pending::<()>().await,
            Some(Script::Fail) => return Err(InferenceError::Runtime("Simulated failure.".into())),
            None => {}
        }
        // Keyword rule: "good" and "bad" in the title, or in the name of a private website, and
        // "because" in an explanation.
        let private = input.subject == Subject::PrivateSite;
        let title = if private { &input.url } else { &input.page.title }.to_lowercase();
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

    async fn warm(&self) -> Result<(), InferenceError> {
        if self.shared.stuck.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        Ok(())
    }

    async fn clear(&self) -> bool {
        if self.shared.keeps.load(Ordering::SeqCst) {
            return false;
        }
        *self.shared.held.lock().unwrap() = None;
        true
    }

    async fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn backend(&self) -> String {
        self.name.clone()
    }

    async fn shutdown(&self) {
        self.alive.store(false, Ordering::SeqCst);
        if !self.ended.swap(true, Ordering::SeqCst) {
            self.shared.running.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

pub struct MockMonitor {
    available: AtomicU64,
    /// Free memory for each GPU, by its identifier.
    gpus: Mutex<Vec<(String, u64)>>,
    pressure: Mutex<Option<Pressure>>,
}

impl Default for MockMonitor {
    fn default() -> Self {
        Self { available: AtomicU64::new(12000), gpus: Default::default(), pressure: Default::default() }
    }
}

impl MockMonitor {
    pub fn set_gpu(&self, id: &str, free_mib: u64) {
        let mut gpus = self.gpus.lock().unwrap();
        gpus.retain(|(known, _)| known != id);
        gpus.push((id.into(), free_mib));
    }
    pub fn set_available(&self, mib: u64) {
        self.available.store(mib, Ordering::SeqCst);
    }
    /// What macOS would report.
    pub fn set_pressure(&self, pressure: Pressure) {
        *self.pressure.lock().unwrap() = Some(pressure);
    }
}

impl ResourceMonitor for MockMonitor {
    fn sample(&self, gpu: Option<&Device>) -> MemorySample {
        let gpus = self.gpus.lock().unwrap();
        let free = gpu.and_then(|gpu| gpus.iter().find(|(id, _)| *id == gpu.id)).map(|(_, free)| *free);
        MemorySample {
            ram_total_mib: 16000,
            pressure: *self.pressure.lock().unwrap(),
            ram_available_mib: self.available.load(Ordering::SeqCst),
            vram_free_mib: free,
            ..Default::default()
        }
    }
}

pub fn input(title: &str) -> ClassificationInput {
    ClassificationInput {
        subject: Subject::Page,
        tasks: vec!["Task".into()],
        url: "https://example.com/".into(),
        host: "example.com".into(),
        program: String::new(),
        page: PageContent { title: title.into(), ..Default::default() },
        explanation: None,
        incognito: false,
    }
}
