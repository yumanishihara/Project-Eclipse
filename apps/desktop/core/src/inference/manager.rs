//! Owns the AI runtime: when it runs, on which hardware, and who may use it.
//!
//! [`InferenceManager::step`] is called about once a second and is the only place
//! that loads or unloads a model. Requests never wait for loading; they are refused
//! until a model is ready, and the engine uses traditional blocking meanwhile.

use super::resources::{plan, PressureGauge, ResourceMonitor};
use super::{
    parse_output, ClassificationInput, Classifier, ConfigProblem, DeviceReport, InferenceError, ModelInfo,
    RuntimeFactory,
};
use crate::model::{BackendMode, Label, ModelConfig, ResourceConfig};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{watch, Semaphore};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// Requests that may wait for the model, besides the running one.
const MAX_WAITING: usize = 8;
/// Failed requests in a row after which the runtime is restarted.
const MAX_REQUEST_FAILURES: u32 = 3;
/// Failed starts after which only the user can trigger another one.
const MAX_START_FAILURES: u32 = 4;
/// Then only the CPU is used, until the settings change or the user tries again.
const MAX_GPU_FAILURES: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AiPhase {
    /// Switched off in the settings.
    Off,
    NoModel,
    NoRuntime,
    /// Configured, but not needed at the moment.
    Idle,
    Loading,
    Ready,
    /// Paused because memory is needed elsewhere.
    Suspended,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    pub phase: AiPhase,
    pub message: Option<String>,
    pub model: Option<ModelInfo>,
    /// The hardware in use while a model is loaded.
    pub backend: Option<String>,
}

/// What the rest of the application wants. A change interrupts loading.
#[derive(Clone, Debug, PartialEq)]
pub struct Demand {
    pub enabled: bool,
    /// A session needs AI now.
    pub wanted: bool,
    pub model: ModelConfig,
    pub resources: ResourceConfig,
    /// Increased by "Try again" to discard earlier failures.
    pub retry: u32,
}

#[derive(Default)]
struct Lifecycle {
    applied: Option<Demand>,
    gauge: PressureGauge,
    failures: u32,
    /// How often the model stopped working while it used the GPU.
    gpu_failures: u32,
    not_before: Option<Instant>,
    unwanted_since: Option<Instant>,
}

pub struct InferenceManager {
    factory: Arc<dyn RuntimeFactory>,
    monitor: Arc<dyn ResourceMonitor>,
    demand: watch::Sender<Demand>,
    status: watch::Sender<AiStatus>,
    runtime: Mutex<Option<Arc<dyn Classifier>>>,
    lifecycle: tokio::sync::Mutex<Lifecycle>,
    slot: Semaphore,
    waiting: AtomicUsize,
    request_failures: AtomicU32,
    ticket: AtomicU64,
    contexts: Mutex<HashMap<String, (u64, CancellationToken)>>,
}

