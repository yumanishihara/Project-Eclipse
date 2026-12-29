//! The Decision Engine: the only component that decides whether a page is allowed.
//!
//! It combines the deterministic rules in [`crate::rules`] with the cache and the
//! classifier. A classifier only reports a label; [`Engine`] maps labels to actions.
//! Applying an action is the job of the enforcement side: `ipc` sends decisions and
//! policy changes to the browser, and the extension carries them out.

use crate::cache::{DecisionCache, POLICY_VERSION};
use crate::inference::manager::{AiPhase, InferenceManager};
use crate::inference::prompt::{check_tasks, PROMPT_VERSION};
use crate::inference::{ClassificationInput, InferenceError, PageContent};
use crate::model::*;
use crate::protocol::PageRef;
use crate::rules::{self, PageAddress, RuleInput, RuleMatch};
use crate::schedule;
use crate::store::Store;
use crate::ui::{BlockedPage, SiteList, Snapshot, UiAction};
use crate::util::{clean_text, keyed_digest, new_id, now_ms, Millis};
use serde::Serialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::watch;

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
    pub has_tasks: bool,
    pub ai: PolicyAi,
    pub display: AssessingDisplay,
    pub excerpt_chars: u32,
    pub timeout_ms: u32,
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
    connections: usize,
    /// Set while Eclipse exits: nothing is enforced any more.
    closing: bool,
    /// The file is older than the state in memory. The time of the next attempt.
    unsaved: Option<Millis>,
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
}

/// The current situation, shared by all decisions made under one lock.
struct Context {
    session_id: Option<String>,
    tasks: Vec<String>,
    tasks_key: String,
}

