//! The Decision Engine: the only component that decides whether a page is allowed.
//!
//! It combines the deterministic rules in [`crate::rules`] with the cache and the
//! classifier. A classifier only reports a label; [`Engine`] maps labels to actions.
//! Desktop applications are decided in `engine/desktop.rs`, with the same parts.
//! Applying an action is the job of the enforcement side: `ipc` sends decisions and
//! policy changes to the browser, and the extension carries them out.

use crate::activity;
use crate::cache::{DecisionCache, POLICY_VERSION};
use crate::inference::manager::{AiPhase, InferenceManager};
use crate::inference::prompt::{check_tasks, PROMPT_VERSION};
use crate::inference::{ClassificationInput, Device, DeviceReport, InferenceError, PageContent, Subject};
use crate::library::Library;
use crate::model::*;
use crate::protocol::PageRef;
use crate::rules::{self, PageAddress, RuleInput, RuleMatch};
use crate::schedule;
use crate::store::Store;
use crate::ui::{BlockedPage, GateState, News, Restriction, SiteList, Snapshot, UiAction, Verdict};
use crate::usage::Usage;
use crate::util::{clean_text, keyed_digest, new_id, now_ms, Millis};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{watch, Notify};

mod browsers;
mod desktop;
mod incognito;
mod limits;
mod models;
mod setup;
mod start;

pub use desktop::Indicator;
use models::LibraryAction;
use start::{task_title, Start};