impl InferenceManager {
    pub fn new(factory: Arc<dyn RuntimeFactory>, monitor: Arc<dyn ResourceMonitor>) -> Self {
        let demand = Demand {
            enabled: false,
            wanted: false,
            model: ModelConfig::default(),
            resources: ResourceConfig::default(),
            retry: 0,
        };
        let status = AiStatus { phase: AiPhase::Off, message: None, model: None, backend: None };
        Self {
            factory,
            monitor,
            demand: watch::Sender::new(demand),
            status: watch::Sender::new(status),
            runtime: Mutex::new(None),
            lifecycle: Default::default(),
            slot: Semaphore::new(1),
            waiting: AtomicUsize::new(0),
            request_failures: AtomicU32::new(0),
            ticket: AtomicU64::new(0),
            contexts: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_demand(&self, change: impl FnOnce(&mut Demand)) {
        self.demand.send_if_modified(|demand| {
            let before = demand.clone();
            change(demand);
            *demand != before
        });
    }

    pub fn status(&self) -> AiStatus {
        self.status.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<AiStatus> {
        self.status.subscribe()
    }

    pub fn memory(&self) -> super::resources::MemorySample {
        self.monitor.sample()
    }

    pub fn is_ready(&self) -> bool {
        self.status.borrow().phase == AiPhase::Ready
    }

    /// Classifies one page. `context` identifies the browser tab: a newer request
    /// from the same tab cancels this one.
    pub async fn classify(
        &self,
        context: &str,
        input: &ClassificationInput,
        timeout: Duration,
    ) -> Result<Label, InferenceError> {
        if !self.is_ready() {
            return Err(InferenceError::Unavailable);
        }
        let ticket = self.ticket.fetch_add(1, Ordering::Relaxed);
        let token = CancellationToken::new();
        if let Some((_, older)) = self.contexts.lock().unwrap().insert(context.to_string(), (ticket, token.clone())) {
            older.cancel();
        }
        let result = tokio::select! {
            biased;
            _ = token.cancelled() => Err(InferenceError::Cancelled),
            result = tokio::time::timeout(timeout, self.run(input)) =>
                result.unwrap_or(Err(InferenceError::Timeout)),
        };
        {
            let mut contexts = self.contexts.lock().unwrap();
            if contexts.get(context).is_some_and(|(current, _)| *current == ticket) {
                contexts.remove(context);
            }
        }
        match &result {
            Ok(_) => self.request_failures.store(0, Ordering::Relaxed),
            Err(InferenceError::Runtime(_) | InferenceError::Timeout | InferenceError::InvalidOutput) => {
                self.request_failures.fetch_add(1, Ordering::Relaxed);
            }
            Err(_) => {}
        }
        result
    }

    async fn run(&self, input: &ClassificationInput) -> Result<Label, InferenceError> {
        if self.waiting.fetch_add(1, Ordering::SeqCst) > MAX_WAITING {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
            return Err(InferenceError::Busy);
        }
        // Also runs when this future is dropped by a timeout or a cancellation.
        let _waiting = Defer(|| {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
        });
        // One request at a time: a second one would slow both down and need more memory.
        let _permit = self.slot.acquire().await.map_err(|_| InferenceError::Unavailable)?;
        let runtime = self.runtime.lock().unwrap().clone().ok_or(InferenceError::Unavailable)?;
        parse_output(&runtime.classify(input).await?)
    }

    pub fn cancel(&self, context: &str) {
        if let Some((_, token)) = self.contexts.lock().unwrap().remove(context) {
            token.cancel();
        }
    }

    /// Cancels everything a closed browser connection was waiting for.
    pub fn cancel_prefix(&self, prefix: &str) {
        self.contexts.lock().unwrap().retain(|context, (_, token)| {
            let matches = context.starts_with(prefix);
            if matches {
                token.cancel();
            }
            !matches
        });
    }

    fn cancel_all(&self) {
        self.cancel_prefix("");
    }

    fn report(&self, phase: AiPhase, message: Option<String>) {
        self.status.send_if_modified(|status| {
            let backend = if phase == AiPhase::Ready { status.backend.clone() } else { None };
            let changed = status.phase != phase || status.message != message || status.backend != backend;
            status.phase = phase;
            status.message = message;
            status.backend = backend;
            changed
        });
    }

    async fn unload(&self) {
        self.cancel_all();
        let runtime = self.runtime.lock().unwrap().take();
        if let Some(runtime) = runtime {
            runtime.shutdown().await;
        }
    }

    /// Stops the runtime for good, for example when Eclipse exits.
    pub async fn shutdown(&self) {
        self.set_demand(|demand| {
            demand.enabled = false;
            demand.wanted = false;
        });
        let _lifecycle = self.lifecycle.lock().await;
        self.unload().await;
        self.report(AiPhase::Off, None);
    }

    /// Runs [`step`](Self::step) until the application ends.
    pub async fn supervise(self: Arc<Self>) {
        let mut demand = self.demand.subscribe();
        loop {
            self.step().await;
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                _ = demand.changed() => {}
            }
        }
    }

    /// Compares the demand with the current state and performs at most one transition.
    pub async fn step(&self) {
        let mut life = self.lifecycle.lock().await;
        let demand = self.demand.borrow().clone();
        let config_changed = life.applied.as_ref().is_none_or(|applied| {
            applied.model != demand.model || applied.retry != demand.retry || applied.enabled != demand.enabled
        });
        life.applied = Some(demand.clone());
        if config_changed {
            self.unload().await;
            life.failures = 0;
            life.gpu_failures = 0;
            life.not_before = None;
            life.gauge.reset();
        }
        if !demand.enabled {
            return self.report(AiPhase::Off, None);
        }
        let loaded = self.runtime.lock().unwrap().clone();
        if let Some(runtime) = loaded {
            return self.supervise_loaded(&mut life, &demand, runtime).await;
        }

        match self.factory.check(&demand.model) {
            Ok(info) => self.status.send_if_modified(|status| {
                let changed = status.model.as_ref() != Some(&info);
                status.model = Some(info);
                changed
            }),
            Err(problem) => {
                self.status.send_if_modified(|status| status.model.take().is_some());
                return match problem {
                    ConfigProblem::NoModel => self.report(AiPhase::NoModel, None),
                    ConfigProblem::BadModel(message) => self.report(AiPhase::NoModel, Some(message)),
                    ConfigProblem::NoRuntime(message) => self.report(AiPhase::NoRuntime, Some(message)),
                };
            }
        };
        if !demand.wanted {
            // A failure stays visible until a session needs AI again.
            if self.status.borrow().phase != AiPhase::Failed {
                self.report(AiPhase::Idle, None);
            }
            return;
        }
        if life.failures >= MAX_START_FAILURES || life.not_before.is_some_and(|time| Instant::now() < time) {
            return;
        }
        self.load(&mut life, &demand).await;
    }

    async fn supervise_loaded(&self, life: &mut Lifecycle, demand: &Demand, runtime: Arc<dyn Classifier>) {
        if !demand.wanted {
            let since = *life.unwanted_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_secs(demand.resources.idle_unload_seconds.into()) {
                self.unload().await;
                self.report(AiPhase::Idle, None);
                return;
            }
        } else {
            life.unwanted_since = None;
        }
        let uses_gpu = runtime.backend().contains("GPU");
        let failed = !runtime.is_alive().await || self.request_failures.load(Ordering::Relaxed) >= MAX_REQUEST_FAILURES;
        if failed && uses_gpu {
            life.gpu_failures += 1;
        }
        if !runtime.is_alive().await {
            return self.fail(life, "llama.cpp stopped unexpectedly.".into()).await;
        }
        if self.request_failures.load(Ordering::Relaxed) >= MAX_REQUEST_FAILURES {
            return self.fail(life, "The model stopped giving valid answers.".into()).await;
        }
        let memory = self.monitor.sample();
        if let Some(reason) = life.gauge.update(&demand.resources, &memory, uses_gpu, Instant::now()) {
            self.unload().await;
            self.suspend(life, demand, reason);
        }
    }

    fn suspend(&self, life: &mut Lifecycle, demand: &Demand, reason: String) {
        life.gauge.reset();
        life.not_before = Some(Instant::now() + Duration::from_secs(demand.resources.cooldown_seconds.into()));
        self.report(AiPhase::Suspended, Some(reason));
    }

    async fn fail(&self, life: &mut Lifecycle, reason: String) {
        self.unload().await;
        self.request_failures.store(0, Ordering::Relaxed);
        life.failures += 1;
        // 15 s, 30 s, 60 s: a crashing runtime must not keep the computer busy.
        life.not_before = Some(Instant::now() + Duration::from_secs(15 << (life.failures - 1).min(4)));
        self.report(AiPhase::Failed, Some(reason));
    }

    async fn load(&self, life: &mut Lifecycle, demand: &Demand) {
        let model_mib = self.status.borrow().model.as_ref().map_or(0, |model| model.size_mib);
        let mut changes = self.demand.subscribe();
        // Leaving "Suspended" only for a real attempt avoids a flickering status.
        let gpu_is_unstable = life.gpu_failures >= MAX_GPU_FAILURES;
        let mode = match demand.model.backend {
            _ if gpu_is_unstable || demand.model.gpu_layers == Some(0) => BackendMode::Cpu,
            mode => mode,
        };
        let devices = match mode {
            BackendMode::Cpu => DeviceReport::default(),
            _ => self.factory.devices(&demand.model).await,
        };
        let plan = match plan(mode, &demand.resources, model_mib, &self.monitor.sample(), &devices) {
            Ok(plan) => plan,
            Err(reason) => return self.suspend(life, demand, reason),
        };
        let mut note = plan.note;
        if gpu_is_unstable {
            note = Some("The model stopped working on the GPU several times.".into());
        }
        self.report(AiPhase::Loading, None);
        let mut problem = String::new();
        for device in plan.attempts {
            let start = self.factory.start(&demand.model, &demand.resources, device.as_ref());
            let obsolete = async {
                let same =
                    |now: &Demand| now.enabled && now.wanted && now.model == demand.model && now.retry == demand.retry;
                if changes.wait_for(|now| !same(now)).await.is_err() {
                    std::future::pending::<()>().await;
                }
            };
            let result = tokio::select! {
                result = start => result,
                // Dropping the future ends the child process. The next step starts over.
                _ = obsolete => return self.report(AiPhase::Idle, None),
            };
            match result {
                Ok(runtime) => {
                    let description = runtime.backend();
                    *self.runtime.lock().unwrap() = Some(runtime);
                    life.unwanted_since = None;
                    life.gauge.reset();
                    self.request_failures.store(0, Ordering::Relaxed);
                    self.status.send_modify(|status| {
                        status.phase = AiPhase::Ready;
                        status.message = note;
                        status.backend = Some(description);
                    });
                    return;
                }
                Err(message) => {
                    if let Some(device) = &device {
                        // The first problem concerns the preferred device.
                        note.get_or_insert_with(|| format!("{} could not be used: {message}", device.label()));
                    }
                    problem = message;
                }
            }
        }
        self.fail(life, problem).await;
    }
}

struct Defer<F: FnMut()>(F);

impl<F: FnMut()> Drop for Defer<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

#[cfg(test)]
mod tests {
    use super::super::mock::{input, MockFactory, MockMonitor, Script};
    use super::*;

    fn manager(factory: &Arc<MockFactory>, monitor: &Arc<MockMonitor>) -> Arc<InferenceManager> {
        let manager = Arc::new(InferenceManager::new(factory.clone(), monitor.clone()));
        manager.set_demand(|demand| {
            demand.enabled = true;
            demand.wanted = true;
            demand.model.model_path = Some("mock.gguf".into());
        });
        manager
    }

    async fn ready() -> (Arc<MockFactory>, Arc<MockMonitor>, Arc<InferenceManager>) {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        let manager = manager(&factory, &monitor);
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
        (factory, monitor, manager)
    }

    const LIMIT: Duration = Duration::from_secs(5);

    #[tokio::test(start_paused = true)]
    async fn missing_model_or_runtime_is_reported() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        let manager = manager(&factory, &monitor);
        manager.set_demand(|demand| demand.model.model_path = None);
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::NoModel);
        assert_eq!(manager.classify("t", &input("a"), LIMIT).await, Err(InferenceError::Unavailable));
        factory.set_problem(Some(ConfigProblem::NoRuntime("missing".into())));
        manager.set_demand(|demand| demand.model.model_path = Some("mock.gguf".into()));
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::NoRuntime);
        assert_eq!(factory.starts(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn valid_and_invalid_outputs() {
        let (factory, _, manager) = ready().await;
        assert_eq!(manager.classify("t", &input("good page"), LIMIT).await, Ok(Label::Productive));
        factory.script(Script::Raw("BLOCK EVERYTHING".into()));
        assert_eq!(manager.classify("t", &input("a"), LIMIT).await, Err(InferenceError::InvalidOutput));
        assert_eq!(manager.classify("t", &input("a"), LIMIT).await, Ok(Label::Neutral));
    }

    #[tokio::test(start_paused = true)]
    async fn requests_time_out_and_release_the_model() {
        let (factory, _, manager) = ready().await;
        factory.script(Script::Hang);
        assert_eq!(manager.classify("t", &input("a"), LIMIT).await, Err(InferenceError::Timeout));
        assert!(manager.classify("t", &input("a"), LIMIT).await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_newer_request_from_the_same_tab_cancels_the_older_one() {
        let (factory, _, manager) = ready().await;
        factory.script(Script::Hang);
        let older = tokio::spawn({
            let manager = manager.clone();
            async move { manager.classify("tab", &input("old"), LIMIT).await }
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(manager.classify("tab", &input("new"), LIMIT).await.is_ok());
        assert_eq!(older.await.unwrap(), Err(InferenceError::Cancelled));
    }

    #[tokio::test(start_paused = true)]
    async fn requests_run_one_at_a_time_and_the_queue_is_bounded() {
        let (factory, _, manager) = ready().await;
        factory.set_delay(Duration::from_millis(100));
        let requests: Vec<_> = (0..12)
            .map(|index| {
                let manager = manager.clone();
                tokio::spawn(async move { manager.classify(&format!("t{index}"), &input("a"), LIMIT).await })
            })
            .collect();
        let mut results = Vec::new();
        for request in requests {
            results.push(request.await.unwrap());
        }
        assert_eq!(factory.max_parallel(), 1);
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), MAX_WAITING + 1);
        assert_eq!(results.iter().filter(|result| **result == Err(InferenceError::Busy)).count(), 3);
        assert!(manager.classify("later", &input("a"), LIMIT).await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn closed_connections_cancel_their_requests() {
        let (factory, _, manager) = ready().await;
        factory.script(Script::Hang);
        let request = tokio::spawn({
            let manager = manager.clone();
            async move { manager.classify("c1:tab", &input("a"), LIMIT).await }
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        manager.cancel_prefix("c2:");
        manager.cancel_prefix("c1:");
        assert_eq!(request.await.unwrap(), Err(InferenceError::Cancelled));
    }

    #[tokio::test(start_paused = true)]
    async fn failed_gpu_start_falls_back_to_cpu() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.add_gpu();
        factory.fail_backend(BackendMode::Gpu);
        let manager = manager(&factory, &monitor);
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
        assert_eq!(manager.status().backend.as_deref(), Some("CPU"));
        assert!(manager.status().message.unwrap().contains("Mock GPU (Mock) could not be used"));
        assert_eq!(factory.starts(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn choosing_the_gpu_still_falls_back_to_the_cpu() {
        for gpu_exists in [false, true] {
            let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
            if gpu_exists {
                factory.add_gpu();
            }
            let manager = manager(&factory, &monitor);
            manager.set_demand(|demand| demand.model.backend = BackendMode::Gpu);
            manager.step().await;
            let status = manager.status();
            assert_eq!(status.phase, AiPhase::Ready);
            assert_eq!(status.backend.as_deref(), Some(if gpu_exists { "GPU" } else { "CPU" }));
            assert_eq!(status.message.is_some(), !gpu_exists, "{:?}", status.message);
            assert_eq!(manager.classify("t", &input("good page"), LIMIT).await, Ok(Label::Productive));
            // The explanation stays while the model runs.
            manager.step().await;
            assert_eq!(manager.status(), status);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unstable_gpu_is_no_longer_used() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.add_gpu();
        let manager = manager(&factory, &monitor);
        for expected in ["GPU", "GPU", "CPU"] {
            manager.step().await;
            assert_eq!(manager.status().backend.as_deref(), Some(expected));
            if expected == "GPU" {
                factory.crash();
                manager.step().await;
                assert_eq!(manager.status().phase, AiPhase::Failed);
                tokio::time::advance(Duration::from_secs(61)).await;
            }
        }
        assert!(manager.status().message.is_some());
        manager.set_demand(|demand| demand.retry += 1);
        manager.step().await;
        assert_eq!(manager.status().backend.as_deref(), Some("GPU"));
    }

    #[tokio::test(start_paused = true)]
    async fn failed_starts_back_off_and_stop_until_the_user_retries() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.fail_backend(BackendMode::Cpu);
        let manager = manager(&factory, &monitor);
        for _ in 0..1000 {
            manager.step().await;
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        assert_eq!(factory.starts(), MAX_START_FAILURES as usize);
        assert_eq!(manager.status().phase, AiPhase::Failed);
        assert!(manager.status().message.is_some());
        factory.clear_failures();
        manager.set_demand(|demand| demand.retry += 1);
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
    }

    #[tokio::test(start_paused = true)]
    async fn a_crashed_runtime_is_restarted() {
        let (factory, _, manager) = ready().await;
        factory.crash();
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Failed);
        assert_eq!(manager.classify("t", &input("a"), LIMIT).await, Err(InferenceError::Unavailable));
        tokio::time::advance(Duration::from_secs(16)).await;
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
        assert!(manager.classify("t", &input("a"), LIMIT).await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_bad_answers_restart_the_runtime() {
        let (factory, _, manager) = ready().await;
        for _ in 0..MAX_REQUEST_FAILURES {
            factory.script(Script::Raw(String::new()));
            let _ = manager.classify("t", &input("a"), LIMIT).await;
        }
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Failed);
    }

    #[tokio::test(start_paused = true)]
    async fn memory_pressure_suspends_and_resumes_after_the_cooldown() {
        let (factory, monitor, manager) = ready().await;
        monitor.set_available(200);
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready, "short peaks are ignored");
        tokio::time::advance(Duration::from_secs(7)).await;
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Suspended);
        assert_eq!(manager.classify("t", &input("a"), LIMIT).await, Err(InferenceError::Unavailable));
        // Memory is free again, but switching back immediately would cause thrashing.
        monitor.set_available(12000);
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Suspended);
        tokio::time::advance(Duration::from_secs(121)).await;
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
        assert_eq!(factory.starts(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_that_does_not_fit_is_not_loaded() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        monitor.set_available(900);
        let manager = manager(&factory, &monitor);
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Suspended);
        assert_eq!(factory.starts(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn the_model_is_unloaded_after_the_session() {
        let (_, _, manager) = ready().await;
        manager.set_demand(|demand| demand.wanted = false);
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
        tokio::time::advance(Duration::from_secs(61)).await;
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Idle);
        manager.shutdown().await;
        assert_eq!(manager.status().phase, AiPhase::Off);
    }

    #[tokio::test(start_paused = true)]
    async fn ending_the_session_interrupts_loading() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.set_load_time(Duration::from_secs(100));
        let manager = manager(&factory, &monitor);
        let loading = tokio::spawn({
            let manager = manager.clone();
            async move { manager.step().await }
        });
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(manager.status().phase, AiPhase::Loading);
        manager.set_demand(|demand| demand.wanted = false);
        tokio::time::timeout(Duration::from_secs(1), loading).await.unwrap().unwrap();
        assert_eq!(manager.status().phase, AiPhase::Idle);
    }

    #[tokio::test(start_paused = true)]
    async fn changing_the_model_replaces_the_runtime() {
        let (factory, _, manager) = ready().await;
        manager.set_demand(|demand| demand.model.model_path = Some("other.gguf".into()));
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
        assert_eq!(factory.starts(), 2);
        assert_eq!(factory.running(), 1);
    }
}
