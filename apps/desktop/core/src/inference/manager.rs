//! Owns the AI runtime: when it runs, on which hardware, and who may use it.
//!
//! [`InferenceManager::step`] is called about once a second and is the only place
//! that loads or unloads a model. Requests never wait for loading; they are refused
//! until a model is ready, and the engine uses traditional blocking meanwhile.

use super::diagnostics::Diagnostics;
use super::resources::{
    describe_launch, plan, ram_floor, required_ram, starves, MemorySample, Pressure, PressureGauge, ProcessMemory,
    Refusal, Request, ResourceMonitor, Usage,
};
use super::{
    parse_output, Attempt, ClassificationInput, Classifier, ConfigProblem, Device, DeviceReport, InferenceError,
    ModelInfo, RuntimeFactory,
};
use crate::model::{BackendMode, Label, ModelConfig, ResourceConfig};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{watch, Semaphore};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// The driver for the GPU of a Mac is a part of macOS.
const UPDATE_DRIVER: &str = if cfg!(target_os = "macos") { "Update macOS" } else { "Update the GPU driver" };
const CLEAR_TIMEOUT: Duration = Duration::from_secs(20);
/// Requests that may wait for the model, besides the running one.
const MAX_WAITING: usize = 8;
/// Failed requests in a row after which the runtime is restarted. After as many that took too
/// long, it is restarted only if it does not answer at all.
const MAX_REQUEST_FAILURES: u32 = 3;
/// How long a runtime may take to show that it still answers.
const PROBE_LIMIT: Duration = Duration::from_secs(45);
/// Failures after which only the user can trigger another start, by "Try again", a change of the
/// settings or a new session.
const MAX_START_FAILURES: u32 = 4;
/// A model that worked for this long has left its earlier failures behind.
const STABLE: Duration = Duration::from_secs(600);
const SLOW: &str = "The model often needs longer than the time allowed for one check, so some pages stay unchecked. \
                    Allow more time in the settings, use the GPU or choose a smaller model.";
/// Then the GPU is not used any more, until the settings change or the user tries again.
const MAX_GPU_FAILURES: u32 = 2;
/// How often the model file is looked at while no model is loaded, to notice that it was
/// deleted, replaced or is available again.
const RECHECK: Duration = Duration::from_secs(30);
/// A file on a drive that does not answer must not stop the lifecycle.
const CHECK_LIMIT: Duration = Duration::from_secs(30);
/// How long RAM may be nearly used up before loading is stopped.
const MAX_STARVATION: Duration = Duration::from_secs(3);
/// Added when llama.cpp could not get memory while loading. Only a few attempts follow then.
const ALLOCATION_FAILED: &str = "Close programs you do not need, then choose Try again.";
/// Added when too little memory is free. The next attempt follows without the user.
const FREE_MEMORY: &str = "Closing programs or browser tabs you do not need helps. Eclipse tries again on its own.";
/// The same where the system reports its memory pressure, so Eclipse notices when memory recovers.
const RESUMES: &str = "Blocklists and daily limits still work. AI resumes when memory recovers. Closing programs or \
                       browser tabs you do not need helps.";
const LOW_MEMORY: &str = "Your computer is low on system RAM.";
/// Only a hint. Eclipse never changes the model by itself.
const SMALLER_MODEL: &str = "You can also choose a smaller model, which makes more mistakes.";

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
    pub runtime: Option<RuntimeDetails>,
}

/// Facts about the loaded model, for the settings. Nothing about pages or tasks.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeDetails {
    /// What Eclipse expected before the start, for example "about 3843 MB of RAM".
    pub estimate: String,
    /// What llama.cpp reported: layers, buffers and context window.
    pub reported: String,
}

/// What the rest of the application wants. A change interrupts loading.
#[derive(Clone, Debug, PartialEq)]
pub struct Demand {
    pub enabled: bool,
    /// A session needs AI now. Nothing is classified without this.
    pub wanted: bool,
    /// The model stays loaded even if nothing needs it.
    pub resident: bool,
    pub model: ModelConfig,
    pub resources: ResourceConfig,
    /// Increased by "Try again" to discard earlier failures.
    pub retry: u32,
}

impl Demand {
    fn needed(&self) -> bool {
        self.wanted || self.resident
    }
}

#[derive(Default)]
struct Lifecycle {
    applied: Option<Demand>,
    gauge: PressureGauge,
    failures: u32,
    /// How often the model stopped working while it used the GPU.
    gpu_failures: u32,
    /// Where the loaded model is.
    usage: Usage,
    loaded: Option<Instant>,
    /// What the user should know about the loaded model.
    note: Option<String>,
    /// When the model file was checked, and whether it can be used.
    checked: Option<(Instant, bool)>,
    not_before: Option<Instant>,
    /// Since when the pressure is not critical any more, while a model waits for that.
    calm_since: Option<Instant>,
    /// How often critical pressure ended the model or a start in this session.
    critical: u32,
    /// The GPUs that were found, while the model waits for memory. Only GPUs without memory of their
    /// own, whose limit does not depend on other programs.
    devices: Option<DeviceReport>,
    unwanted_since: Option<Instant>,
}

pub struct InferenceManager {
    factory: Arc<dyn RuntimeFactory>,
    monitor: Arc<dyn ResourceMonitor>,
    log: Diagnostics,
    demand: watch::Sender<Demand>,
    status: watch::Sender<AiStatus>,
    runtime: Mutex<Option<Arc<dyn Classifier>>>,
    /// The GPU that holds the loaded model.
    gpu: Mutex<Option<Device>>,
    lifecycle: tokio::sync::Mutex<Lifecycle>,
    slot: Arc<Semaphore>,
    waiting: AtomicUsize,
    request_failures: AtomicU32,
    /// Requests in a row that took too long, not counting the time they waited for others.
    timeouts: AtomicU32,
    /// The runtime works, but it is too slow for the time limit.
    slow: AtomicBool,
    /// The loaded model has answered.
    worked: AtomicBool,
    ticket: AtomicU64,
    contexts: Mutex<HashMap<String, (u64, CancellationToken)>>,
}

impl Lifecycle {
    /// A new session, another model or "Try again". After critical pressure, the usual wait remains.
    fn forget_memory(&mut self) {
        self.not_before = None;
        self.critical = 0;
        self.devices = None;
    }

    /// Whether critical pressure is over for long enough. Each time it came back because of the
    /// model, that takes twice as long.
    fn has_recovered(&self, resources: &ResourceConfig) -> bool {
        let factor = 1u64.checked_shl(self.critical.saturating_sub(1)).unwrap_or(u64::MAX);
        let wait = Duration::from_secs(u64::from(resources.cooldown_seconds).saturating_mul(factor));
        self.calm_since.is_none_or(|since| since.elapsed() >= wait)
    }

    fn mode(&self, demand: &Demand) -> BackendMode {
        match demand.model.backend {
            _ if self.gpu_failures >= MAX_GPU_FAILURES || demand.model.gpu_layers == Some(0) => BackendMode::Cpu,
            mode => mode,
        }
    }
}

impl InferenceManager {
    pub fn new(factory: Arc<dyn RuntimeFactory>, monitor: Arc<dyn ResourceMonitor>) -> Self {
        let demand = Demand {
            enabled: false,
            wanted: false,
            resident: false,
            model: ModelConfig::default(),
            resources: ResourceConfig::default(),
            retry: 0,
        };
        let status = AiStatus { phase: AiPhase::Off, message: None, model: None, backend: None, runtime: None };
        Self {
            factory,
            monitor,
            log: Diagnostics::default(),
            demand: watch::Sender::new(demand),
            status: watch::Sender::new(status),
            runtime: Mutex::new(None),
            gpu: Mutex::new(None),
            lifecycle: Default::default(),
            slot: Arc::new(Semaphore::new(1)),
            waiting: AtomicUsize::new(0),
            request_failures: AtomicU32::new(0),
            timeouts: AtomicU32::new(0),
            slow: AtomicBool::new(false),
            worked: AtomicBool::new(false),
            ticket: AtomicU64::new(0),
            contexts: Mutex::new(HashMap::new()),
        }
    }