enum Prepared {
    Done(Decision),
    Ask { input: Box<ClassificationInput>, key: String, context: Context, revision: u64, timeout: Duration },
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
            connections: 0,
            closing: false,
            unsaved: None,
        };
        set_aside_excess_tasks(&mut inner);
        let policy = watch::Sender::new(build_policy(&inner, &manager));
        let engine =
            Arc::new(Self { store, manager, inner: Mutex::new(inner), policy, changes: watch::Sender::new(0) });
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
            demand.enabled = settings.ai_enabled && settings.page_reading_consent && !inner.closing;
            demand.wanted = state.session.is_some() && !state.active_tasks().is_empty();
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
    }

    /// Publishes a change. `reassess` makes the browser check its pages again, and nobody
    /// waits for answers about the old situation any more.
    fn announce(&self, inner: &mut Inner, reassess: bool) {
        if reassess {
            inner.revision += 1;
            self.manager.cancel_prefix("");
        }
        // What the AI found out during a session has no use afterwards.
        if inner.state.session.is_none() {
            inner.cache.forget();
            inner.blocked.clear();
        }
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
            inner.blocked.clear(); // Contains page titles and texts.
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
        if let Some(decision) = apply_rules(&inner, &context, page, &address) {
            return Ok(Preflight::Decided { decision });
        }
        let settings = &inner.state.settings;
        let possible = settings.ai_enabled && settings.page_reading_consent && !context.tasks.is_empty();
        // Without a ready model only a stored decision can help.
        if possible && (self.manager.is_ready() || !inner.cache.is_empty()) {
            return Ok(Preflight::Assess { revision: inner.revision });
        }
        Ok(Preflight::Decided { decision: self.fallback(&inner, None) })
    }

    pub async fn assess(
        &self,
        request_context: &str,
        page: &PageRef,
        content: &PageContent,
    ) -> Result<Decision, EngineError> {
        let (input, key, context, revision, timeout) = match self.prepare(page, content)? {
            Prepared::Done(decision) => return Ok(decision),
            Prepared::Ask { input, key, context, revision, timeout } => (*input, key, context, revision, timeout),
        };
        let result = self.manager.classify(request_context, &input, timeout).await;
        let mut inner = self.lock();
        if let Ok(label) = result {
            // The key describes the old situation completely, so storing is always correct.
            let lifetime = Millis::from(inner.state.settings.cache_hours) * 60 * MINUTE;
            inner.cache.put(key, label, now_ms(), lifetime);
        }
        if inner.revision != revision || result == Err(InferenceError::Cancelled) {
            return Err(EngineError::Superseded);
        }
        Ok(match result {
            Ok(label) => {
                let decision = decide(&mut inner, page, input, &context, label, Source::Ai);
                self.changes.send_modify(|count| *count += 1);
                decision
            }
            Err(error) => self.fallback(&inner, Some(error)),
        })
    }

    fn prepare(&self, page: &PageRef, content: &PageContent) -> Result<Prepared, EngineError> {
        let address = parse_page(page)?;
        let mut inner = self.lock();
        let context = context(&inner);
        if let Some(decision) = apply_rules(&inner, &context, page, &address) {
            return Ok(Prepared::Done(decision));
        }
        let settings = &inner.state.settings;
        let model = self.manager.status().model;
        let (true, false, Some(model)) =
            (settings.ai_enabled && settings.page_reading_consent, context.tasks.is_empty(), model)
        else {
            return Ok(Prepared::Done(self.fallback(&inner, None)));
        };
        let content = clean_content(content, settings.excerpt_chars as usize);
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
            tasks: context.tasks.clone(),
            url: address.url,
            host: address.host,
            page: content,
            explanation: None,
        };
        if let Some(label) = inner.cache.get(&key, now_ms()) {
            let decision = decide(&mut inner, page, input, &context, label, Source::Cache);
            self.changes.send_modify(|count| *count += 1);
            return Ok(Prepared::Done(decision));
        }
        if !self.manager.is_ready() {
            return Ok(Prepared::Done(self.fallback(&inner, None)));
        }
        Ok(Prepared::Ask { input: Box::new(input), key, context, revision: inner.revision, timeout })
    }

    /// Traditional blocking: the strict rules were already checked, so the page is allowed.
    fn fallback(&self, inner: &Inner, error: Option<InferenceError>) -> Decision {
        let settings = &inner.state.settings;
        let message = match error {
            Some(InferenceError::Timeout) => "The assessment took too long. Only your blocklist applies.",
            Some(InferenceError::Busy) => "Too many pages are being assessed. Only your blocklist applies.",
            Some(InferenceError::InvalidOutput) => "The model gave no valid answer. Only your blocklist applies.",
            Some(_) => "The assessment failed. Only your blocklist applies.",
            None if !settings.ai_enabled => "AI assessment is off. Only your blocklist applies.",
            None if !settings.page_reading_consent => "Page reading is not allowed. Only your blocklist applies.",
            None if inner.state.active_tasks().is_empty() => "No current task is set. Only your blocklist applies.",
            None => match self.manager.status().phase {
                AiPhase::Loading => "The AI model is loading. Only your blocklist applies.",
                AiPhase::Suspended => "AI is paused to free memory. Only your blocklist applies.",
                _ => "AI is not available. Only your blocklist applies.",
            },
        };
        plain(inner, Action::Allow, Source::Fallback, message)
    }

    pub async fn dispute(
        &self,
        request_context: &str,
        assessment_id: &str,
        explanation: &str,
    ) -> Result<DisputeResult, EngineError> {
        let explanation = clean_text(explanation, MAX_EXPLANATION_CHARS);
        if explanation.chars().count() < 3 {
            return Err(EngineError::Invalid("Please explain how the page helps with your task.".into()));
        }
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
            Ok(label) if blocks(&inner.state.settings, label) => {
                return Ok(DisputeResult {
                    outcome: DisputeOutcome::Rejected,
                    message: "Eclipse still sees no connection to your tasks. You can explain it differently, \
                              change your tasks or end the session."
                        .into(),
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
        let granted = Override {
            id: new_id(),
            host: entry.page.host.clone(),
            tasks_key: entry.tasks_key.clone(),
            session_id: entry.session_id.clone(),
            page_key: page.page_key,
            created_at: now,
            expires_at,
            provisional: outcome == DisputeOutcome::Provisional,
        };
        // Only the digest of the address is stored.
        let page_key = override_key(&inner.state.install_key, &granted.page_key);
        inner.state.overrides.retain(|other| other.page_key != page_key);
        inner.state.overrides.push(Override { page_key, ..granted });
        // A tab learns the result from the answer. After a dispute in the desktop window,
        // the tabs have to ask again.
        self.commit(&mut inner, request_context == UI_CONTEXT);
        let minutes = ((expires_at - now) / MINUTE).max(1);
        Ok(DisputeResult {
            message: match outcome {
                DisputeOutcome::Accepted => {
                    format!("Accepted. This page is allowed for {minutes} minutes while your tasks stay the same.")
                }
                _ => format!("AI is not available to check this, so the page is allowed for {minutes} minutes."),
            },
            outcome,
            expires_at: Some(expires_at),
            revision: inner.revision,
        })
    }

    // ----- Time -----

    /// Ends and starts sessions and removes expired overrides.
    pub fn tick_at(&self, now: Millis) {
        let zone = chrono::Local;
        let mut inner = self.lock();
        let before = (inner.state.session.clone(), inner.state.overrides.len(), inner.state.dismissed.len());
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
            if session.ends_at.is_some_and(|end| end <= now) {
                state.session = None;
            }
        }
        state.dismissed.retain(|dismissed| dismissed.until > now);
        if state.session.is_none() && !inner.closing {
            let state = &mut inner.state;
            let due = state.schedules.iter().find_map(|schedule| {
                let (_, end) = schedule::current_window(schedule, now, &zone)?;
                let dismissed = state.dismissed.iter().any(|dismissed| dismissed.schedule_id == schedule.id);
                (!dismissed).then(|| (schedule.id.clone(), end))
            });
            if let Some((schedule_id, end)) = due {
                state.session =
                    Some(Session { id: new_id(), started_at: now, ends_at: Some(end), schedule_id: Some(schedule_id) });
            }
        }
        let session_id = inner.state.session.as_ref().map(|session| session.id.clone());
        inner
            .state
            .overrides
            .retain(|granted| granted.expires_at > now && Some(&granted.session_id) == session_id.as_ref());
        inner.cache.flush();
        let after = (inner.state.session.clone(), inner.state.overrides.len(), inner.state.dismissed.len());
        if before != after {
            if before.0.as_ref().map(|session| &session.id) != session_id.as_ref() {
                inner.blocked.clear();
            }
            self.commit(&mut inner, true);
        } else if inner.unsaved.is_some_and(|time| time <= now) {
            self.save(&mut inner);
            self.publish(&inner);
        }
    }

    // ----- User interface -----

    pub fn snapshot(&self) -> Snapshot {
        let inner = self.lock();
        let now = now_ms();
        let state = &inner.state;
        Snapshot {
            version: env!("CARGO_PKG_VERSION"),
            now,
            onboarded: state.onboarded,
            notice: inner.notice.clone(),
            tasks: state.tasks.clone(),
            session: state.session.clone(),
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
            runtime_memory: self.manager.runtime_memory(),
            cached_decisions: inner.cache.len(),
            browser_connections: inner.connections,
            extension_id: crate::registration::EXTENSION_ID,
            runtime_release: crate::inference::llama::PINNED_RELEASE,
        }
    }

    /// Success means that the change is on disk. After an error nothing changed, unless the
    /// message says otherwise.
    pub fn apply(&self, action: UiAction) -> Result<(), String> {
        let mut inner = self.lock();
        let before = inner.state.clone();
        let result = match self.change(&mut inner, action) {
            Ok(change) => self.settle(&mut inner, before, change),
            Err(message) => {
                inner.state = before;
                Err(message)
            }
        };
        drop(inner);
        self.tick_at(now_ms());
        result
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
        );
        let reassess = match action {
            UiAction::AddTask { title } => {
                let title = task_title(&title)?;
                if inner.state.tasks.len() >= MAX_TASKS {
                    return Err("Remove finished tasks before adding more.".into());
                }
                inner.state.tasks.push(Task { id: new_id(), title, active: true, done: false, created_at: now });
                true
            }
            UiAction::UpdateTask { id, title, active, done } => {
                let title = title.map(|title| task_title(&title)).transpose()?;
                let before = inner.state.active_tasks();
                let task = inner.state.tasks.iter_mut().find(|task| task.id == id).ok_or("This task was removed.")?;
                if let Some(title) = title {
                    task.title = title;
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
            UiAction::StartSession { minutes } => {
                if minutes.is_some_and(|minutes| !(1..=1440).contains(&minutes)) {
                    return Err("A session can last from 1 minute to 24 hours.".into());
                }
                if inner.state.session.is_some() {
                    return Err("A focus session is already running.".into());
                }
                inner.state.session = Some(Session {
                    id: new_id(),
                    started_at: now,
                    ends_at: minutes.map(|minutes| now + Millis::from(minutes) * MINUTE),
                    schedule_id: None,
                });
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
                if inner.state.session.take().is_none() {
                    return Err("No focus session is running.".into());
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
            UiAction::AddSite { list, pattern } => {
                let pattern = rules::normalize_pattern(&pattern)?;
                let entries = site_list(&mut inner.state.settings, list);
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
                site_list(&mut inner.state.settings, list).retain(|entry| *entry != pattern);
                true
            }
            UiAction::UpdateSettings { patch } => {
                let settings = patched(&inner.state.settings, patch)?;
                inner.state.settings = settings;
                true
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
            UiAction::DismissNotice {} => {
                inner.notice = None;
                false
            }
            UiAction::FinishOnboarding { consent } => {
                inner.state.onboarded = true;
                inner.state.settings.page_reading_consent = consent;
                true
            }
        };
        // Also after a change of the context window. Fewer tasks are always possible.
        let active = inner.state.active_tasks();
        if active.len() > tasks.len() || active != tasks || !erase {
            let model = &inner.state.settings.model;
            check_tasks(&active, model.context_tokens, model.max_output_tokens)?;
        }
        Ok(Change { reassess, erase })
    }

    /// Paths come from a native file dialog, never from the web view.
    pub fn set_model_path(&self, path: &Path) -> Result<(), String> {
        crate::inference::gguf::inspect(path)?;
        let mut inner = self.lock();
        let before = inner.state.clone();
        inner.state.settings.model.model_path = Some(path.to_string_lossy().into_owned());
        inner.retry += 1;
        self.settle(&mut inner, before, Change { reassess: true, ..Default::default() })
    }

    pub fn set_runtime_path(&self, path: &Path) -> Result<(), String> {
        crate::inference::llama::validate_runtime(path)?;
        let mut inner = self.lock();
        let before = inner.state.clone();
        inner.state.settings.model.runtime_path = Some(path.to_string_lossy().into_owned());
        inner.retry += 1;
        self.settle(&mut inner, before, Change::default())
    }

    pub fn set_notice(&self, notice: String) {
        self.lock().notice = Some(notice);
        self.changes.send_modify(|count| *count += 1);
    }

    pub fn connection_changed(&self, connected: bool) {
        let mut inner = self.lock();
        inner.connections = if connected { inner.connections + 1 } else { inner.connections.saturating_sub(1) };
        self.changes.send_modify(|count| *count += 1);
    }

    /// Tells the browser to stop enforcing and ends the AI runtime. A running session
    /// stays saved and continues if Eclipse starts again before its end.
    pub async fn close(&self) {
        {
            let mut inner = self.lock();
            inner.closing = true;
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
    let strict_active = !inner.closing && (session.is_some() || settings.strict_outside_sessions);
    let status = manager.status();
    Policy {
        revision: inner.revision,
        session_active: session.is_some(),
        session_ends_at: session.and_then(|session| session.ends_at),
        strict: if strict_active { settings.strict_list.clone() } else { Vec::new() },
        strict_always: strict_active && settings.strict_outside_sessions,
        has_tasks: !inner.state.active_tasks().is_empty(),
        ai: PolicyAi { phase: status.phase, message: status.message },
        display: settings.assessing_display,
        excerpt_chars: settings.excerpt_chars,
        timeout_ms: settings.assessment_timeout_seconds * 1000,
    }
}

fn parse_page(page: &PageRef) -> Result<PageAddress, EngineError> {
    rules::parse_address(&page.url).ok_or_else(|| EngineError::Invalid("The page address is not supported.".into()))
}

fn context(inner: &Inner) -> Context {
    let state = &inner.state;
    let mut tasks = state.active_tasks();
    tasks.sort();
    let parts: Vec<&str> = tasks.iter().map(String::as_str).collect();
    Context {
        session_id: state.session.as_ref().filter(|_| !inner.closing).map(|session| session.id.clone()),
        tasks_key: keyed_digest(&state.install_key, &parts),
        tasks,
    }
}

fn override_key(install_key: &str, page_key: &str) -> String {
    keyed_digest(install_key, &["override", page_key])
}

fn rule_for(inner: &Inner, context: &Context, page: &PageRef, address: &PageAddress) -> RuleMatch {
    let settings = &inner.state.settings;
    let page_key = override_key(&inner.state.install_key, &page.page_key);
    let now = now_ms();
    let has_override = inner.state.overrides.iter().any(|granted| {
        granted.page_key == page_key
            && granted.tasks_key == context.tasks_key
            && Some(&granted.session_id) == context.session_id.as_ref()
            && granted.expires_at > now
    });
    let input = RuleInput {
        session_active: context.session_id.is_some(),
        strict_outside_sessions: settings.strict_outside_sessions && !inner.closing,
        strict: &settings.strict_list,
        whitelist: &settings.whitelist,
        privacy: &settings.privacy_list,
        builtin_privacy: settings.builtin_privacy,
        has_override,
    };
    rules::evaluate(&input, address)
}

/// Returns `None` if the page needs an assessment.
fn apply_rules(inner: &Inner, context: &Context, page: &PageRef, address: &PageAddress) -> Option<Decision> {
    let (action, source, message) = match rule_for(inner, context, page, address) {
        RuleMatch::Inactive => (Action::Allow, Source::Inactive, "No focus session is active."),
        RuleMatch::Strict => (Action::Block, Source::Strict, "This website is on your blocklist."),
        RuleMatch::Privacy => (Action::Allow, Source::Privacy, "This page is private and was not read."),
        RuleMatch::Whitelist => (Action::Allow, Source::Whitelist, "This website is on your whitelist."),
        RuleMatch::Override => (Action::Allow, Source::Override, "Your explanation for this page was accepted."),
        RuleMatch::None => return None,
    };
    Some(plain(inner, action, source, message))
}

fn plain(inner: &Inner, action: Action, source: Source, message: &str) -> Decision {
    Decision { action, source, label: None, message: message.into(), assessment_id: None, revision: inner.revision }
}

/// The mapping from classification to action. PRODUCTIVE is always allowed.
fn blocks(settings: &Settings, label: Label) -> bool {
    match label {
        Label::Productive => false,
        Label::Neutral => settings.block_neutral,
        Label::Unproductive => true,
    }
}

fn decide(
    inner: &mut Inner,
    page: &PageRef,
    input: ClassificationInput,
    context: &Context,
    label: Label,
    source: Source,
) -> Decision {
    let blocked = blocks(&inner.state.settings, label);
    let message = match label {
        Label::Productive => "This page fits your tasks.",
        Label::Neutral if blocked => "Eclipse could not tell how this page helps with your tasks.",
        Label::Neutral => "Eclipse could not tell what this page is about, so it is allowed.",
        Label::Unproductive => "This page does not seem to help with your current tasks.",
    };
    let action = if blocked { Action::Block } else { Action::Allow };
    let mut decision = plain(inner, action, source, message);
    decision.label = Some(label);
    if let (true, Some(session_id)) = (blocked, &context.session_id) {
        let assessment_id = new_id();
        // One entry per page: a repeated visit replaces the older one.
        inner.blocked.retain(|entry| entry.page_ref != *page);
        inner.blocked.push_front(Blocked {
            page: BlockedPage {
                assessment_id: assessment_id.clone(),
                title: input.page.title.clone(),
                host: input.host.clone(),
                label,
                blocked_at: now_ms(),
                resolved: false,
            },
            page_ref: page.clone(),
            input,
            session_id: session_id.clone(),
            tasks_key: context.tasks_key.clone(),
        });
        inner.blocked.truncate(MAX_BLOCKED_PAGES);
        decision.assessment_id = Some(assessment_id);
    }
    decision
}

/// Strict rules cannot be disputed, and old decisions do not apply to a new situation.
fn check_disputable(inner: &Inner, blocked: &Blocked) -> Result<(), EngineError> {
    let context = context(inner);
    let settings = &inner.state.settings;
    if !settings.ai_enabled || !settings.page_reading_consent {
        return Err(EngineError::Invalid("Page checks are turned off now. Reload the page.".into()));
    }
    let address = parse_page(&blocked.page_ref)?;
    if rule_for(inner, &context, &blocked.page_ref, &address) == RuleMatch::Strict {
        return Err(EngineError::Invalid(
            "This website is on your blocklist. Change the blocklist in the settings to allow it.".into(),
        ));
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

fn task_title(raw: &str) -> Result<String, String> {
    let title = clean_text(raw, MAX_TASK_CHARS);
    if title.is_empty() {
        return Err("Describe the task first.".into());
    }
    Ok(title)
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
    if schedule.start_minute >= 1440 || schedule.end_minute >= 1440 || schedule.start_minute == schedule.end_minute {
        return Err("Choose different start and end times.".into());
    }
    Ok(schedule)
}

fn site_list(settings: &mut Settings, list: SiteList) -> &mut Vec<String> {
    match list {
        SiteList::Strict => &mut settings.strict_list,
        SiteList::Whitelist => &mut settings.whitelist,
        SiteList::Privacy => &mut settings.privacy_list,
    }
}

/// Merges a partial settings object. Unknown and protected fields are refused.
fn patched(settings: &Settings, patch: Value) -> Result<Settings, String> {
    const PROTECTED: &[&str] =
        &["strictList", "whitelist", "privacyList", "extraExtensionIds", "modelPath", "runtimePath"];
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