const MAX_BLOCKED_PAGES: usize = 30;
const PROVISIONAL_MINUTES: i64 = 10;
const MINUTE: Millis = 60_000;
/// How often a change that could not be saved is tried again.
const SAVE_RETRY: Millis = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Allow,
    Block,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Inactive,
    Strict,
    /// A daily limit is used up.
    Limit,
    /// A task has to be declared first.
    Gate,
    /// A browser without its extension.
    Browser,
    Privacy,
    Whitelist,
    Override,
    Cache,
    Ai,
    /// AI could not decide, so only the deterministic rules applied.
    Fallback,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub action: Action,
    pub source: Source,
    pub label: Option<Label>,
    pub message: String,
    /// Present if the decision can be disputed.
    pub assessment_id: Option<String>,
    /// The policy the decision is based on. The browser drops outdated decisions.
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "lowercase")]
pub enum Preflight {
    Decided {
        decision: Decision,
    },
    /// The page has to be read before a decision is possible.
    Assess {
        revision: u64,
    },
    /// A private website: it is assessed by its name alone, and the browser must not read it.
    Private {
        revision: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DisputeOutcome {
    Accepted,
    Rejected,
    /// AI was unavailable. The page is allowed for a short time without assessment.
    Provisional,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisputeResult {
    pub outcome: DisputeOutcome,
    pub message: String,
    pub expires_at: Option<Millis>,
    /// The policy the answer is based on. The browser drops outdated answers.
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineError {
    /// Tasks, session or rules changed meanwhile, or a newer request replaced this one.
    Superseded,
    Invalid(String),
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Superseded => formatter.write_str("Your tasks or the session changed meanwhile. Try again."),
            Self::Invalid(message) => formatter.write_str(message),
        }
    }
}

/// The request context of disputes made in the desktop window instead of a browser tab.
pub const UI_CONTEXT: &str = "ui";

/// What the browser needs to know. Pushed whenever it changes.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    /// Increases when a page may have to be assessed again.
    pub revision: u64,
    pub session_active: bool,
    pub session_ends_at: Option<Millis>,
    /// The entries to enforce now; empty when strict blocking is not active.
    pub strict: Vec<String>,
    /// Strict blocking also applies without a session.
    pub strict_always: bool,
    /// A task has to be declared first, so ordinary pages wait too.
    pub gate: bool,
    /// Websites with a daily limit. The browser reports which of them is in use.
    pub limits: Vec<PolicyLimit>,
    pub has_tasks: bool,
    pub ai: PolicyAi,
    pub display: AssessingDisplay,
    pub excerpt_chars: u32,
    pub timeout_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyLimit {
    pub id: String,
    pub pattern: String,
    pub used_up: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyAi {
    pub phase: AiPhase,
    pub message: Option<String>,
}

struct Blocked {
    page: BlockedPage,
    page_ref: PageRef,
    input: ClassificationInput,
    session_id: String,
    tasks_key: String,
}

struct Inner {
    state: Persisted,
    cache: DecisionCache,
    revision: u64,
    blocked: VecDeque<Blocked>,
    notice: Option<String>,
    retry: u32,
    browsers: browsers::Browsers,
    /// A session that waits for valid tasks.
    pending: Option<start::Pending>,
    usage: Usage,
    /// For each connected browser.
    reports: HashMap<String, limits::Report>,
    /// The Incognito pages in use now, by request context.
    incognito: HashMap<String, incognito::Current>,
    desktop: desktop::DesktopState,
    /// The last restriction of an application, for the window of Eclipse.
    restriction: Option<Restriction>,
    /// The task of the chatbar that has no answer yet.
    declared: Option<String>,
    /// A task for the running session. The earlier one counts until this one is accepted.
    candidate: Option<String>,
    verdict: Option<Verdict>,
    news: Option<News>,
    /// For verdicts and news.
    number: u64,
    /// Increases when an answer about a task may belong to an earlier situation.
    epoch: u64,
    /// When the last task ended while Eclipse was running.
    task_ended: Option<Millis>,
    /// Pages that are being checked: the request context and what is shown.
    page_checks: Vec<(String, String)>,
    /// To notice that the clock was set back.
    last_tick: Option<Millis>,
    /// Set while Eclipse exits: nothing is enforced any more.
    closing: bool,
    /// The file is older than the state in memory. The time of the next attempt.
    unsaved: Option<Millis>,
    /// The GPUs, after the user asked which models suit this computer.
    hardware: Option<DeviceReport>,
    /// To notice that the user chose another file while a model was downloaded.
    model_before_download: Option<String>,
    trial: Option<setup::Trial>,
}

/// What a change of the state needs besides being saved.
#[derive(Default)]
struct Change {
    /// The browser has to check its pages again.
    reassess: bool,
    /// The user deleted something, so it must not remain in the backup file either.
    erase: bool,
}

pub struct Engine {
    store: Store,
    manager: Arc<InferenceManager>,
    inner: Mutex<Inner>,
    policy: watch::Sender<Policy>,
    changes: watch::Sender<u64>,
    /// Changes when the user has to see the window of Eclipse.
    attention: watch::Sender<u64>,
    indicator: watch::Sender<Option<Indicator>>,
    library: Library,
    look_for_hardware: Notify,
    try_model: Notify,
}

const REJECTED: &str = "Eclipse still sees no connection to your tasks. You can explain it differently, change your \
                        tasks or end the session.";

fn explanation_text(raw: &str) -> Result<String, EngineError> {
    let text = clean_text(raw, MAX_EXPLANATION_CHARS);
    if text.chars().count() < 3 {
        return Err(EngineError::Invalid("Please explain how the page helps with your task.".into()));
    }
    Ok(text)
}

/// The current situation, shared by all decisions made under one lock.
struct Context {
    session_id: Option<String>,
    tasks: Vec<String>,
    tasks_key: String,
}

enum Prepared {
    Done(Decision),
    Ask {
        input: Box<ClassificationInput>,
        page: PageRef,
        key: String,
        context: Context,
        revision: u64,
        timeout: Duration,
    },
}

impl Engine {
    pub fn open(directory: &Path, manager: Arc<InferenceManager>) -> io::Result<Arc<Self>> {
        let store = Store::open(directory)?;
        let loaded = store.load();
        let mut inner = Inner {
            cache: DecisionCache::open(directory.join("decisions.json")),
            // Time-based, so that revisions keep increasing across restarts.
            revision: now_ms() as u64,
            state: loaded.state,
            blocked: VecDeque::new(),
            notice: loaded.notice,
            retry: 0,
            browsers: Default::default(),
            pending: None,
            usage: Usage::open(directory),
            reports: HashMap::new(),
            incognito: HashMap::new(),
            desktop: Default::default(),
            restriction: None,
            declared: None,
            candidate: None,
            verdict: None,
            news: None,
            number: 0,
            epoch: 0,
            task_ended: None,
            page_checks: Vec::new(),
            last_tick: None,
            closing: false,
            unsaved: None,
            hardware: None,
            model_before_download: None,
            trial: None,
        };
        set_aside_excess_tasks(&mut inner);
        // Earlier versions had sessions without an end.
        let minutes = Millis::from(inner.state.settings.default_session_minutes);
        if let Some(session) = &mut inner.state.session {
            session.ends_at.get_or_insert(now_ms() + minutes * MINUTE);
        }
        let policy = watch::Sender::new(build_policy(&inner, &manager));
        let changes = watch::Sender::new(0);
        let engine = Arc::new(Self {
            library: models::library(directory.join("models"), changes.clone()),
            look_for_hardware: Notify::new(),
            try_model: Notify::new(),
            store,
            manager,
            inner: Mutex::new(inner),
            policy,
            changes,
            attention: watch::Sender::new(0),
            indicator: watch::Sender::new(None),
        });
        engine.tick_at(now_ms());
        let inner = engine.lock();
        // Creates the file on the first start, which also fixes the digest key.
        let saved = engine.store.save(&inner.state);
        engine.publish(&inner);
        drop(inner);
        saved.map(|_| engine)
    }

    /// Runs timers and the inference supervisor. Never returns.
    pub async fn run(self: Arc<Self>) {
        tokio::spawn(self.manager.clone().supervise());
        tokio::spawn(self.clone().check_tasks_forever());
        tokio::spawn(self.clone().check_hardware_when_asked());
        tokio::spawn(self.clone().download_models());
        tokio::spawn(self.clone().try_models_when_asked());
        let mut status = self.manager.subscribe();
        let mut was_ready = false;
        loop {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(1)) => self.tick_at(now_ms()),
                _ = status.changed() => {
                    let ready = status.borrow_and_update().phase == AiPhase::Ready;
                    let mut inner = self.lock();
                    // Pages that were allowed only because AI was not ready need another look.
                    if ready && !was_ready {
                        inner.revision += 1;
                    }
                    was_ready = ready;
                    self.publish(&inner);
                }
            }
        }
    }

    pub fn policy(&self) -> watch::Receiver<Policy> {
        self.policy.subscribe()
    }

    /// Changes whenever the user interface should read a new snapshot.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Changes when the user has to do something: a schedule waits, or an application was
    /// minimized.
    pub fn attention(&self) -> watch::Receiver<u64> {
        self.attention.subscribe()
    }

    pub fn manager(&self) -> &Arc<InferenceManager> {
        &self.manager
    }

    pub fn data_dir(&self) -> &Path {
        self.store.directory()
    }

    pub fn extra_extension_ids(&self) -> Vec<String> {
        self.lock().state.settings.extra_extension_ids.clone()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic elsewhere must not disable the engine; the state is replaced as a whole.
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn publish(&self, inner: &Inner) {
        let state = &inner.state;
        let settings = &state.settings;
        self.manager.set_demand(|demand| {
            demand.enabled = settings.ai_enabled && !inner.closing;
            let judges = settings.page_reading_consent || (settings.application_monitoring && inner.desktop.supported);
            demand.wanted = inner.task_to_check().is_some()
                || inner.trial_runs()
                || (state.session.is_some() && judges && !state.valid_tasks().is_empty());
            demand.resident = settings.keep_model_loaded || inner.open_mode();
            demand.model = settings.model.clone();
            demand.resources = settings.resources.clone();
            demand.retry = inner.retry;
        });
        let policy = build_policy(inner, &self.manager);
        self.policy.send_if_modified(|current| {
            let changed = *current != policy;
            *current = policy;
            changed
        });
        self.changes.send_modify(|count| *count += 1);
        self.show_indicator(inner, std::time::Instant::now());
    }

    /// Publishes a change. `reassess` makes the browser check its pages again, and nobody
    /// waits for answers about the old situation any more.
    fn announce(&self, inner: &mut Inner, reassess: bool) {
        if reassess {
            inner.revision += 1;
            inner.epoch += 1;
            self.manager.cancel_prefix("");
            inner.incognito.clear();
            // It was about the earlier tasks or settings.
            inner.desktop.outcome = None;
        }
        // What the AI found out during a session has no use afterwards.
        if inner.state.session.is_none() {
            inner.cache.forget();
            inner.blocked.clear();
            inner.incognito.clear();
        }
        let in_focus = inner.in_focus();
        let depends = |source| match source {
            Source::Gate | Source::Ai | Source::Cache => true,
            Source::Strict => !in_focus,
            _ => false,
        };
        if !(inner.focused() && in_focus) && inner.restriction.as_ref().is_some_and(|last| depends(last.source)) {
            inner.restriction = None;
        }
        inner.conclude();
        self.publish(inner);
    }

    /// Saves and publishes a change that takes effect in any case, such as the end of a
    /// session. Saving is repeated until it succeeds.
    fn commit(&self, inner: &mut Inner, reassess: bool) {
        self.save(inner);
        self.announce(inner, reassess);
    }

    fn save(&self, inner: &mut Inner) {
        if self.store.save(&inner.state).is_ok() {
            inner.unsaved = None;
        } else {
            inner.unsaved = Some(now_ms() + SAVE_RETRY);
            inner.notice = Some(
                "Eclipse could not save its data and will try again. Until then, a restart restores the previous state. \
                 Check the free disk space."
                    .into(),
            );
        }
    }

    /// Finishes a change by the user. If it cannot be saved, the state goes back to `before`,
    /// except for changes that end a restriction or withdraw a permission: those must work
    /// even with a full disk.
    fn settle(&self, inner: &mut Inner, before: Persisted, change: Change) -> Result<(), String> {
        let (old, new) = (&before.settings, &inner.state.settings);
        let frees = (before.session.is_some() && inner.state.session.is_none())
            || before.dismissed.len() < inner.state.dismissed.len()
            || (old.application_monitoring && !new.application_monitoring)
            || (old.window_titles && !new.window_titles)
            || (old.page_reading_consent && !new.page_reading_consent)
            || (old.ai_enabled && !new.ai_enabled);
        let saved = self.store.save(&inner.state).is_ok();
        if !saved && !frees {
            inner.state = before;
            return Err("Eclipse could not save this change, so nothing was changed. Check the free disk space.".into());
        }
        let erased = !saved || !change.erase || self.store.erase_previous(&inner.state).is_ok();
        inner.unsaved = (!saved).then(|| now_ms() + SAVE_RETRY);
        if old.page_reading_consent && !inner.state.settings.page_reading_consent {
            // Contains page titles and texts.
            inner.blocked.retain(|entry| desktop::app_of(&entry.page_ref).is_some());
        }
        if (old.application_monitoring && !inner.state.settings.application_monitoring)
            || (old.window_titles && !inner.state.settings.window_titles)
        {
            inner.blocked.retain(|entry| desktop::app_of(&entry.page_ref).is_none());
            inner.desktop.forget();
            inner.restriction = None;
        }
        self.announce(inner, change.reassess);
        if !saved {
            return Err("The change is in effect, but Eclipse could not save it and will try again. Until then, a \
                        restart restores the previous state. Check the free disk space."
                .into());
        }
        if !erased {
            return Err("It was removed, but an older copy remains in the file state.backup.json, because the file \
                        could not be changed."
                .into());
        }
        Ok(())
    }

    // ----- Decisions -----

    /// Decides without page content where possible.
    pub fn preflight(&self, page: &PageRef) -> Result<Preflight, EngineError> {
        let address = parse_page(page)?;
        let inner = self.lock();
        let context = context(&inner);
        if let Some(decision) = apply_rules(&inner, &context, page, &address, false) {
            return Ok(Preflight::Decided { decision });
        }
        let settings = &inner.state.settings;
        let possible = settings.ai_enabled
            && settings.page_reading_consent
            && context.session_id.is_some()
            && !context.tasks.is_empty();
        // Without a ready model only a stored decision can help.
        if possible && (self.manager.is_ready() || !inner.cache.is_empty()) {
            return Ok(match is_private(settings, &address) {
                true => Preflight::Private { revision: inner.revision },
                false => Preflight::Assess { revision: inner.revision },
            });
        }
        Ok(Preflight::Decided { decision: self.fallback(&inner, None) })
    }

    /// For a private website, `content` is ignored, whatever the browser sent.
    pub async fn assess(
        &self,
        request_context: &str,
        page: &PageRef,
        content: &PageContent,
    ) -> Result<Decision, EngineError> {
        let (input, page, key, context, revision, timeout) = match self.prepare(page, content)? {
            Prepared::Done(decision) => return Ok(decision),
            Prepared::Ask { input, page, key, context, revision, timeout } => {
                (*input, page, key, context, revision, timeout)
            }
        };
        let shown = self.show_page_check(request_context, &input.host);
        let result = self.manager.classify(request_context, &input, timeout).await;
        drop(shown);
        let mut inner = self.lock();
        // A late answer must not return to a cache that was cleared with its session.
        if inner.revision != revision || result == Err(InferenceError::Cancelled) {
            return Err(EngineError::Superseded);
        }
        if let Ok(label) = result {
            let lifetime = Millis::from(inner.state.settings.cache_hours) * 60 * MINUTE;
            match input.subject {
                Subject::PrivateSite => inner.cache.put_in_memory(key, label, now_ms(), lifetime),
                _ => inner.cache.put(key, label, now_ms(), lifetime),
            }
        }
        Ok(match result {
            Ok(label) => {
                let decision = decide(&mut inner, &page, input, &context, label, Source::Ai);
                self.changes.send_modify(|count| *count += 1);
                decision
            }
            Err(error) => {
                self.tell_about_page(&mut inner, &input.host, Some(error.clone()));
                self.fallback(&inner, Some(error))
            }
        })
    }

    fn prepare(&self, page: &PageRef, content: &PageContent) -> Result<Prepared, EngineError> {
        let address = parse_page(page)?;
        let mut inner = self.lock();
        let context = context(&inner);
        if let Some(decision) = apply_rules(&inner, &context, page, &address, false) {
            return Ok(Prepared::Done(decision));
        }
        let settings = &inner.state.settings;
        let model = self.manager.status().model;
        let allowed = settings.ai_enabled && settings.page_reading_consent && context.session_id.is_some();
        let (true, false, Some(model)) = (allowed, context.tasks.is_empty(), model) else {
            return Ok(Prepared::Done(self.fallback(&inner, None)));
        };
        let private = is_private(settings, &address);
        // From here on, nothing but the name of a private website is known.
        let (subject, page, url, content) = if private {
            let page = private_page(&inner.state.install_key, &address);
            (Subject::PrivateSite, page, rules::visible_address(&address).to_string(), PageContent::default())
        } else {
            (Subject::Page, page.clone(), address.url, clean_content(content, settings.excerpt_chars as usize))
        };
        let timeout = Duration::from_secs(settings.assessment_timeout_seconds.into());
        let serialized = serde_json::to_string(&content).unwrap_or_default();
        let session = context.session_id.as_deref().unwrap_or_default();
        let parts = [
            &page.page_key,
            &serialized,
            session,
            &context.tasks_key,
            &model.fingerprint,
            PROMPT_VERSION,
            POLICY_VERSION,
        ];
        let key = keyed_digest(&inner.state.install_key, &parts);
        let input = ClassificationInput {
            subject,
            tasks: context.tasks.clone(),
            url,
            host: address.host,
            program: String::new(),
            page: content,
            explanation: None,
            incognito: false,
        };
        if let Some(label) = inner.cache.get(&key, now_ms()) {
            let decision = decide(&mut inner, &page, input, &context, label, Source::Cache);
            self.changes.send_modify(|count| *count += 1);
            return Ok(Prepared::Done(decision));
        }
        if !self.manager.is_ready() {
            return Ok(Prepared::Done(self.fallback(&inner, None)));
        }
        Ok(Prepared::Ask { input: Box::new(input), page, key, context, revision: inner.revision, timeout })
    }

    /// Traditional blocking: the strict rules were already checked, so the page is allowed.
    fn fallback(&self, inner: &Inner, error: Option<InferenceError>) -> Decision {
        let settings = &inner.state.settings;
        let reason = match error {
            None if settings.ai_enabled && !settings.page_reading_consent => "You have not agreed to page checks yet.",
            error => self.fallback_reason(inner, error),
        };
        let message = format!("{reason} Only your blocklist applies.");
        plain(inner, Action::Allow, Source::Fallback, &message)
    }

    /// Why AI gave no decision.
    fn fallback_reason(&self, inner: &Inner, error: Option<InferenceError>) -> &'static str {
        let settings = &inner.state.settings;
        match error {
            Some(InferenceError::Timeout) => "The assessment took too long.",
            Some(InferenceError::Busy) => "The AI model was busy with other checks.",
            Some(InferenceError::InvalidOutput) => "The model gave no valid answer.",
            Some(_) => "The assessment failed.",
            None if !settings.ai_enabled => "AI assessment is off.",
            None if inner.state.active_tasks().is_empty() => "No current task is set.",
            None if inner.task_to_check().is_some() && inner.candidate.is_none() => "Your task is being checked.",
            None if inner.state.valid_tasks().is_empty() => {
                "Your task is not clear yet. Change or confirm it in Eclipse."
            }
            None => match self.manager.status().phase {
                AiPhase::Loading => "The AI model is loading.",
                AiPhase::Suspended => "AI is paused to free memory.",
                AiPhase::Failed => "AI is not available because of an error. Open Eclipse to try again.",
                AiPhase::NoModel => "AI is not available: no usable model is selected in Eclipse.",
                AiPhase::NoRuntime => "AI is not available: the llama.cpp runtime is missing.",
                _ => "AI is not available.",
            },
        }
    }

    pub async fn dispute(
        &self,
        request_context: &str,
        assessment_id: &str,
        explanation: &str,
    ) -> Result<DisputeResult, EngineError> {
        if self.is_incognito(request_context, assessment_id) {
            return self.dispute_incognito(request_context, assessment_id, explanation).await;
        }
        let explanation = explanation_text(explanation)?;
        let expired = || EngineError::Invalid("This decision is no longer current. Reload the page.".into());
        let (mut input, page, timeout, revision) = {
            let inner = self.lock();
            let blocked =
                inner.blocked.iter().find(|entry| entry.page.assessment_id == assessment_id).ok_or_else(expired)?;
            check_disputable(&inner, blocked)?;
            let timeout = Duration::from_secs(inner.state.settings.assessment_timeout_seconds.into());
            (blocked.input.clone(), blocked.page_ref.clone(), timeout, inner.revision)
        };
        input.explanation = Some(explanation);
        let result = self.manager.classify(request_context, &input, timeout).await;
        if result == Err(InferenceError::Cancelled) {
            return Err(EngineError::Superseded);
        }

        let mut inner = self.lock();
        // Tasks, session, rules or permissions may have changed while the model was working. The
        // revision also covers changes that were undone meanwhile.
        if inner.revision != revision {
            return Err(EngineError::Superseded);
        }
        let index =
            inner.blocked.iter().position(|entry| entry.page.assessment_id == assessment_id).ok_or_else(expired)?;
        check_disputable(&inner, &inner.blocked[index])?;
        let now = now_ms();
        let (outcome, minutes) = match result {
            Ok(label) if blocks(&inner.state.settings, input.subject, label) => {
                return Ok(DisputeResult {
                    outcome: DisputeOutcome::Rejected,
                    message: REJECTED.into(),
                    expires_at: None,
                    revision,
                });
            }
            Ok(_) => (DisputeOutcome::Accepted, i64::from(inner.state.settings.override_minutes)),
            // AI failures must not keep a page blocked that AI blocked.
            Err(_) => (DisputeOutcome::Provisional, PROVISIONAL_MINUTES),
        };
        let mut expires_at = now + minutes * MINUTE;
        if let Some(end) = inner.state.session.as_ref().and_then(|session| session.ends_at) {
            expires_at = expires_at.min(end);
        }
        let entry = &mut inner.blocked[index];
        entry.page.resolved = true;
        let app = desktop::app_of(&page).map(String::from);
        let granted = Override {
            id: new_id(),
            host: entry.page.host.clone(),
            tasks_key: entry.tasks_key.clone(),
            session_id: entry.session_id.clone(),
            page_key: page.page_key,
            created_at: now,
            expires_at,
            provisional: outcome == DisputeOutcome::Provisional,
            private: input.subject == Subject::PrivateSite,
        };
        // Only the digest of the address is stored.
        if app.is_some() {
            inner.restriction = None;
        }
        let page_key = override_key(&inner.state.install_key, &granted.page_key);
        inner.state.overrides.retain(|other| other.page_key != page_key);
        inner.state.overrides.push(Override { page_key, ..granted });
        // A tab learns the result from the answer. After a dispute in the desktop window,
        // the tabs have to ask again.
        self.commit(&mut inner, request_context == UI_CONTEXT);
        let minutes = ((expires_at - now) / MINUTE).max(1);
        // The answer covers more than the page in front.
        let subject = if app.is_some() || input.subject == Subject::PrivateSite { &input.host } else { "This page" };
        Ok(DisputeResult {
            message: match outcome {
                DisputeOutcome::Accepted => {
                    format!("Accepted. {subject} is allowed for {minutes} minutes while your tasks stay the same.")
                }
                _ => format!("AI is not available to check this. {subject} is allowed for {minutes} minutes."),
            },
            outcome,
            expires_at: Some(expires_at),
            revision: inner.revision,
        })
    }

    // ----- Time -----

    /// Ends and starts sessions, counts limits and removes expired overrides.
    pub fn tick_at(&self, now: Millis) {
        let zone = chrono::Local;
        let mut inner = self.lock();
        let inner = &mut *inner;
        let summary = |inner: &Inner| {
            let state = &inner.state;
            let start = inner.pending.as_ref().map(|pending| pending.start.clone());
            (state.session.clone(), state.overrides.len(), state.dismissed.len(), start)
        };
        let before = summary(inner);
        self.follow_the_clock(inner, now);
        let state = &mut inner.state;
        if let Some(session) = &mut state.session {
            if let Some(schedule_id) = &session.schedule_id {
                // Follow later changes of the schedule.
                let window = state
                    .schedules
                    .iter()
                    .find(|schedule| schedule.id == *schedule_id)
                    .and_then(|schedule| schedule::current_window(schedule, now, &zone));
                session.ends_at = Some(window.map_or(now, |(_, end)| end));
            }
        }
        state.dismissed.retain(|dismissed| dismissed.until > now);
        // Of several, one that brings its task along comes first, so that nobody is asked.
        let schedules = state.schedules.iter().filter(|_| !inner.closing);
        let (with_task, without): (Vec<_>, Vec<_>) = schedules.partition(|schedule| schedule.task.is_some());
        let due = with_task.into_iter().chain(without).find_map(|schedule| {
            let (_, end) = schedule::current_window(schedule, now, &zone)?;
            let dismissed = state.dismissed.iter().any(|dismissed| dismissed.schedule_id == schedule.id);
            (!dismissed).then(|| (schedule.id.clone(), end, schedule.task.clone()))
        });
        let current = state.tasks.iter().find(|task| task.is_current());
        let current = current.map(|task| (task.id.clone(), task.title.to_lowercase()));
        if let Some(session) = &mut state.session {
            let over = session.ends_at.is_some_and(|end| end <= now);
            match &due {
                // Overlapping schedules are one session, so nobody has to declare the task twice. One
                // with another task is a session of its own.
                Some((id, end, task))
                    if over
                        && session.schedule_id.is_some()
                        && task.as_ref().is_none_or(|task| {
                            current.as_ref().is_some_and(|(_, title)| *title == task.to_lowercase())
                        }) =>
                {
                    (session.schedule_id, session.ends_at) = (Some(id.clone()), Some(*end));
                    session.assigned_task = task.as_ref().and(current).map(|(id, _)| id);
                }
                // A leisure period does not delay a schedule.
                _ if over || (session.leisure && due.is_some()) => inner.end_session(now),
                _ => {}
            }
        }
        // A schedule waits for a running session, and one whose window is over waits no more.
        let due = due.filter(|_| inner.state.session.is_none());
        let mut begins = false;
        let assigned = due.as_ref().and_then(|(_, _, task)| task.clone());
        match (due, &mut inner.pending) {
            (
                Some((id, end, _)),
                Some(start::Pending { start: Start::Scheduled { schedule_id, end: known, .. }, .. }),
            ) => {
                (*schedule_id, *known) = (id, end);
            }
            (Some((schedule_id, end, _)), _) => {
                inner.wait_for(Start::Scheduled { schedule_id, end, task: None });
                begins = true;
            }
            (None, Some(start::Pending { start: Start::Scheduled { .. }, .. })) => inner.pending = None,
            (None, _) => {}
        }
        if let Some(title) = assigned {
            inner.assign(title, now);
        }
        inner.advance(now);
        let covers = inner.cover(now);
        let session_id = inner.state.session.as_ref().map(|session| session.id.clone());
        inner
            .state
            .overrides
            .retain(|granted| granted.expires_at > now && Some(&granted.session_id) == session_id.as_ref());
        inner.cache.flush();
        let limits_changed = inner.track(now_ms(), std::time::Instant::now());
        if inner.browsers.time_passed(std::time::Instant::now()) {
            self.changes.send_modify(|count| *count += 1);
        }
        let after = summary(inner);
        if before != after {
            if before.0.as_ref().map(|session| &session.id) != session_id.as_ref() {
                inner.blocked.clear();
                inner.desktop.forget();
            }
            self.commit(inner, true);
            if begins && inner.gate_state() != GateState::Checking {
                self.attention.send_modify(|count| *count += 1);
            }
        } else if covers {
            self.announce(inner, true);
            self.attention.send_modify(|count| *count += 1);
        } else if inner.unsaved.is_some_and(|time| time <= now) {
            self.save(inner);
            self.announce(inner, limits_changed);
        } else if limits_changed {
            self.announce(inner, true);
        }
    }

    /// A session lasts as long as the user chose, also if the clock is set back meanwhile.
    /// Setting it forward cannot be told apart from sleep, which counts.
    fn follow_the_clock(&self, inner: &mut Inner, now: Millis) {
        let back = inner.last_tick.map_or(0, |last| last - now);
        inner.last_tick = Some(now);
        if back < 2000 {
            return;
        }
        if let Some(session) = inner.state.session.as_mut().filter(|session| session.schedule_id.is_none()) {
            session.started_at -= back;
            session.ends_at = session.ends_at.map(|end| end - back);
        }
        for granted in &mut inner.state.overrides {
            granted.created_at -= back;
            granted.expires_at -= back;
        }
    }

    // ----- User interface -----

    pub fn snapshot(&self) -> Snapshot {
        let inner = self.lock();
        let now = now_ms();
        let state = &inner.state;
        Snapshot {
            version: env!("CARGO_PKG_VERSION"),
            build: option_env!("GITHUB_SHA").and_then(|commit| commit.get(..7)),
            platform: std::env::consts::OS,
            now,
            onboarded: state.onboarded,
            setup: state.setup.clone(),
            model_test: inner.model_test(),
            notice: inner.notice.clone(),
            tasks: shown_tasks(&state.tasks),
            session: state.session.clone(),
            gate: inner.gate(),
            checking_task: inner.declared.is_some(),
            can_quit: inner.can_quit(),
            verdict: inner.verdict.clone(),
            news: inner.news.clone(),
            locked: inner.locked(),
            problem: self.problem(&inner),
            limits: inner.limit_statuses(),
            desktop_supported: inner.desktop.supported,
            title_access: inner.desktop.title_access,
            restriction: inner.restriction.clone(),
            application_check: inner.desktop.outcome.clone(),
            schedules: state.schedules.clone(),
            next_schedule: state
                .schedules
                .iter()
                .filter_map(|schedule| schedule::next_start(schedule, now, &chrono::Local))
                .min(),
            overrides: state.overrides.clone(),
            blocked: inner.blocked.iter().map(|entry| entry.page.clone()).collect(),
            settings: state.settings.clone(),
            ai: self.manager.status(),
            memory: self.manager.memory(),
            gpus: inner.hardware.iter().flat_map(|report| &report.devices).map(Device::describe).collect(),
            runtime_memory: self.manager.runtime_memory(),
            models: self.catalog(&state.settings, inner.hardware.as_ref()),
            download: self.library.progress(),
            cached_decisions: inner.cache.len(),
            browser_connections: inner.browsers.count(),
            incognito_access: inner.browsers.private_access(),
            browsers: inner.browser_statuses(now, std::time::Instant::now()),
            extension_id: crate::registration::EXTENSION_ID,
            runtime_release: crate::inference::llama::PINNED_RELEASE,
        }
    }

    /// Success means that the change is on disk. After an error nothing changed, unless the
    /// message says otherwise.
    pub fn apply(&self, action: UiAction) -> Result<(), String> {
        let mut inner = self.lock();
        match action {
            UiAction::Typing {} => {
                inner.more_time(now_ms());
                return Ok(());
            }
            UiAction::CancelDispute {} => {
                self.manager.cancel(UI_CONTEXT);
                return Ok(());
            }
            UiAction::CancelTask {} => {
                self.cancel_task(&mut inner);
                return Ok(());
            }
            _ => {}
        }
        let before = inner.state.clone();
        let waiting = inner.pending.clone();
        let starts = matches!(action, UiAction::StartSession { .. } | UiAction::DeclareTask { .. });
        let result = match self.change(&mut inner, action) {
            Ok(change) => {
                let result = self.settle(&mut inner, before, change);
                if starts && result.is_err() {
                    inner.pending = waiting;
                    (inner.declared, inner.candidate) = (None, None);
                }
                result
            }
            Err(message) => {
                inner.state = before;
                if starts {
                    inner.pending = waiting;
                }
                Err(message)
            }
        };
        drop(inner);
        self.tick_at(now_ms());
        result
    }

    /// Adds the websites that the extension used to block by itself, and applies the blocklist
    /// at all times, as that switch did.
    pub fn take_over_blocking(&self) -> Result<(), EngineError> {
        let missing: Vec<_> = {
            let inner = self.lock();
            let listed = &inner.state.settings.strict_list;
            Settings::default().strict_list.into_iter().filter(|site| !listed.contains(site)).collect()
        };
        for pattern in missing {
            self.apply(UiAction::AddSite { list: SiteList::Strict, pattern, always: true })
                .map_err(EngineError::Invalid)?;
        }
        for pattern in Settings::default().strict_list {
            self.apply(UiAction::SetAlways { list: SiteList::Strict, pattern, always: true })
                .map_err(EngineError::Invalid)?;
        }
        Ok(())
    }

    fn change(&self, inner: &mut Inner, action: UiAction) -> Result<Change, String> {
        let now = now_ms();
        let tasks = inner.state.active_tasks();
        let erase = matches!(
            action,
            UiAction::RemoveTask { .. }
                | UiAction::RemoveSchedule { .. }
                | UiAction::RemoveSite { .. }
                | UiAction::RemoveOverride { .. }
                | UiAction::RemoveException { .. }
                | UiAction::RemoveFinishedTasks {}
                | UiAction::RemoveAllTasks {}
                | UiAction::RemoveAllDecisions {}
                | UiAction::RemoveLimit { .. }
        );
        let waiting = inner.pending.clone();
        if inner.locked() {
            inner.refuse_weakening(&action)?;
        }
        let reassess = match action {
            UiAction::Typing {} | UiAction::CancelTask {} | UiAction::CancelDispute {} => false, // Already done, they change nothing on disk.
            UiAction::DeclareTask { title, minutes } => inner.declare(&title, minutes, now)?,
            UiAction::FinishTask {} => {
                if inner.state.session.is_none() {
                    return Err("No focus session is running.".into());
                }
                inner.end_session(now);
                true
            }
            UiAction::RemoveAllTasks {} => {
                let busy = inner.state.session.is_some() || inner.pending.is_some();
                inner.state.tasks.retain(|task| busy && task.is_current());
                !busy && !tasks.is_empty()
            }
            UiAction::AddTask { title } => {
                let title = task_title(&title)?;
                // A task from the history is used again instead of being listed twice.
                let known = |task: &&mut Task| task.title.to_lowercase() == title.to_lowercase();
                if let Some(task) = inner.state.tasks.iter_mut().find(known) {
                    if task.is_current() {
                        return Err("This task is already in the list.".into());
                    }
                    (task.active, task.done, task.created_at) = (true, false, now);
                    if task.title != title {
                        // Only upper and lower case differ, so it stays the same task.
                        (task.title, task.check) = (title, TaskCheck::Unchecked);
                    }
                    inner.state.tasks.sort_by_key(|task| task.created_at);
                } else if inner.state.tasks.len() >= MAX_TASKS {
                    return Err("Remove finished tasks before adding more.".into());
                } else {
                    inner.state.tasks.push(Task::new(new_id(), title, now));
                }
                true
            }
            UiAction::UpdateTask { id, title, active, done, summary } => {
                let title = title.map(|title| task_title(&title)).transpose()?;
                let before = inner.state.active_tasks();
                let task = inner.state.tasks.iter_mut().find(|task| task.id == id).ok_or("This task was removed.")?;
                if let Some(title) = title.filter(|title| *title != task.title) {
                    if title.to_lowercase() != task.title.to_lowercase() {
                        // What was allowed for the old task says nothing about the new one.
                        task.exceptions.clear();
                    }
                    task.title = title;
                    task.check = TaskCheck::Unchecked;
                }
                if let Some(summary) = summary {
                    task.summary = clean_text(&summary, MAX_SUMMARY_CHARS);
                }
                task.done = done.unwrap_or(task.done);
                task.active = active.unwrap_or(task.active) && !task.done;
                before != inner.state.active_tasks()
            }
            UiAction::RemoveTask { id } => {
                let before = inner.state.active_tasks();
                inner.state.tasks.retain(|task| task.id != id);
                before != inner.state.active_tasks()
            }
            UiAction::ConfirmTask { id } => {
                let task = inner.state.tasks.iter_mut().find(|task| task.id == id).ok_or("This task was removed.")?;
                task.check = TaskCheck::Confirmed;
                if !task.is_current() && (inner.state.session.is_some() || inner.pending.is_some()) {
                    for other in &mut inner.state.tasks {
                        other.active = other.id == id;
                        other.done &= other.id != id;
                    }
                }
                inner.declared = Some(id);
                true
            }
            UiAction::RemoveFinishedTasks {} => {
                inner.state.tasks.retain(|task| !task.done);
                false
            }
            UiAction::StartSession { minutes } => {
                if !(1..=1440).contains(&minutes) {
                    return Err("A session can last from 1 minute to 24 hours.".into());
                }
                if inner.state.session.is_some() {
                    return Err("A focus session is already running.".into());
                }
                if inner.schedule_waits() {
                    return Err("A scheduled session is waiting for your task. Declare it or skip the session.".into());
                }
                if tasks.is_empty() {
                    return Err("Declare the task you want to work on first.".into());
                }
                inner.wait_for(Start::Manual { minutes });
                true
            }
            UiAction::ExtendSession { minutes } => {
                if !(1..=1440).contains(&minutes) {
                    return Err("A session can be extended by up to 24 hours.".into());
                }
                let session = inner.state.session.as_mut().ok_or("No focus session is running.")?;
                if session.schedule_id.is_some() {
                    return Err("Change the schedule to extend this session.".into());
                }
                let end = session.ends_at.as_mut().ok_or("This session has no end.")?;
                *end += Millis::from(minutes) * MINUTE;
                false
            }
            UiAction::StopSession {} => {
                let manual = matches!(&inner.pending, Some(start::Pending { start: Start::Manual { .. }, .. }));
                let waited = inner.pending.take().is_some();
                if inner.state.session.is_none() && !waited {
                    return Err("No focus session is running.".into());
                }
                if inner.state.session.is_some() {
                    inner.end_session(now);
                    inner.task_ended = None;
                }
                if manual {
                    return Ok(Change { reassess: true, erase: false }); // It had not begun.
                }
                let state = &mut inner.state;
                for schedule in &state.schedules {
                    // Otherwise a schedule would start the session again at once.
                    if let Some((_, until)) = schedule::current_window(schedule, now, &chrono::Local) {
                        state.dismissed.push(Dismissed { schedule_id: schedule.id.clone(), until });
                    }
                }
                state.overrides.clear();
                inner.blocked.clear();
                true
            }
            UiAction::SaveSchedule { schedule } => {
                let schedule = clean_schedule(schedule)?;
                let state = &mut inner.state;
                state.dismissed.retain(|dismissed| dismissed.schedule_id != schedule.id);
                if schedule.id.is_empty() {
                    if state.schedules.len() >= MAX_SCHEDULES {
                        return Err("Remove a schedule before adding more.".into());
                    }
                    state.schedules.push(Schedule { id: new_id(), ..schedule });
                } else {
                    let existing = state
                        .schedules
                        .iter_mut()
                        .find(|existing| existing.id == schedule.id)
                        .ok_or("This schedule was removed.")?;
                    *existing = schedule;
                }
                false
            }
            UiAction::RemoveSchedule { id } => {
                inner.state.schedules.retain(|schedule| schedule.id != id);
                false
            }
            UiAction::SaveLimit { limit } => {
                inner.save_limit(limit)?;
                true
            }
            UiAction::RemoveLimit { id } => {
                inner.state.limits.retain(|limit| limit.id != id);
                true
            }
            UiAction::DismissRestriction {} => {
                inner.restriction = None;
                false
            }
            UiAction::AddSite { list, pattern, always } => {
                let pattern = match list {
                    SiteList::BlockedApps => activity::normalize_app(&pattern)?,
                    _ => rules::normalize_pattern(&pattern)?,
                };
                if list == SiteList::BlockedApps && activity::app_kind(&pattern) == activity::AppKind::Essential {
                    return Err(format!("{pattern} belongs to the system or to Eclipse and stays usable."));
                }
                let settings = &mut inner.state.settings;
                if let (true, Some(entries)) = (always, always_list(settings, list)) {
                    entries.retain(|entry| *entry != pattern);
                    entries.push(pattern.clone());
                    entries.sort();
                }
                let entries = site_list(settings, list);
                if entries.contains(&pattern) {
                    return Err(format!("{pattern} is already in this list."));
                }
                if entries.len() >= MAX_LIST_ENTRIES {
                    return Err("This list is full.".into());
                }
                entries.push(pattern);
                entries.sort();
                true
            }
            UiAction::RemoveSite { list, pattern } => {
                let settings = &mut inner.state.settings;
                site_list(settings, list).retain(|entry| *entry != pattern);
                if let Some(entries) = always_list(settings, list) {
                    entries.retain(|entry| *entry != pattern);
                }
                true
            }
            UiAction::SetAlways { list, pattern, always } => {
                let settings = &mut inner.state.settings;
                if !site_list(settings, list).contains(&pattern) {
                    return Err("This entry was removed.".into());
                }
                let entries = always_list(settings, list).ok_or("This list has no such choice.")?;
                entries.retain(|entry| *entry != pattern);
                if always {
                    entries.push(pattern);
                    entries.sort();
                }
                true
            }
            UiAction::UpdateSettings { patch } => {
                let settings = patched(&inner.state.settings, patch)?;
                let same = same_decisions(&inner.state.settings, &settings);
                if inner.locked() {
                    refuse_locked_settings(&inner.state.settings, &settings)?;
                }
                inner.state.settings = settings;
                !same
            }
            UiAction::ResetSettings {} => {
                inner.state.settings.reset();
                inner.retry += 1;
                true
            }
            UiAction::ResetAdvanced {} => {
                inner.state.settings.reset_advanced();
                inner.retry += 1;
                false
            }
            UiAction::AddExtensionId { id } => {
                let id = id.trim().to_string();
                if !crate::registration::valid_extension_id(&id) {
                    return Err("An extension ID has 32 letters from a to p.".into());
                }
                let ids = &mut inner.state.settings.extra_extension_ids;
                if ids.len() >= 10 {
                    return Err("Remove an extension ID before adding more.".into());
                }
                if !ids.contains(&id) {
                    ids.push(id);
                }
                false
            }
            UiAction::RemoveExtensionId { id } => {
                inner.state.settings.extra_extension_ids.retain(|other| *other != id);
                false
            }
            UiAction::RemoveOverride { id } => {
                inner.state.overrides.retain(|granted| granted.id != id);
                true
            }
            UiAction::KeepOverride { id, task } => {
                let kept = inner.state.overrides.iter().find(|granted| granted.id == id);
                let kept = kept.filter(|granted| granted.expires_at > now).ok_or("This is no longer allowed.")?.clone();
                if kept.provisional {
                    return Err("AI has not checked this, so it can only be allowed for a short time.".into());
                }
                if kept.private {
                    return Err("Eclipse does not save anything about private websites.".into());
                }
                let task = inner.state.tasks.iter_mut().find(|other| other.id == task && other.is_current());
                let task = task.ok_or("Choose a task that you are working on.")?;
                task.exceptions.retain(|known| known.page_key != kept.page_key);
                if task.exceptions.len() >= MAX_EXCEPTIONS {
                    return Err("Remove an exception of this task before adding more.".into());
                }
                let Override { page_key, host, .. } = kept;
                task.exceptions.push(Exception { id: new_id(), page_key, host, created_at: now });
                false
            }
            UiAction::RemoveException { id } => {
                for task in &mut inner.state.tasks {
                    task.exceptions.retain(|kept| kept.id != id);
                }
                true
            }
            UiAction::SetUpBrowser { id } => {
                self.set_up_browser(inner, &id, now)?;
                false
            }
            UiAction::CheckHardware {} => {
                self.look_for_hardware.notify_one();
                false
            }
            UiAction::DownloadModel { key } => {
                self.change_library(inner, LibraryAction::Download(key))?;
                false
            }
            UiAction::StopDownload {} => {
                self.library.stop();
                false
            }
            UiAction::UseModel { key } => {
                self.change_library(inner, LibraryAction::Use(key))?;
                true
            }
            UiAction::DeleteModel { key } => {
                self.change_library(inner, LibraryAction::Remove(key))?;
                false
            }
            UiAction::ClearModel {} => {
                inner.state.settings.model.model_path = None;
                false
            }
            UiAction::ClearRuntime {} => {
                inner.state.settings.model.runtime_path = None;
                false
            }
            UiAction::RetryAi {} => {
                inner.retry += 1;
                false
            }
            UiAction::ClearCache {} => {
                inner
                    .cache
                    .clear()
                    .map_err(|_| "Eclipse could not delete the saved decisions. Nothing was deleted.")?;
                true
            }
            UiAction::RemoveAllDecisions {} => {
                inner
                    .cache
                    .clear()
                    .map_err(|_| "Eclipse could not delete the saved decisions. Nothing was deleted.")?;
                inner.state.overrides.clear();
                for task in &mut inner.state.tasks {
                    task.exceptions.clear();
                }
                true
            }
            UiAction::DismissNotice {} => {
                inner.notice = None;
                false
            }
            UiAction::FinishOnboarding { consent } => {
                inner.state.onboarded = consent;
                if consent && inner.state.setup.step == SetupStep::Welcome {
                    inner.state.setup.step = SetupStep::Browser;
                }
                inner.state.settings.set_consent(consent);
                if consent {
                    inner.state.settings.ai_enabled = true;
                }
                true
            }
            UiAction::SetupAt { .. }
            | UiAction::Learn { .. }
            | UiAction::PostponeSetup {}
            | UiAction::FinishSetup {}
            | UiAction::TestModel {} => {
                self.change_setup(inner, action)?;
                false
            }
        };
        // Also after a change of the context window. Fewer tasks are always possible.
        let active = inner.state.active_tasks();
        if active.len() > tasks.len() || active != tasks || !erase {
            let model = &inner.state.settings.model;
            if let Err(message) = check_tasks(&active, model.context_tokens, model.max_output_tokens) {
                inner.pending = waiting;
                return Err(message);
            }
        }
        let advanced = inner.advance(now);
        Ok(Change { reassess: reassess || advanced, erase })
    }

    /// Paths come from a native file dialog, never from the web view.
    pub fn set_model_path(&self, path: &Path) -> Result<(), String> {
        crate::inference::gguf::inspect(path)?;
        let mut inner = self.lock();
        if inner.locked() && inner.state.settings.model.model_path.is_some() {
            return Err(LOCKED.into());
        }
        let before = inner.state.clone();
        inner.state.settings.model.model_path = Some(path.to_string_lossy().into_owned());
        inner.retry += 1;
        self.settle(&mut inner, before, Change { reassess: true, ..Default::default() })
    }

    pub fn set_runtime_path(&self, path: &Path) -> Result<(), String> {
        crate::inference::llama::validate_runtime(path)?;
        let mut inner = self.lock();
        if inner.locked() {
            return Err(LOCKED.into());
        }
        let before = inner.state.clone();
        inner.state.settings.model.runtime_path = Some(path.to_string_lossy().into_owned());
        inner.retry += 1;
        self.settle(&mut inner, before, Change::default())
    }

    /// For messages that are not essential. Shown only if the user wants them.
    pub fn tell_news(&self, text: &str) {
        self.lock().tell_news(text);
        self.changes.send_modify(|count| *count += 1);
    }

    /// What keeps Eclipse from checking anything, in words for the status of the chatbar.
    fn problem(&self, inner: &Inner) -> Option<String> {
        let status = self.manager.status();
        let text = match status.phase {
            AiPhase::Failed => "The AI model could not be started.",
            AiPhase::Suspended => "AI is paused to free memory.",
            AiPhase::NoModel => "No usable AI model is selected.",
            AiPhase::NoRuntime => "The llama.cpp runtime is missing.",
            _ if !inner.state.settings.ai_enabled => "AI assessment is off.",
            _ => return None,
        };
        Some(text.into())
    }

    pub fn set_notice(&self, notice: String) {
        self.lock().notice = Some(notice);
        self.changes.send_modify(|count| *count += 1);
    }

    /// Whether an ordinary request may quit Eclipse. The session can always be ended or skipped.
    pub fn can_quit(&self) -> bool {
        self.lock().can_quit()
    }

    /// Tells the browser to stop enforcing and ends the AI runtime. A running session
    /// stays saved and continues if Eclipse starts again before its end.
    pub async fn close(&self) {
        {
            let mut inner = self.lock();
            inner.track(now_ms(), std::time::Instant::now());
            let _ = inner.usage.save();
            inner.closing = true;
            inner.pending = None;
            inner.revision += 1;
            inner.cache.flush();
            self.publish(&inner);
        }
        self.manager.shutdown().await;
    }
}

fn build_policy(inner: &Inner, manager: &InferenceManager) -> Policy {
    let settings = &inner.state.settings;
    let session = inner.state.session.as_ref().filter(|_| !inner.closing);
    let strict = inner.blocked_sites();
    let limits = inner.state.limits.iter().filter(|_| !inner.closing);
    let limits = limits.filter(|limit| limit.enabled && limit.kind == LimitKind::Website).map(|limit| PolicyLimit {
        id: limit.id.clone(),
        pattern: limit.target.clone(),
        used_up: inner.is_used_up(limit),
    });
    let status = manager.status();
    Policy {
        revision: inner.revision,
        session_active: session.is_some(),
        session_ends_at: session.and_then(|session| session.ends_at),
        // Without a session, only the entries that always apply are left.
        strict_always: !strict.is_empty() && !inner.in_focus(),
        strict: strict.to_vec(),
        gate: inner.gate_covers(),
        limits: limits.collect(),
        has_tasks: !inner.state.active_tasks().is_empty(),
        ai: PolicyAi { phase: status.phase, message: status.message },
        display: inner.page_display(),
        excerpt_chars: settings.excerpt_chars,
        timeout_ms: settings.assessment_timeout_seconds * 1000,
    }
}

fn parse_page(page: &PageRef) -> Result<PageAddress, EngineError> {
    rules::parse_address(&page.url).ok_or_else(|| EngineError::Invalid("The page address is not supported.".into()))
}

fn context(inner: &Inner) -> Context {
    let state = &inner.state;
    let mut tasks = state.valid_tasks();
    tasks.sort();
    let parts: Vec<&str> = tasks.iter().map(String::as_str).collect();
    Context {
        session_id: state.session.as_ref().filter(|_| !inner.closing).map(|session| session.id.clone()),
        tasks_key: keyed_digest(&state.install_key, &parts),
        tasks,
    }
}

/// The digests are of no use to the windows.
fn shown_tasks(tasks: &[Task]) -> Vec<Task> {
    let mut tasks = tasks.to_vec();
    for kept in tasks.iter_mut().flat_map(|task| &mut task.exceptions) {
        kept.page_key.clear();
    }
    tasks
}

/// The registered private websites: the built-in list and the entries of earlier versions.
fn is_private(settings: &Settings, address: &PageAddress) -> bool {
    rules::is_private(&settings.privacy_list, settings.builtin_privacy, address)
}

/// What stands for every page of a private website, so that neither a path nor the digest of the
/// full address is kept. Ordinary pages of the same host have other keys.
fn private_page(install_key: &str, address: &PageAddress) -> PageRef {
    let name = rules::visible_address(address);
    let url = if name == address.url { name.to_string() } else { format!("https://{name}/") };
    PageRef { page_key: keyed_digest(install_key, &["private website", name]), url }
}

fn override_key(install_key: &str, page_key: &str) -> String {
    keyed_digest(install_key, &["override", page_key])
}

impl Inner {
    fn has_override(&self, page: &PageRef, context: &Context) -> bool {
        let page_key = override_key(&self.state.install_key, &page.page_key);
        let now = now_ms();
        // Kept for a task that is current and valid in this session. Other tasks do not count.
        let current = self.state.tasks.iter().filter(|task| task.is_current() && task.is_valid());
        if context.session_id.is_some()
            && current.flat_map(|task| &task.exceptions).any(|kept| kept.page_key == page_key)
        {
            return true;
        }
        self.state.overrides.iter().any(|granted| {
            granted.page_key == page_key
                && granted.tasks_key == context.tasks_key
                && Some(&granted.session_id) == context.session_id.as_ref()
                && granted.expires_at > now
        })
    }
}

/// An accepted explanation is a decision of the AI, so Incognito pages do not use it.
fn rule_for(inner: &Inner, context: &Context, page: &PageRef, address: &PageAddress, incognito: bool) -> RuleMatch {
    let settings = &inner.state.settings;
    let private = is_private(settings, address);
    let allowed = |page| !incognito && inner.has_override(page, context);
    let input = RuleInput {
        active: inner.focused(),
        strict: inner.blocked_sites(),
        limited: &inner.used_up(LimitKind::Website),
        whitelist: &settings.whitelist,
        // Private websites in Incognito windows are not assessed at all, and while a scheduled
        // session waits for a task there is nothing to compare them with.
        exempt: private && (incognito || inner.gate_covers()),
        has_override: match private {
            true => allowed(&private_page(&inner.state.install_key, address)),
            false => allowed(page),
        },
    };
    rules::evaluate(&input, address)
}

/// Returns `None` if the page needs an assessment.
fn apply_rules(
    inner: &Inner,
    context: &Context,
    page: &PageRef,
    address: &PageAddress,
    incognito: bool,
) -> Option<Decision> {
    let (action, source, message) = match rule_for(inner, context, page, address, incognito) {
        RuleMatch::Inactive => (Action::Allow, Source::Inactive, "No focus session is active."),
        RuleMatch::Strict => (Action::Block, Source::Strict, "This website is on your blocklist."),
        RuleMatch::Limit => (Action::Block, Source::Limit, "Your time for this website is used up for today."),
        RuleMatch::Privacy => (Action::Allow, Source::Privacy, "This page is private and was not read."),
        RuleMatch::Whitelist => (Action::Allow, Source::Whitelist, "This website is on your whitelist."),
        RuleMatch::Override => (Action::Allow, Source::Override, "Your explanation for this page was accepted."),
        RuleMatch::None if inner.gate_covers() => (Action::Block, Source::Gate, inner.gate_message()),
        RuleMatch::None => return None,
    };
    Some(plain(inner, action, source, message))
}

fn plain(inner: &Inner, action: Action, source: Source, message: &str) -> Decision {
    Decision { action, source, label: None, message: message.into(), assessment_id: None, revision: inner.revision }
}

/// The mapping from classification to action. PRODUCTIVE is always allowed.
fn blocks(settings: &Settings, subject: Subject, label: Label) -> bool {
    match label {
        Label::Productive => false,
        // Eclipse itself chose not to read a private website. That is no reason to block it.
        Label::Neutral => settings.block_neutral && subject != Subject::PrivateSite,
        Label::Unproductive => true,
    }
}

/// The decision, and what a dispute needs if it blocks. Changes nothing.
fn judged(
    inner: &Inner,
    page: &PageRef,
    input: ClassificationInput,
    context: &Context,
    label: Label,
    source: Source,
) -> (Decision, Option<Blocked>) {
    let blocked = blocks(&inner.state.settings, input.subject, label);
    let message = match label {
        Label::Productive => "This page fits your tasks.",
        Label::Neutral if blocked => "Uncertain: Eclipse could not tell how this page helps with your task.",
        Label::Neutral => "Uncertain: Eclipse could not tell what this page is about, so it is allowed.",
        Label::Unproductive => "This page does not seem to help with your current tasks.",
    };
    let action = if blocked { Action::Block } else { Action::Allow };
    let mut decision = plain(inner, action, source, message);
    decision.label = Some(label);
    let mut entry = None;
    let named = desktop::app_of(page).is_some() || input.subject == Subject::PrivateSite;
    if let (true, Some(session_id)) = (blocked, &context.session_id) {
        let assessment_id = new_id();
        entry = Some(Blocked {
            page: BlockedPage {
                assessment_id: assessment_id.clone(),
                title: input.page.title.clone(),
                host: input.host.clone(),
                address: if named { input.host.clone() } else { page.url.clone() },
                application: desktop::app_of(page).is_some(),
                label,
                blocked_at: now_ms(),
                resolved: false,
            },
            page_ref: page.clone(),
            input,
            session_id: session_id.clone(),
            tasks_key: context.tasks_key.clone(),
        });
        decision.assessment_id = Some(assessment_id);
    }
    (decision, entry)
}

fn decide(
    inner: &mut Inner,
    page: &PageRef,
    input: ClassificationInput,
    context: &Context,
    label: Label,
    source: Source,
) -> Decision {
    let (decision, entry) = judged(inner, page, input, context, label, source);
    if let Some(entry) = entry {
        // One entry per page: a repeated visit replaces the older one.
        inner.blocked.retain(|entry| entry.page_ref != *page);
        inner.blocked.push_front(entry);
        inner.blocked.truncate(MAX_BLOCKED_PAGES);
    }
    decision
}

/// Strict rules cannot be disputed, and old decisions do not apply to a new situation.
fn check_disputable(inner: &Inner, blocked: &Blocked) -> Result<(), EngineError> {
    let context = context(inner);
    let settings = &inner.state.settings;
    if let Some(app) = desktop::app_of(&blocked.page_ref) {
        if !settings.ai_enabled || !settings.application_monitoring {
            return Err(EngineError::Invalid("Applications are not checked any more.".into()));
        }
        if inner.app_is_ruled_out(app, &context) {
            return Err(EngineError::Invalid(
                "One of your own rules blocks this application. Change it in the settings.".into(),
            ));
        }
    } else {
        if !settings.ai_enabled || !settings.page_reading_consent {
            return Err(EngineError::Invalid("Page checks are turned off now. Reload the page.".into()));
        }
        let address = parse_page(&blocked.page_ref)?;
        match rule_for(inner, &context, &blocked.page_ref, &address, blocked.input.incognito) {
            RuleMatch::Strict => {
                return Err(EngineError::Invalid(
                    "This website is on your blocklist. Change the blocklist in the settings to allow it.".into(),
                ))
            }
            RuleMatch::Limit => {
                return Err(EngineError::Invalid(
                    "Your time for this website is used up. Change the limit in the settings to allow it.".into(),
                ))
            }
            _ => {}
        }
    }
    if context.session_id.as_ref() != Some(&blocked.session_id) || context.tasks_key != blocked.tasks_key {
        return Err(EngineError::Invalid("Your session or tasks have changed. Reload the page.".into()));
    }
    Ok(())
}

/// Earlier versions compared pages with some of the tasks only. The rest stays in the list.
fn set_aside_excess_tasks(inner: &mut Inner) {
    let (context, output) = (inner.state.settings.model.context_tokens, inner.state.settings.model.max_output_tokens);
    let mut count = 0;
    while check_tasks(&inner.state.active_tasks(), context, output).is_err() {
        let Some(task) = inner.state.tasks.iter_mut().rev().find(|task| task.active && !task.done) else { break };
        task.active = false;
        count += 1;
    }
    if count > 0 {
        inner.notice = Some(format!(
            "Eclipse cannot compare pages with all of your current tasks at once. {count} of them were set aside. You can \
             choose the current ones in the task list."
        ));
    }
}

fn clean_content(content: &PageContent, excerpt_chars: usize) -> PageContent {
    PageContent {
        title: clean_text(&content.title, 200),
        description: content.description.as_deref().map(|text| clean_text(text, 500)).filter(|text| !text.is_empty()),
        headings: content.headings.iter().map(|text| clean_text(text, 200)).filter(|text| !text.is_empty()).collect(),
        search_query: content.search_query.as_deref().map(|text| clean_text(text, 500)),
        excerpt: clean_text(&content.excerpt, excerpt_chars),
    }
}

fn clean_schedule(mut schedule: Schedule) -> Result<Schedule, String> {
    schedule.name = clean_text(&schedule.name, 60);
    if schedule.name.is_empty() {
        schedule.name = "Focus session".into();
    }
    schedule.days.sort_unstable();
    schedule.days.dedup();
    if schedule.days.is_empty() || schedule.days.iter().any(|day| *day > 6) {
        return Err("Choose at least one day.".into());
    }
    if !(1..=1435).contains(&schedule.start_minute) {
        return Err("A schedule can start between 0:01 and 23:55.".into());
    }
    if !(5..=1439).contains(&schedule.end_minute) {
        return Err("A schedule can end between 0:05 and 23:59.".into());
    }
    if schedule.start_minute == schedule.end_minute {
        return Err("Choose different start and end times.".into());
    }
    schedule.task = schedule.task.as_deref().map(start::task_title).transpose()?;
    Ok(schedule)
}

fn site_list(settings: &mut Settings, list: SiteList) -> &mut Vec<String> {
    match list {
        SiteList::Strict => &mut settings.strict_list,
        SiteList::Whitelist => &mut settings.whitelist,
        SiteList::Privacy => &mut settings.privacy_list,
        SiteList::BlockedApps => &mut settings.strict_apps,
    }
}

/// The entries that are blocked without a session too.
fn always_list(settings: &mut Settings, list: SiteList) -> Option<&mut Vec<String>> {
    match list {
        SiteList::Strict => Some(&mut settings.always_sites),
        SiteList::BlockedApps => Some(&mut settings.always_apps),
        _ => None,
    }
}

const LOCKED: &str = "This cannot be changed during a focus session.";
const ASSIGNED: &str =
    "This task was set with the schedule and stays until the session ends. You can end the session at any time.";

/// Whether both lead to the same decisions, so that nothing has to be checked again.
fn same_decisions(old: &Settings, new: &Settings) -> bool {
    let plain = |settings: &Settings| {
        let fresh = Settings::default();
        Settings {
            appearance: fresh.appearance,
            always_show_chatbar: fresh.always_show_chatbar,
            session_indicator: fresh.session_indicator,
            notifications: fresh.notifications,
            timer_with_task: fresh.timer_with_task,
            check_updates: fresh.check_updates,
            default_session_minutes: fresh.default_session_minutes,
            keep_model_loaded: fresh.keep_model_loaded,
            resources: fresh.resources,
            ..settings.clone()
        }
    };
    plain(old) == plain(new)
}

/// What would let a running session check less.
fn refuse_locked_settings(old: &Settings, new: &Settings) -> Result<(), String> {
    let locked = |settings: &Settings| {
        let model = &settings.model;
        (
            settings.assessment_timeout_seconds,
            (model.backend, model.gpu_layers, model.threads, model.context_tokens, model.load_timeout_seconds),
            settings.resources.cooldown_seconds,
        )
    };
    if locked(old) == locked(new) {
        Ok(())
    } else {
        Err(LOCKED.into())
    }
}

impl Inner {
    /// The entries of the blocklist that apply now.
    fn blocked_sites(&self) -> &[String] {
        match (self.closing, self.in_focus()) {
            (true, _) => &[],
            (_, true) => &self.state.settings.strict_list,
            _ => &self.state.settings.always_sites,
        }
    }