    /// Records how the model is started and why it was not. Nothing about pages is recorded.
    pub fn with_log(mut self, path: std::path::PathBuf) -> Self {
        self.log = Diagnostics::new(path);
        self
    }

    pub fn set_demand(&self, change: impl FnOnce(&mut Demand)) {
        self.demand.send_if_modified(|demand| {
            let before = demand.clone();
            change(demand);
            *demand != before
        });
        // Whoever is waiting must not get an answer after the session.
        if !self.is_wanted() {
            self.cancel_all();
        }
    }

    pub fn status(&self) -> AiStatus {
        self.status.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<AiStatus> {
        self.status.subscribe()
    }

    /// Whether AI may be used at all: only for a focus session or its start.
    fn is_wanted(&self) -> bool {
        let demand = self.demand.borrow();
        demand.enabled && demand.wanted
    }

    /// RAM, and the memory of the GPU that is in use.
    pub fn memory(&self) -> MemorySample {
        let gpu = self.gpu.lock().unwrap().clone();
        self.monitor.sample(gpu.as_ref())
    }

    /// The GPUs of this computer. Loads no model.
    pub async fn devices(&self, config: &ModelConfig) -> DeviceReport {
        self.factory.devices(config).await
    }

    /// Records the free RAM before Eclipse and its windows take theirs. Nothing depends on it.
    pub fn log_launch(&self) {
        self.log.write(&describe_launch(self.monitor.sample(None).ram_available_mib));
    }

    /// Measured memory of the runtime, if one is loaded.
    pub fn runtime_memory(&self) -> Option<ProcessMemory> {
        self.runtime.lock().unwrap().clone()?.memory()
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
        if !self.is_ready() || !self.is_wanted() {
            return Err(InferenceError::Unavailable);
        }
        let ticket = self.ticket.fetch_add(1, Ordering::Relaxed);
        let token = CancellationToken::new();
        if let Some((_, older)) = self.contexts.lock().unwrap().insert(context.to_string(), (ticket, token.clone())) {
            older.cancel();
        }
        let started = AtomicBool::new(false);
        let result = tokio::select! {
            biased;
            _ = token.cancelled() => Err(InferenceError::Cancelled),
            // The demand can change between the check above and the registration.
            _ = async {}, if !self.is_wanted() => Err(InferenceError::Unavailable),
            // Waiting for other requests says nothing about the runtime.
            result = tokio::time::timeout(timeout, self.run(input, &started)) => result.unwrap_or_else(|_| {
                Err(if started.load(Ordering::Relaxed) { InferenceError::Timeout } else { InferenceError::Busy })
            }),
        };
        {
            let mut contexts = self.contexts.lock().unwrap();
            if contexts.get(context).is_some_and(|(current, _)| *current == ticket) {
                contexts.remove(context);
            }
        }
        match &result {
            Ok(_) => {
                self.request_failures.store(0, Ordering::Relaxed);
                self.timeouts.store(0, Ordering::Relaxed);
                self.slow.store(false, Ordering::Relaxed);
                self.worked.store(true, Ordering::Relaxed);
            }
            Err(InferenceError::Runtime(_) | InferenceError::InvalidOutput) => {
                self.request_failures.fetch_add(1, Ordering::Relaxed);
            }
            Err(InferenceError::Timeout) => {
                self.timeouts.fetch_add(1, Ordering::Relaxed);
            }
            Err(_) => {}
        }
        result
    }

    async fn run(&self, input: &ClassificationInput, started: &AtomicBool) -> Result<Label, InferenceError> {
        if self.waiting.fetch_add(1, Ordering::SeqCst) > MAX_WAITING {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
            return Err(InferenceError::Busy);
        }
        // Also runs when this future is dropped by a timeout or a cancellation.
        let _waiting = Defer(|| {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
        });
        // One request at a time: a second one would slow both down and need more memory.
        let permit = self.slot.clone().acquire_owned().await.map_err(|_| InferenceError::Unavailable)?;
        let runtime = self.runtime.lock().unwrap().clone().ok_or(InferenceError::Unavailable)?;
        // After an Incognito page, however its request ends, the next request has to wait until
        // the runtime holds nothing of it.
        let mut permit = Some(permit);
        let _clear = Defer(|| {
            if let (true, Some(permit)) = (input.incognito, permit.take()) {
                let runtime = runtime.clone();
                tokio::spawn(async move {
                    // If it may still hold something, it ends. The next check starts another one.
                    if !tokio::time::timeout(CLEAR_TIMEOUT, runtime.clear()).await.unwrap_or(false) {
                        runtime.shutdown().await;
                    }
                    drop(permit);
                });
            }
        });
        started.store(true, Ordering::Relaxed);
        parse_output(&runtime.classify(input).await?)
    }

    /// See [`Classifier::reused_tokens`].
    pub fn reused_tokens(&self) -> Option<u64> {
        self.runtime.lock().unwrap().as_ref()?.reused_tokens()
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
            let runtime = if phase == AiPhase::Ready { status.runtime.clone() } else { None };
            let changed = status.phase != phase || status.message != message || status.backend != backend;
            status.runtime = runtime;
            status.phase = phase;
            status.message = message;
            status.backend = backend;
            changed
        });
    }

    async fn unload(&self) {
        self.cancel_all();
        let runtime = self.runtime.lock().unwrap().take();
        let gpu = self.gpu.lock().unwrap().take();
        if let Some(runtime) = runtime {
            let used = runtime.memory();
            let before = self.monitor.sample(gpu.as_ref());
            runtime.shutdown().await;
            let after = self.monitor.sample(gpu.as_ref());
            if let Some(memory) = used {
                self.log.write(&format!(
                    "Measured RAM of llama.cpp: {} MB at the end, {} MB at most.",
                    memory.current_mib, memory.peak_mib
                ));
            }
            self.log.write(&format!("Unloaded. {}", difference(&before, &after)));
        }
    }

    /// Ends when a transition to `demand` is not needed any more.
    async fn obsolete(&self, demand: &Demand, loading: bool) {
        let same = |now: &Demand| {
            now.enabled && (now.needed() || !loading) && now.model == demand.model && now.retry == demand.retry
        };
        if self.demand.subscribe().wait_for(|now| !same(now)).await.is_err() {
            std::future::pending::<()>().await;
        }
    }

    /// Reads the model file if that is necessary. Returns whether the model can be used.
    async fn check(&self, life: &mut Lifecycle, demand: &Demand, loading: bool) -> bool {
        if let Some((time, usable)) = life.checked {
            // Before loading, the file must still be the same. A problem is not looked at
            // every second.
            if time.elapsed() < RECHECK && !(loading && usable) {
                return usable;
            }
        }
        let (factory, model) = (self.factory.clone(), demand.model.clone());
        let reading = tokio::task::spawn_blocking(move || factory.check(&model));
        let result = tokio::select! {
            result = tokio::time::timeout(CHECK_LIMIT, reading) => match result {
                Ok(Ok(result)) => result,
                _ => Err(ConfigProblem::BadModel("The model file could not be read.".into())),
            },
            _ = self.obsolete(demand, false) => return false,
        };
        life.checked = Some((Instant::now(), result.is_ok()));
        match result {
            Ok(info) => {
                self.status.send_if_modified(|status| {
                    let changed = status.model.as_ref() != Some(&info);
                    status.model = Some(info);
                    changed
                });
                true
            }
            Err(problem) => {
                self.status.send_if_modified(|status| status.model.take().is_some());
                match problem {
                    ConfigProblem::NoModel => self.report(AiPhase::NoModel, None),
                    ConfigProblem::BadModel(message) => self.report(AiPhase::NoModel, Some(message)),
                    ConfigProblem::NoRuntime(message) => self.report(AiPhase::NoRuntime, Some(message)),
                }
                false
            }
        }
    }

    /// Stops the runtime for good, for example when Eclipse exits.
    pub async fn shutdown(&self) {
        self.set_demand(|demand| {
            demand.enabled = false;
            demand.wanted = false;
            demand.resident = false;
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
        let begins = (demand.wanted && life.applied.as_ref().is_some_and(|applied| !applied.wanted))
            || (demand.needed() && life.applied.as_ref().is_some_and(|applied| !applied.needed()));
        life.applied = Some(demand.clone());
        if config_changed {
            self.unload().await;
            life.failures = 0;
            life.gpu_failures = 0;
            life.forget_memory();
            life.checked = None;
            life.gauge.reset();
        }
        if begins {
            // What failed in an earlier session must not leave this one without protection.
            life.failures = 0;
            life.forget_memory();
        }
        if !demand.enabled {
            return self.report(AiPhase::Off, None);
        }
        let loaded = self.runtime.lock().unwrap().clone();
        if let Some(runtime) = loaded {
            return self.supervise_loaded(&mut life, &demand, runtime).await;
        }

        let must_wait =
            life.failures >= MAX_START_FAILURES || life.not_before.is_some_and(|time| Instant::now() < time);
        let memory = self.monitor.sample(None);
        let critical = memory.pressure == Some(Pressure::Critical);
        if critical && life.calm_since.is_some() {
            life.calm_since = Some(Instant::now());
        }
        let memory_is_short = critical || !life.has_recovered(&demand.resources) || !self.fits(&life, &demand, &memory);
        if !self.check(&mut life, &demand, demand.needed() && !must_wait && !memory_is_short).await {
            return;
        }
        if !demand.needed() {
            // A failure stays visible until a session needs AI again.
            if self.status.borrow().phase != AiPhase::Failed {
                self.report(AiPhase::Idle, None);
            }
            return;
        }
        if must_wait {
            return;
        }
        if critical {
            return self.hold(&mut life);
        }
        if memory_is_short {
            return;
        }
        self.load(&mut life, &demand).await;
    }

    async fn supervise_loaded(&self, life: &mut Lifecycle, demand: &Demand, runtime: Arc<dyn Classifier>) {
        if !demand.needed() {
            let since = *life.unwanted_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_secs(demand.resources.release_delay_seconds.into()) {
                self.unload().await;
                self.report(AiPhase::Idle, None);
                return;
            }
        } else {
            life.unwanted_since = None;
        }
        if !runtime.is_alive().await {
            return self.fail_loaded(life, "llama.cpp stopped unexpectedly.").await;
        }
        if self.request_failures.load(Ordering::Relaxed) >= MAX_REQUEST_FAILURES {
            return self.fail_loaded(life, "The model stopped giving valid answers.").await;
        }
        if self.timeouts.load(Ordering::Relaxed) >= MAX_REQUEST_FAILURES {
            // Starting a slow model again would only take more time from it.
            let answers = tokio::select! {
                answers = tokio::time::timeout(PROBE_LIMIT, self.probe(&runtime)) => answers == Ok(true),
                _ = self.obsolete(demand, true) => return,
            };
            if !answers {
                return self.fail_loaded(life, "The model stopped answering.").await;
            }
            self.timeouts.store(0, Ordering::Relaxed);
            if !self.slow.swap(true, Ordering::Relaxed) {
                self.log.write("The model works, but it is slower than the time limit.");
            }
        }
        if self.worked.load(Ordering::Relaxed) && life.loaded.is_some_and(|time| time.elapsed() >= STABLE) {
            life.failures = 0;
            if life.usage != Usage::Cpu {
                life.gpu_failures = 0;
            }
        }
        let note = if self.slow.load(Ordering::Relaxed) { Some(SLOW.into()) } else { life.note.clone() };
        self.report(AiPhase::Ready, note);
        let memory = self.memory();
        if let Some(reason) = life.gauge.update(&demand.resources, &memory, life.usage, Instant::now()) {
            self.unload().await;
            if memory.pressure == Some(Pressure::Critical) {
                self.retreat(life, &reason);
            } else {
                self.suspend(life, demand, reason);
            }
        }
    }

    /// Whether the runtime answers at all. Also makes it read the instructions for pages.
    async fn probe(&self, runtime: &Arc<dyn Classifier>) -> bool {
        let Ok(_permit) = self.slot.acquire().await else { return false };
        runtime.warm().await.is_ok()
    }

    /// The model stopped working after it was loaded.
    async fn fail_loaded(&self, life: &mut Lifecycle, reason: &str) {
        if life.usage != Usage::Cpu {
            life.gpu_failures += 1;
        }
        self.fail(life, reason.into()).await;
    }

    fn suspend(&self, life: &mut Lifecycle, demand: &Demand, reason: String) {
        self.log.write(&format!("Paused: {reason}"));
        life.gauge.reset();
        life.not_before = Some(Instant::now() + Duration::from_secs(demand.resources.cooldown_seconds.into()));
        self.report(AiPhase::Suspended, Some(reason));
    }

    /// Critical pressure ended the model or its start.
    fn retreat(&self, life: &mut Lifecycle, reason: &str) {
        life.critical = life.critical.saturating_add(1);
        life.gauge.reset();
        life.calm_since = Some(Instant::now());
        self.pause(format!("{reason} {RESUMES}"));
    }

    /// Nothing is started while the pressure is critical.
    fn hold(&self, life: &mut Lifecycle) {
        life.calm_since = Some(Instant::now());
        if self.status.borrow().phase != AiPhase::Suspended {
            self.pause(format!("{LOW_MEMORY} {RESUMES}"));
        }
    }

    fn pause(&self, reason: String) {
        self.log.write(&format!("Paused: {reason}"));
        self.report(AiPhase::Suspended, Some(reason));
    }

    /// The model does not fit at the moment. With known GPUs, the memory is compared again every
    /// second. Otherwise the next attempt has to look for them, so it waits.
    fn postpone(&self, life: &mut Lifecycle, demand: &Demand, reason: String) {
        if life.devices.is_some() {
            self.pause(reason);
        } else {
            self.suspend(life, demand, reason);
        }
    }

    /// Whether the model that waits for memory fits now. Starts nothing.
    fn fits(&self, life: &Lifecycle, demand: &Demand, memory: &MemorySample) -> bool {
        let model = self.status.borrow().model.clone();
        let (Some(devices), Some(model)) = (&life.devices, model) else { return true };
        let request = self.request(demand, &model, life.mode(demand));
        !matches!(plan(&request, memory, devices), Err(Refusal::Memory(_)))
    }

    fn request<'a>(&self, demand: &'a Demand, model: &ModelInfo, mode: BackendMode) -> Request<'a> {
        Request {
            mode,
            resources: &demand.resources,
            model_mib: model.size_mib,
            layout: model.layout,
            context_tokens: demand.model.context_tokens,
            gpu_layers: demand.model.gpu_layers,
            pinned_runtime: self.factory.is_pinned(&demand.model),
        }
    }

    async fn fail(&self, life: &mut Lifecycle, reason: String) {
        self.log.write(&format!("Failed: {reason}"));
        self.unload().await;
        life.failures += 1;
        life.devices = None;
        // 15 s, 30 s, 60 s: a crashing runtime must not keep the computer busy.
        life.not_before = Some(Instant::now() + Duration::from_secs(15 << (life.failures - 1).min(4)));
        self.report(AiPhase::Failed, Some(reason));
    }

    async fn load(&self, life: &mut Lifecycle, demand: &Demand) {
        let Some(model) = self.status.borrow().model.clone() else { return };
        let gpu_is_unstable = life.gpu_failures >= MAX_GPU_FAILURES;
        let chosen = demand.model.backend;
        if gpu_is_unstable && chosen == BackendMode::Gpu {
            life.failures = MAX_START_FAILURES;
            let reason = format!(
                "The model stopped working on the GPU several times. {UPDATE_DRIVER} and try again, or choose Automatic \
                 or CPU only."
            );
            return self.fail(life, reason).await;
        }
        if chosen == BackendMode::Gpu && demand.model.gpu_layers == Some(0) {
            // Nothing changes until the settings do.
            life.failures = MAX_START_FAILURES;
            let reason =
                "GPU only is chosen, but the number of GPU layers is 0, which means the CPU. Leave the number \
                          empty, or choose Automatic or CPU only.";
            return self.fail(life, reason.into()).await;
        }
        let mode = life.mode(demand);
        let report = match (mode, life.devices.take()) {
            (BackendMode::Cpu, _) => DeviceReport::default(),
            (_, Some(known)) => known,
            _ => {
                let phase = self.status.borrow().phase;
                if !matches!(phase, AiPhase::Suspended | AiPhase::Failed) {
                    self.report(AiPhase::Loading, None);
                }
                tokio::select! {
                    report = self.factory.devices(&demand.model) => report,
                    _ = self.obsolete(demand, true) => {
                        self.log.write("Stopped looking for GPUs: no longer needed.");
                        return self.report(AiPhase::Idle, None);
                    }
                }
            }
        };
        let memory = self.monitor.sample(None);
        self.describe_situation(demand, &model, mode, &memory, &report);
        if memory.pressure.is_some() && report.problem.is_none() && report.devices.iter().all(Device::is_integrated) {
            life.devices = Some(report.clone());
        }
        if memory.pressure == Some(Pressure::Critical) {
            return self.hold(life);
        }
        let advice = if memory.pressure.is_some() { RESUMES } else { FREE_MEMORY };
        let request = self.request(demand, &model, mode);
        // "Suspended" and "Failed" end only with a real attempt, which avoids a flickering status.
        let plan = match plan(&request, &memory, &report) {
            Ok(plan) => plan,
            Err(Refusal::Memory(reason)) => {
                // With a dedicated GPU, every model needs the same RAM.
                let helps = report.devices.iter().all(Device::is_integrated) && has_smaller_model(model.size_mib);
                let smaller = if helps { format!(" {SMALLER_MODEL}") } else { String::new() };
                return self.postpone(life, demand, format!("{reason} {advice}{smaller}"));
            }
            Err(Refusal::Hardware(reason)) => return self.fail(life, reason).await,
        };
        let mut note = plan.note;
        if gpu_is_unstable {
            note = Some("The model stopped working on the GPU several times.".into());
        }
        self.report(AiPhase::Loading, None);
        let mut problem = String::new();
        for attempt in plan.attempts {
            // Other programs may have taken memory during an earlier attempt.
            let before = self.monitor.sample(attempt.device.as_ref());
            if before.pressure == Some(Pressure::Critical) {
                return self.hold(life);
            }
            let needed = required_ram(&demand.resources, &attempt, &before);
            if before.ram_available_mib < needed {
                self.log.write(&format!("Skipped {}: {} MB of RAM left.", attempt.label(), before.ram_available_mib));
                if problem.is_empty() {
                    let available = before.ram_available_mib;
                    let reason =
                        format!("Not enough system RAM: {needed} MB must be free, {available} MB are. {advice}");
                    return self.postpone(life, demand, reason);
                }
                continue;
            }
            self.log.write(&format!("Trying {}: {} (estimated).", attempt.label(), attempt.estimate()));
            let start = self.factory.start(&demand.model, &demand.resources, &attempt);
            // Dropping `start` ends the child process and frees its memory.
            let result = tokio::select! {
                result = start => result,
                _ = self.obsolete(demand, true) => {
                    self.log.write("Stopped loading: no longer needed.");
                    return self.report(AiPhase::Idle, None);
                }
                _ = self.starvation(demand, &attempt) => {
                    let reason = "System RAM ran out while the model was loading.";
                    if memory.pressure.is_some() {
                        return self.retreat(life, reason);
                    }
                    return self.suspend(life, demand, reason.into());
                }
            };
            match result {
                Ok(runtime) => {
                    let description = runtime.backend();
                    let after = self.monitor.sample(attempt.device.as_ref());
                    let details = RuntimeDetails { estimate: attempt.estimate(), reported: runtime.details() };
                    self.log.write(&format!("Ready. {description}. {}", details.reported));
                    self.log.write(&difference(&before, &after));
                    if let Some(memory) = runtime.memory() {
                        self.log.write(&format!(
                            "Measured RAM of llama.cpp: {} MB, {} MB at most while loading.",
                            memory.current_mib, memory.peak_mib
                        ));
                    }
                    *self.gpu.lock().unwrap() = attempt.device.clone();
                    life.usage = usage(&attempt, &description);
                    *self.runtime.lock().unwrap() = Some(runtime);
                    life.unwanted_since = None;
                    life.gauge.reset();
                    life.calm_since = None;
                    (life.loaded, life.note) = (Some(Instant::now()), note.clone());
                    self.request_failures.store(0, Ordering::Relaxed);
                    self.timeouts.store(0, Ordering::Relaxed);
                    self.slow.store(false, Ordering::Relaxed);
                    self.worked.store(false, Ordering::Relaxed);
                    self.status.send_modify(|status| {
                        status.phase = AiPhase::Ready;
                        status.message = note;
                        status.backend = Some(description);
                        status.runtime = Some(details);
                    });
                    return;
                }
                Err(message) => {
                    let message = format!("{} could not be used: {message}", attempt.label());
                    self.log.write(&message);
                    // The first problem concerns the preferred device.
                    if problem.is_empty() {
                        problem = message.clone();
                    }
                    if attempt.device.is_some() {
                        note.get_or_insert(message);
                    }
                }
            }
        }
        if is_memory_problem(&problem) {
            problem = format!("{problem} {ALLOCATION_FAILED}");
        } else if chosen == BackendMode::Gpu {
            problem += &format!(" {UPDATE_DRIVER}, or choose Automatic or CPU only.");
        }
        self.fail(life, problem).await;
    }

    /// Ends when so little RAM is left while weights are loaded into it that the whole computer
    /// suffers. A model that goes to the GPU takes a known, small amount, so its start continues
    /// unless the memory is really refused.
    async fn starvation(&self, demand: &Demand, attempt: &Attempt) {
        if attempt.only_on_gpu() {
            return std::future::pending().await;
        }
        let mut since = None;
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if !starves(&demand.resources, &self.monitor.sample(None)) {
                since = None;
            } else if since.get_or_insert_with(Instant::now).elapsed() >= MAX_STARVATION {
                return;
            }
        }
    }

    fn describe_situation(
        &self,
        demand: &Demand,
        model: &ModelInfo,
        mode: BackendMode,
        memory: &MemorySample,
        report: &DeviceReport,
    ) {
        self.log.write(&format!(
            "Start: setting {:?}, using {mode:?}; {} ({}), {} MB, embeddings {} MB, {} layers; context {} tokens; GPU \
             layers {}; {} llama.cpp.",
            demand.model.backend,
            model.name,
            model.architecture,
            model.size_mib,
            model.layout.embedding_mib,
            model.layout.layers,
            demand.model.context_tokens,
            demand.model.gpu_layers.map_or("automatic".into(), |layers| layers.to_string()),
            if demand.model.runtime_path.is_some() { "another" } else { "included" },
        ));
        self.log.write(&format!(
            "Free RAM {} of {} MB, reserve {} MB, or none {}.",
            memory.ram_available_mib,
            memory.ram_total_mib,
            ram_floor(&demand.resources, Usage::Cpu, memory),
            match memory.pressure {
                None => "with the whole model on a dedicated GPU".into(),
                Some(pressure) => format!("for a dedicated GPU. The memory pressure is {pressure:?}"),
            },
        ));
        if mode == BackendMode::Cpu {
            return;
        }
        for device in &report.devices {
            self.log.write(&format!("GPU {}: {}; {}.", device.id, device.name, device.describe_memory(),));
        }
        if report.devices.is_empty() || report.problem.is_some() {
            self.log.write(&format!("GPU: {}", report.problem.as_deref().unwrap_or("none found")));
        }
    }
}