    fn blocked_apps(&self) -> &[String] {
        match (self.closing, self.in_focus()) {
            (true, _) => &[],
            (_, true) => &self.state.settings.strict_apps,
            _ => &self.state.settings.always_apps,
        }
    }

    fn refuse_weakening(&self, action: &UiAction) -> Result<(), String> {
        let active = self.state.session.as_ref().and_then(|session| session.schedule_id.as_deref());
        let refused = match action {
            UiAction::ResetSettings {}
            | UiAction::ResetAdvanced {}
            | UiAction::ClearModel {}
            | UiAction::ClearRuntime {}
            | UiAction::RemoveSite { list: SiteList::Strict | SiteList::BlockedApps, .. }
            | UiAction::SetAlways { always: false, .. } => true,
            UiAction::UseModel { .. } => self.state.settings.model.model_path.is_some(),
            UiAction::SaveSchedule { schedule } => active == Some(schedule.id.as_str()),
            UiAction::RemoveSchedule { id } => active == Some(id.as_str()),
            _ => false,
        };
        let assigned = self.state.session.as_ref().and_then(|session| session.assigned_task.as_ref());
        let changes_task = assigned.is_some_and(|assigned| match action {
            UiAction::DeclareTask { .. } | UiAction::AddTask { .. } | UiAction::FinishTask {} => true,
            // The name for the session indicator stays free, and so do tasks that are not in use.
            UiAction::UpdateTask { id, title, active, done, .. } => {
                *active == Some(true) || (id == assigned && (title.is_some() || active.is_some() || done.is_some()))
            }
            UiAction::RemoveTask { id } => id == assigned,
            UiAction::ConfirmTask { id } => id != assigned,
            _ => false,
        });
        if changes_task {
            Err(ASSIGNED.into())
        } else if refused {
            Err(LOCKED.into())
        } else {
            Ok(())
        }
    }