fn difference(before: &MemorySample, after: &MemorySample) -> String {
    let ram = format!("Free RAM {} -> {} MB.", before.ram_available_mib, after.ram_available_mib);
    match (before.vram_free_mib, after.vram_free_mib) {
        (None, None) => ram,
        (before, after) => {
            format!("{ram} Free memory of this GPU {} -> {} MB.", megabytes(before), megabytes(after))
        }
    }
}

fn megabytes(value: Option<u64>) -> String {
    value.map_or("unknown".into(), |value| value.to_string())
}

fn has_smaller_model(size_mib: u64) -> bool {
    crate::library::MODELS.iter().any(|model| model.megabytes * 1_000_000 / (1024 * 1024) + 100 < size_mib)
}

/// Whether llama.cpp was refused memory, see `memory_problem` in `llama.rs`.
fn is_memory_problem(message: &str) -> bool {
    ["ran out of memory", "Not enough system RAM", "could not get the memory"].iter().any(|text| message.contains(text))
}

/// llama.cpp's own report decides, not the plan.
fn usage(attempt: &Attempt, backend: &str) -> Usage {
    match &attempt.device {
        None => Usage::Cpu,
        Some(_) if attempt.only_on_gpu() && backend.starts_with("GPU:") => Usage::Gpu,
        Some(_) => Usage::Shared,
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
            // These tests measure the mechanism, independent of the values that the user finds.
            demand.model.load_timeout_seconds = 180;
            demand.resources.cooldown_seconds = 120;
            demand.resources.release_delay_seconds = 0;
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
    const GPU: &str = "GPU: Mock GPU (Mock)";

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
        assert!(manager.status().message.unwrap().contains("Mock GPU (Mock), whole model could not be used"));
        assert_eq!(factory.starts(), 3, "whole model, shared, CPU");
    }

    /// The reported case: a 2891 MB model, 1708 MB of free RAM, 8192 MB of free GPU memory.
    #[tokio::test(start_paused = true)]
    async fn the_gpu_works_with_little_ram_again_and_again() {
        for mode in [BackendMode::Gpu, BackendMode::Auto] {
            let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
            factory.add_gpu();
            factory.set_model_size(2891);
            monitor.set_available(1708);
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("ai.log");
            let manager = InferenceManager::new(factory.clone(), monitor.clone()).with_log(path.clone());
            let set = |wanted| {
                manager.set_demand(|demand| {
                    demand.enabled = true;
                    demand.wanted = wanted;
                    demand.model.model_path = Some("folder/mock.gguf".into());
                    demand.model.backend = mode;
                    demand.resources.release_delay_seconds = 0;
                })
            };
            for round in 1..=3 {
                set(true);
                manager.step().await;
                let status = manager.status();
                assert_eq!(status.phase, AiPhase::Ready, "{status:?}");
                assert_eq!((status.backend.as_deref(), status.message), (Some("GPU: Mock GPU (Mock)"), None));
                assert_eq!((factory.starts(), factory.running()), (round, 1));
                assert!(manager.classify("t", &input("secret title"), LIMIT).await.is_ok());
                // RAM falls below the normal limit, but unloading would free little.
                monitor.set_available(600);
                for _ in 0..20 {
                    manager.step().await;
                    tokio::time::advance(Duration::from_secs(1)).await;
                }
                assert_eq!(manager.status().phase, AiPhase::Ready);
                monitor.set_available(1708);
                set(false);
                manager.step().await;
                assert_eq!((manager.status().phase, factory.running()), (AiPhase::Idle, 0));
            }
            let log = std::fs::read_to_string(&path).unwrap();
            for text in [
                "2891 MB",
                "Free RAM 1708 of",
                "GPU Mock0: Mock GPU; 8192 of 8192 MB of its own memory",
                "about 600 MB of RAM",
                "(estimated)",
                "Ready. GPU",
                "Unloaded.",
            ] {
                assert!(log.contains(text), "{text} is missing in\n{log}");
            }
            assert!(!log.contains("secret") && !log.contains("folder"));
        }
    }

    /// A computer with a dedicated GPU for the whole model and this much free RAM.
    fn with_gpu(available: u64) -> (Arc<MockFactory>, Arc<MockMonitor>, Arc<InferenceManager>) {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.add_gpu();
        factory.set_model_size(2891);
        monitor.set_available(available);
        let manager = manager(&factory, &monitor);
        (factory, monitor, manager)
    }

    #[tokio::test(start_paused = true)]
    async fn the_gpu_starts_with_600_mb_and_waits_with_less() {
        let (factory, monitor, manager) = with_gpu(599);
        // Many steps, but no attempt and no endless search for GPUs.
        for _ in 0..100 {
            manager.step().await;
        }
        let status = manager.status();
        assert_eq!((status.phase, factory.starts()), (AiPhase::Suspended, 0));
        let message = status.message.unwrap();
        assert!(message.contains("600 MB must be free, 599 MB are") && message.contains("system RAM"), "{message}");
        assert!(message.ends_with(FREE_MEMORY), "{message}");
        // The next attempt follows without the user, but not at once.
        monitor.set_available(600);
        manager.step().await;
        assert_eq!(factory.starts(), 0);
        tokio::time::advance(Duration::from_secs(121)).await;
        manager.step().await;
        assert_eq!((manager.status().phase, manager.status().backend.as_deref()), (AiPhase::Ready, Some(GPU)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_on_the_gpu_keeps_working_with_little_ram() {
        let (factory, monitor, manager) = with_gpu(600);
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
        for available in [599, 100, 0] {
            monitor.set_available(available);
            for _ in 0..60 {
                manager.step().await;
                tokio::time::advance(Duration::from_secs(1)).await;
            }
            assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, 1), "{available} MB");
            assert!(manager.classify("t", &input("a"), LIMIT).await.is_ok());
        }
        // Each new start needs the 600 MB again: after a crash and in the next session.
        factory.crash();
        for _ in 0..60 {
            manager.step().await;
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Suspended, 1));
        monitor.set_available(600);
        tokio::time::advance(Duration::from_secs(121)).await;
        manager.step().await;
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, 2));
        manager.set_demand(|demand| demand.wanted = false);
        manager.step().await;
        monitor.set_available(599);
        manager.set_demand(|demand| demand.wanted = true);
        manager.step().await;
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Suspended, 2));
    }

    /// Loading may use up the 600 MB. Only memory that is really refused stops it.
    #[tokio::test(start_paused = true)]
    async fn loading_on_the_gpu_may_use_the_ram_it_asked_for() {
        let (factory, monitor, manager) = with_gpu(600);
        factory.set_load_time(Duration::from_secs(60));
        let loading = tokio::spawn({
            let manager = manager.clone();
            async move { manager.step().await }
        });
        tokio::time::sleep(Duration::from_secs(5)).await;
        monitor.set_available(0);
        loading.await.unwrap();
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, 1));
    }

    #[tokio::test(start_paused = true)]
    async fn refused_memory_is_reported_and_tried_only_a_few_times() {
        for (failure, resource) in [
            ("The GPU ran out of memory while the model was loading.", "The GPU ran out of memory"),
            ("Not enough system RAM to load the model.", "Not enough system RAM"),
        ] {
            let (factory, _, manager) = with_gpu(700);
            manager.set_demand(|demand| demand.model.backend = BackendMode::Gpu);
            factory.fail_backend(BackendMode::Gpu);
            factory.set_failure(failure);
            for _ in 0..1000 {
                manager.step().await;
                tokio::time::advance(Duration::from_secs(1)).await;
            }
            let status = manager.status();
            assert_eq!((status.phase, factory.starts()), (AiPhase::Failed, MAX_START_FAILURES as usize));
            let message = status.message.unwrap();
            assert!(message.contains(resource) && message.ends_with(ALLOCATION_FAILED), "{message}");
            assert!(!message.contains("driver"), "{message}");
            // "Try again" works when the memory is available.
            factory.clear_failures();
            manager.set_demand(|demand| demand.retry += 1);
            manager.step().await;
            assert_eq!(manager.status().phase, AiPhase::Ready);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn gpu_only_never_uses_the_cpu() {
        // No GPU, a CPU-only runtime, and a GPU that does not start.
        for (gpu, problem, expected) in [
            (false, None, "No compatible GPU was found."),
            (false, Some("The llama.cpp version in use has no GPU support."), "no GPU support"),
            (true, None, "could not be used: Simulated start failure."),
        ] {
            let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
            if gpu {
                factory.add_gpu();
                factory.fail_backend(BackendMode::Gpu);
            }
            if let Some(problem) = problem {
                factory.set_gpu_problem(problem);
            }
            let manager = manager(&factory, &monitor);
            manager.set_demand(|demand| demand.model.backend = BackendMode::Gpu);
            manager.step().await;
            let status = manager.status();
            assert_eq!((status.phase, status.backend), (AiPhase::Failed, None));
            let message = status.message.unwrap();
            assert!(message.contains(expected) && message.contains("Automatic or CPU only"), "{message}");
            assert_eq!(factory.running(), 0);
            // The same computer works with "Automatic".
            manager.set_demand(|demand| demand.model.backend = BackendMode::Auto);
            manager.step().await;
            assert_eq!(manager.status().backend.as_deref(), Some("CPU"));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn gpu_only_stops_after_repeated_crashes() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.add_gpu();
        let manager = manager(&factory, &monitor);
        manager.set_demand(|demand| demand.model.backend = BackendMode::Gpu);
        for _ in 0..500 {
            manager.step().await;
            factory.crash();
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        assert_eq!(factory.starts(), MAX_GPU_FAILURES as usize);
        assert!(manager.status().message.unwrap().contains("several times"));
    }

    #[tokio::test(start_paused = true)]
    async fn memory_that_disappears_while_loading_stops_the_start() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        // Weights go to RAM here.
        factory.set_load_time(Duration::from_secs(60));
        let manager = manager(&factory, &monitor);
        let loading = tokio::spawn({
            let manager = manager.clone();
            async move { manager.step().await }
        });
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(manager.status().phase, AiPhase::Loading);
        monitor.set_available(100);
        tokio::time::sleep(Duration::from_secs(5)).await;
        loading.await.unwrap();
        assert_eq!((manager.status().phase, factory.running()), (AiPhase::Suspended, 0));
        assert!(manager.status().message.unwrap().contains("System RAM ran out"));
        // It continues by itself when memory is free again.
        monitor.set_available(9000);
        factory.set_load_time(Duration::ZERO);
        tokio::time::advance(Duration::from_secs(121)).await;
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
    }

    #[tokio::test(start_paused = true)]
    async fn an_unstable_gpu_is_no_longer_used() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.add_gpu();
        let manager = manager(&factory, &monitor);
        for expected in [GPU, GPU, "CPU"] {
            manager.step().await;
            assert_eq!(manager.status().backend.as_deref(), Some(expected));
            if expected == GPU {
                factory.crash();
                manager.step().await;
                assert_eq!(manager.status().phase, AiPhase::Failed);
                tokio::time::advance(Duration::from_secs(61)).await;
            }
        }
        assert!(manager.status().message.is_some());
        manager.set_demand(|demand| demand.retry += 1);
        manager.step().await;
        assert_eq!(manager.status().backend.as_deref(), Some(GPU));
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

    /// A Mac with unified memory. The simulated model needs 1640 MB on the GPU and on the CPU.
    const NEED: u64 = 1640;

    fn mac(available: u64, pressure: Pressure) -> (Arc<MockFactory>, Arc<MockMonitor>, Arc<InferenceManager>) {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.add_device("MTL0", "Apple M1", 5460);
        monitor.set_available(available);
        monitor.set_pressure(pressure);
        let manager = manager(&factory, &monitor);
        (factory, monitor, manager)
    }

    /// The supervisor without waiting for real time: one step each second.
    async fn run(manager: &InferenceManager, seconds: u64) {
        for _ in 0..seconds {
            manager.step().await;
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        manager.step().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_mac_loads_by_color_and_by_what_fits() {
        for (pressure, available, phase) in [
            (Pressure::Normal, NEED, AiPhase::Ready),
            (Pressure::Normal, NEED - 1, AiPhase::Suspended),
            (Pressure::Warning, NEED + 256, AiPhase::Ready),
            (Pressure::Warning, NEED + 255, AiPhase::Suspended),
            (Pressure::Critical, 12000, AiPhase::Suspended),
        ] {
            let (factory, _, manager) = mac(available, pressure);
            manager.step().await;
            assert_eq!(manager.status().phase, phase, "{pressure:?} {available}");
            assert_eq!(factory.starts(), usize::from(phase == AiPhase::Ready));
            if phase == AiPhase::Suspended {
                let message = manager.status().message.unwrap();
                assert!(message.contains("Blocklists and daily limits still work. AI resumes"), "{message}");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn only_lasting_red_unloads_on_a_mac() {
        let (factory, monitor, manager) = mac(12000, Pressure::Normal);
        manager.step().await;
        for pressure in [Pressure::Normal, Pressure::Warning] {
            monitor.set_pressure(pressure);
            monitor.set_available(10);
            run(&manager, 300).await;
            assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, 1), "{pressure:?}");
        }
        // Short peaks, also several.
        for _ in 0..3 {
            monitor.set_pressure(Pressure::Critical);
            run(&manager, 5).await;
            monitor.set_pressure(Pressure::Warning);
            run(&manager, 1).await;
        }
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, 1));
        monitor.set_pressure(Pressure::Critical);
        run(&manager, 6).await;
        assert_eq!((manager.status().phase, factory.running()), (AiPhase::Suspended, 0));
        let message = manager.status().message.unwrap();
        assert!(message.contains("low on system RAM") && message.contains("AI resumes"), "{message}");
    }

    /// Brings the model down with red pressure.
    async fn red(monitor: &MockMonitor, manager: &InferenceManager) {
        monitor.set_pressure(Pressure::Critical);
        run(manager, 6).await;
        assert_eq!(manager.status().phase, AiPhase::Suspended);
    }

    #[tokio::test(start_paused = true)]
    async fn after_red_a_mac_loads_again_on_yellow_and_red_restarts_the_wait() {
        let (factory, monitor, manager) = mac(12000, Pressure::Normal);
        manager.step().await;
        red(&monitor, &manager).await;
        monitor.set_pressure(Pressure::Warning);
        run(&manager, 100).await;
        monitor.set_pressure(Pressure::Critical);
        manager.step().await;
        // Changing between green and yellow does not matter.
        for pressure in [Pressure::Normal, Pressure::Warning] {
            monitor.set_pressure(pressure);
            run(&manager, 59).await;
        }
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Suspended, 1));
        run(&manager, 2).await;
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, 2));
    }

    #[tokio::test(start_paused = true)]
    async fn the_wait_doubles_each_time_red_comes_back() {
        let (factory, monitor, manager) = mac(12000, Pressure::Normal);
        manager.step().await;
        for (round, wait) in [(1, 120), (2, 240), (3, 480)] {
            red(&monitor, &manager).await;
            monitor.set_pressure(Pressure::Warning);
            run(&manager, wait - 1).await;
            assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Suspended, round), "{wait} s");
            run(&manager, 1).await;
            assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, round + 1), "{wait} s");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_start_that_red_stops_doubles_the_wait_too() {
        let (factory, monitor, manager) = mac(12000, Pressure::Normal);
        factory.set_load_time(Duration::from_secs(60));
        for (round, wait) in [(1, 120), (2, 240)] {
            let loading = tokio::spawn({
                let manager = manager.clone();
                async move { manager.step().await }
            });
            tokio::time::sleep(Duration::from_secs(5)).await;
            assert_eq!(manager.status().phase, AiPhase::Loading);
            // A short peak does not stop it.
            monitor.set_pressure(Pressure::Critical);
            tokio::time::sleep(Duration::from_secs(2)).await;
            monitor.set_pressure(Pressure::Warning);
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert_eq!(manager.status().phase, AiPhase::Loading);
            monitor.set_pressure(Pressure::Critical);
            loading.await.unwrap();
            assert_eq!((manager.status().phase, factory.running()), (AiPhase::Suspended, 0));
            monitor.set_pressure(Pressure::Warning);
            run(&manager, wait - 2).await;
            assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Suspended, round), "{wait} s");
            tokio::time::advance(Duration::from_secs(2)).await;
        }
        factory.set_load_time(Duration::ZERO);
        manager.step().await;
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, 3));
    }

    #[tokio::test(start_paused = true)]
    async fn after_the_wait_the_model_is_loaded_as_soon_as_it_fits() {
        let (factory, monitor, manager) = mac(12000, Pressure::Normal);
        manager.step().await;
        red(&monitor, &manager).await;
        monitor.set_pressure(Pressure::Warning);
        monitor.set_available(NEED + 255);
        let checks = factory.checks();
        run(&manager, 1000).await;
        // Nothing is started or looked for meanwhile, and the file is not read every second.
        assert_eq!((manager.status().phase, factory.starts(), factory.searches()), (AiPhase::Suspended, 1, 1));
        assert!(factory.checks() - checks <= 35, "{}", factory.checks() - checks);
        monitor.set_available(NEED + 256);
        run(&manager, 1).await;
        assert_eq!((manager.status().phase, factory.starts(), factory.searches()), (AiPhase::Ready, 2, 1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_reset_shortens_the_wait_but_never_loads_on_red() {
        for (name, reset) in [
            ("try again", (|demand| demand.retry += 1) as fn(&mut Demand)),
            ("another model", |demand| demand.model.model_path = Some("other.gguf".into())),
            ("new session", |demand| demand.wanted = true),
            ("nothing", |_| {}),
        ] {
            let (factory, monitor, manager) = mac(12000, Pressure::Normal);
            manager.step().await;
            // Twice, so the next wait is 240 seconds.
            red(&monitor, &manager).await;
            monitor.set_pressure(Pressure::Warning);
            run(&manager, 121).await;
            red(&monitor, &manager).await;
            assert_eq!(factory.starts(), 2);
            if name == "new session" {
                manager.set_demand(|demand| demand.wanted = false);
                manager.step().await;
            }
            manager.set_demand(reset);
            run(&manager, 300).await;
            assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Suspended, 2), "{name}: red");
            monitor.set_pressure(Pressure::Warning);
            run(&manager, 119).await;
            assert_eq!(factory.starts(), 2, "{name}: the usual wait remains");
            run(&manager, 2).await;
            assert_eq!(factory.starts(), if name == "nothing" { 2 } else { 3 }, "{name}");
        }
        // Without red before, they start at once, as on other systems.
        let (factory, monitor, manager) = mac(100, Pressure::Normal);
        run(&manager, 1).await;
        monitor.set_available(12000);
        manager.set_demand(|demand| demand.retry += 1);
        manager.step().await;
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, 1));
    }

    /// The pressure is unknown on Windows and Linux. There, the reserve and the fixed wait remain.
    #[tokio::test(start_paused = true)]
    async fn without_a_reported_pressure_nothing_changes() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.add_device("Vulkan0", "AMD Radeon(TM) Graphics", 8000);
        monitor.set_available(767);
        let manager = manager(&factory, &monitor);
        manager.step().await;
        let message = manager.status().message.unwrap();
        assert!(message.contains("768 MB reserve") && message.contains("tries again on its own"), "{message}");
        // Free memory alone does not shorten the wait, and each attempt looks for GPUs again.
        monitor.set_available(12000);
        run(&manager, 119).await;
        assert_eq!((manager.status().phase, factory.searches()), (AiPhase::Suspended, 1));
        run(&manager, 1).await;
        assert_eq!((manager.status().phase, factory.searches()), (AiPhase::Ready, 2));
        // Little RAM alone ends the model, each time with the same wait.
        for starts in [1, 2] {
            monitor.set_available(767);
            run(&manager, 6).await;
            assert_eq!(manager.status().phase, AiPhase::Suspended);
            monitor.set_available(12000);
            run(&manager, 120).await;
            assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, starts + 1));
        }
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
        let (factory, _, manager) = ready().await;
        manager.set_demand(|demand| demand.wanted = false);
        manager.step().await;
        assert_eq!((manager.status().phase, factory.running()), (AiPhase::Idle, 0));
        // The user can keep it a little longer for the next session.
        manager.set_demand(|demand| {
            demand.wanted = true;
            demand.resources.release_delay_seconds = 60;
        });
        manager.step().await;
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

    /// A model that is still in memory is no permission to use it.
    #[tokio::test(start_paused = true)]
    async fn nothing_is_classified_without_a_session() {
        let (factory, _, manager) = ready().await;
        manager.set_demand(|demand| demand.resources.release_delay_seconds = 60);
        factory.script(Script::Hang);
        let requests: Vec<_> = ["running", "waiting"]
            .map(|context| {
                let manager = manager.clone();
                tokio::spawn(async move { manager.classify(context, &input("a"), LIMIT).await })
            })
            .into();
        tokio::time::sleep(Duration::from_millis(10)).await;
        manager.set_demand(|demand| demand.wanted = false);
        for request in requests {
            assert_eq!(request.await.unwrap(), Err(InferenceError::Cancelled));
        }
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready, "still loaded");
        assert_eq!(manager.classify("t", &input("a"), LIMIT).await, Err(InferenceError::Unavailable));
        assert_eq!(factory.requests(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn the_model_file_is_not_read_again_and_again() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        let manager = manager(&factory, &monitor);
        manager.set_demand(|demand| demand.wanted = false);
        for _ in 0..300 {
            manager.step().await;
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        assert!(factory.checks() <= 11, "{} times in five minutes", factory.checks());
        // It is checked again right before it is used, and at once when the settings change.
        let before = factory.checks();
        manager.set_demand(|demand| demand.wanted = true);
        manager.step().await;
        assert_eq!((factory.checks(), manager.status().phase), (before + 1, AiPhase::Ready));
        factory.set_problem(Some(ConfigProblem::BadModel("damaged".into())));
        manager.set_demand(|demand| demand.model.model_path = Some("other.gguf".into()));
        for _ in 0..20 {
            manager.step().await;
        }
        assert_eq!((factory.checks(), manager.status().phase), (before + 2, AiPhase::NoModel));
        // A file that is available again is noticed without any change of the settings.
        factory.set_problem(None);
        tokio::time::advance(Duration::from_secs(31)).await;
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
    }

    #[tokio::test(start_paused = true)]
    async fn looking_for_gpus_can_be_interrupted() {
        for change in [
            (|demand: &mut Demand| demand.wanted = false) as fn(&mut Demand),
            |demand| demand.enabled = false,
            |demand| demand.model.model_path = Some("other.gguf".into()),
            |demand| demand.retry += 1,
        ] {
            let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
            factory.set_discovery_time(Duration::from_secs(60));
            let manager = manager(&factory, &monitor);
            let looking = tokio::spawn({
                let manager = manager.clone();
                async move { manager.step().await }
            });
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert_eq!(manager.status().phase, AiPhase::Loading);
            manager.set_demand(change);
            tokio::time::timeout(Duration::from_secs(1), looking).await.unwrap().unwrap();
            assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Idle, 0));
        }
        // Closing Eclipse does not wait for it either.
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.set_discovery_time(Duration::from_secs(60));
        let manager = manager(&factory, &monitor);
        tokio::spawn(manager.clone().supervise());
        tokio::time::sleep(Duration::from_secs(1)).await;
        tokio::time::timeout(Duration::from_secs(1), manager.shutdown()).await.unwrap();
        assert_eq!((manager.status().phase, factory.running()), (AiPhase::Off, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn gpu_only_with_zero_layers_is_a_contradiction_and_not_the_cpu() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.add_gpu();
        let manager = manager(&factory, &monitor);
        manager.set_demand(|demand| {
            demand.model.backend = BackendMode::Gpu;
            demand.model.gpu_layers = Some(0);
        });
        for _ in 0..200 {
            manager.step().await;
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        let status = manager.status();
        assert_eq!((status.phase, factory.starts()), (AiPhase::Failed, 0));
        assert!(status.message.unwrap().contains("GPU layers is 0"));
        manager.set_demand(|demand| demand.model.backend = BackendMode::Auto);
        manager.step().await;
        assert_eq!(manager.status().backend.as_deref(), Some("CPU"));
    }

    #[tokio::test(start_paused = true)]
    async fn only_the_memory_of_the_gpu_in_use_counts() {
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        factory.add_device("Vulkan0", "AMD Radeon(TM) 860M Graphics", 8000);
        factory.add_device("Vulkan1", "NVIDIA GeForce RTX 4060", 3000);
        factory.add_device("Vulkan2", "NVIDIA GeForce RTX 4090", 8000);
        for (id, free) in [("Vulkan0", 50), ("Vulkan1", 50), ("Vulkan2", 8000)] {
            monitor.set_gpu(id, free);
        }
        let manager = manager(&factory, &monitor);
        manager.set_demand(|demand| demand.model.backend = BackendMode::Gpu);
        manager.step().await;
        assert_eq!(manager.status().backend.as_deref(), Some("GPU: NVIDIA GeForce RTX 4090 (Vulkan)"));
        let wait = |seconds| {
            let manager = manager.clone();
            async move {
                for _ in 0..seconds {
                    manager.step().await;
                    tokio::time::advance(Duration::from_secs(1)).await;
                }
                manager.status().phase
            }
        };
        assert_eq!(wait(20).await, AiPhase::Ready, "the other GPUs are full, but not in use");
        assert_eq!(manager.memory().vram_free_mib, Some(8000));
        monitor.set_gpu("Vulkan2", 50);
        assert_eq!(wait(10).await, AiPhase::Suspended);
        assert_eq!(manager.memory().vram_free_mib, None, "no GPU is in use");
    }

    /// Makes one request after the other fail by taking too long.
    async fn time_out(manager: &InferenceManager, count: u32) {
        for _ in 0..count {
            assert_eq!(manager.classify("t", &input("bad"), LIMIT).await, Err(InferenceError::Timeout));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_model_is_not_restarted_and_works_again() {
        let (factory, _, manager) = ready().await;
        factory.set_delay(LIMIT * 2);
        for _ in 0..5 {
            time_out(&manager, MAX_REQUEST_FAILURES).await;
            manager.step().await;
            let status = manager.status();
            assert_eq!(status.phase, AiPhase::Ready);
            assert!(status.message.unwrap().contains("longer than the time allowed"));
        }
        assert_eq!((factory.starts(), factory.running()), (1, 1), "the same model all the time");
        factory.set_delay(Duration::ZERO);
        assert_eq!(manager.classify("t", &input("bad"), LIMIT).await, Ok(Label::Unproductive));
        manager.step().await;
        assert_eq!((manager.status().phase, manager.status().message), (AiPhase::Ready, None));
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_that_does_not_answer_at_all_is_restarted() {
        let (factory, _, manager) = ready().await;
        factory.set_stuck(true);
        time_out(&manager, MAX_REQUEST_FAILURES).await;
        manager.step().await;
        assert_eq!((manager.status().phase, factory.running()), (AiPhase::Failed, 0));
        factory.set_stuck(false);
        tokio::time::advance(Duration::from_secs(16)).await;
        manager.step().await;
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Ready, 2));
        // The end of the session does not wait for the answer.
        factory.set_stuck(true);
        time_out(&manager, MAX_REQUEST_FAILURES).await;
        let looking = tokio::spawn({
            let manager = manager.clone();
            async move { manager.step().await }
        });
        tokio::time::sleep(Duration::from_secs(1)).await;
        manager.set_demand(|demand| demand.wanted = false);
        tokio::time::timeout(Duration::from_secs(1), looking).await.unwrap().unwrap();
        manager.step().await;
        assert_eq!((manager.status().phase, factory.running()), (AiPhase::Idle, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_for_other_requests_is_not_a_failure_of_the_model() {
        let (factory, _, manager) = ready().await;
        factory.set_delay(LIMIT * 3);
        let long = tokio::spawn({
            let manager = manager.clone();
            async move { manager.classify("other", &input("good"), LIMIT * 4).await }
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        for _ in 0..2 {
            assert_eq!(manager.classify("t", &input("a"), LIMIT).await, Err(InferenceError::Busy));
        }
        assert_eq!(manager.timeouts.load(Ordering::Relaxed), 0);
        assert_eq!(long.await.unwrap(), Ok(Label::Productive));
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_session_gets_ai_again_after_failures_in_an_earlier_one() {
        let (factory, _, manager) = ready().await;
        for _ in 0..200 {
            factory.crash();
            manager.step().await;
            tokio::time::advance(Duration::from_secs(5)).await;
        }
        assert_eq!((manager.status().phase, factory.starts()), (AiPhase::Failed, MAX_START_FAILURES as usize));
        manager.set_demand(|demand| demand.wanted = false);
        manager.step().await;
        manager.set_demand(|demand| demand.wanted = true);
        manager.step().await;
        assert_eq!(manager.status().phase, AiPhase::Ready);
        // Failures long ago do not count either, if the model worked in between.
        for _ in 0..MAX_START_FAILURES * 2 {
            assert!(manager.classify("t", &input("good"), LIMIT).await.is_ok());
            tokio::time::advance(STABLE).await;
            manager.step().await;
            factory.crash();
            manager.step().await;
            tokio::time::advance(Duration::from_secs(16)).await;
            manager.step().await;
            assert_eq!(manager.status().phase, AiPhase::Ready);
        }
    }
}