    fn tell_news(&mut self, text: &str) {
        if self.state.settings.notifications {
            self.number += 1;
            self.news = Some(News { number: self.number, text: text.into() });
        }
    }
}

/// Merges a partial settings object. Unknown and protected fields are refused.
fn patched(settings: &Settings, patch: Value) -> Result<Settings, String> {
    const PROTECTED: &[&str] = &[
        "strictList",
        "whitelist",
        "privacyList",
        "strictApps",
        "alwaysSites",
        "alwaysApps",
        "extraExtensionIds",
        "modelPath",
        "runtimePath",
    ];
    fn merge(target: &mut Value, patch: Value) -> Result<(), String> {
        let (Some(target), Value::Object(patch)) = (target.as_object_mut(), patch) else {
            return Err("The settings are invalid.".into());
        };
        for (key, value) in patch {
            let slot = target
                .get_mut(&key)
                .filter(|_| !PROTECTED.contains(&key.as_str()))
                .ok_or("This setting cannot be changed here.")?;
            if slot.is_object() {
                merge(slot, value)?;
            } else {
                *slot = value;
            }
        }
        Ok(())
    }
    let mut value = serde_json::to_value(settings).map_err(|_| "The settings are invalid.")?;
    merge(&mut value, patch)?;
    let mut settings: Settings = serde_json::from_value(value).map_err(|_| "The value is not valid.")?;
    settings.clamp();
    Ok(settings)
}
