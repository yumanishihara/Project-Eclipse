//! Decisions about the application in the foreground.
//!
//! The same tasks, rules, cache, model and disputes apply as for websites. What differs is
//! what is known: the name of the program and, if the user allowed it, the window title.
//! Without a session only the name is read, for browsers without their extension, for the entries
//! that are always blocked and for limits.

use super::*;
use crate::activity::{app_kind, app_name, stable_title, AppKind, Cooldown, Desktop, Foreground};
use crate::browsers;
use crate::inference::Subject;
use crate::ui::{ApplicationCheck, Restriction};
use crate::util::sha256_hex;
use std::time::Instant;

/// A window must be in use this long before it is judged. Switching through windows is not use.
const SETTLE: Duration = Duration::from_secs(2);
/// A program whose title never stays the same for that long is judged by its name after this time.
const RESTLESS: Duration = Duration::from_secs(10);
/// After a failed check the same window is not tried again for this long, and after each further
/// failure for twice as long, up to the second value.
const RETRY: Duration = Duration::from_secs(30);
const MAX_RETRY: Duration = Duration::from_secs(600);
/// How long the user can read that an application was not checked.
const NOTE_TIME: Duration = Duration::from_secs(6);
/// The same reason is given again for the same application only after this time.
const REPEAT_NOTE: Duration = Duration::from_secs(600);
/// Without a new look the last one says nothing about now.
const LOOK_LIFETIME: Duration = Duration::from_secs(4);
/// So often in a row may an application stay in front although it was minimized before the user
/// learns that this does not work.
const PATIENCE: u32 = 2;
const LOOK_INTERVAL: Duration = Duration::from_secs(1);
const CONTEXT: &str = "desktop";
/// Marks a [`PageRef`] that stands for an application.
const SCHEME: &str = "app:";

#[derive(Default)]
pub(super) struct DesktopState {
    /// The platform can provide the foreground window.
    pub supported: bool,
    /// The system lets Eclipse read window titles.
    pub title_access: bool,
    current: Option<InUse>,
    cooldown: Cooldown,
    /// Checked without a result: the key, when, and how often.
    failed: Option<(String, Instant, u32)>,
    asking: Option<Asking>,
    /// Why the application in use was not checked, and until when that is shown.
    note: Option<(String, Instant)>,
    /// What was explained last, for which application, and when.
    explained: Option<(String, String, Instant)>,
    /// Why the last application stays open, for the window of Eclipse. Only that one is kept.
    pub outcome: Option<ApplicationCheck>,
}

/// The check that runs now.
struct Asking {
    key: String,
    ticket: String,
    name: String,
}

/// For the small window next to the application in use. It follows the check itself: it exists
/// only while the model works on this application, or shortly after a check without a result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Indicator {
    pub text: String,
    /// False if the application was not checked.
    pub checking: bool,
    /// The window of the application, to choose the screen. Only the platform understands it.
    #[serde(skip)]
    pub window: isize,
}

/// Ends the message about the check of a page, also if the request was dropped.
pub(super) struct PageCheck<'a> {
    engine: &'a Engine,
    key: String,
}

impl Drop for PageCheck<'_> {
    fn drop(&mut self) {
        let mut inner = self.engine.lock();
        inner.page_checks.retain(|(key, _)| *key != self.key);
        self.engine.show_indicator(&inner, Instant::now());
    }
}

struct InUse {
    app: String,
    name: String,
    title: Option<String>,
    window: isize,
    /// When this title appeared.
    since: Instant,
    /// Since when no title lasted.
    unsteady: Instant,
    seen: Instant,
    /// How often it was minimized without leaving the foreground.
    resisted: u32,
}

/// What the caller has to do after a look at the foreground window.
#[derive(Default)]
pub struct Look {
    pub minimize: bool,
    /// All windows of the program, not only this one.
    all: bool,
    question: Option<Box<Question>>,
}

struct Question {
    page: PageRef,
    input: ClassificationInput,
    key: String,
    ticket: String,
    context: Context,
    revision: u64,
    timeout: Duration,
}

enum AppRule {
    Allow,
    Block(Source, String),
    Assess,
    /// There is no task to compare it with.
    NoTask,
}

impl InUse {
    fn is_steady(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) >= SETTLE
    }
}

impl DesktopState {
    pub fn in_use(&self, now: Instant) -> Option<&str> {
        let current = self.current.as_ref()?;
        (now.saturating_duration_since(current.seen) < LOOK_LIFETIME).then_some(current.app.as_str())
    }

    pub fn forget(&mut self) {
        *self = Self { supported: self.supported, title_access: self.title_access, ..Default::default() };
    }
}

fn app_ref(app: &str) -> PageRef {
    let url = format!("{SCHEME}{app}");
    PageRef { page_key: sha256_hex(url.as_bytes()), url }
}

pub(super) fn app_of(page: &PageRef) -> Option<&str> {
    page.url.strip_prefix(SCHEME)
}

impl Inner {
    /// Whether the foreground application has to be known at all.
    fn looks(&self) -> bool {
        let settings = &self.state.settings;
        settings.application_monitoring
            && !self.closing
            && (self.focused()
                || self.state.onboarded
                || !settings.always_apps.is_empty()
                || self.state.limits.iter().any(|limit| limit.enabled && limit.kind == LimitKind::Application))
    }

    fn reads_title(&self, app: &str) -> bool {
        let settings = &self.state.settings;
        settings.window_titles
            && settings.ai_enabled
            && self.state.session.is_some()
            && !self.state.valid_tasks().is_empty()
            && app_kind(app) == AppKind::Ordinary
    }

    /// The order is the same as for websites.
    fn app_rule(&self, app: &str, name: &str, context: &Context, now: Instant) -> AppRule {
        let settings = &self.state.settings;
        let listed = |list: &[String]| list.iter().any(|entry| entry == app);
        let kind = app_kind(app);
        if !settings.application_monitoring || self.closing || kind == AppKind::Essential {
            return AppRule::Allow;
        }
        if listed(self.blocked_apps()) {
            return AppRule::Block(Source::Strict, format!("{name} is on your list of blocked applications."));
        }
        if listed(&self.used_up(LimitKind::Application)) {
            return AppRule::Block(Source::Limit, format!("Your time for {name} is used up for today."));
        }
        if kind == AppKind::Browser {
            return match self.uncovered_browser(app, now) {
                Some(message) => AppRule::Block(Source::Browser, message),
                None => AppRule::Allow,
            };
        }
        if !self.focused() || kind == AppKind::Private {
            return AppRule::Allow;
        }
        if self.gate_covers() {
            return AppRule::Block(Source::Gate, format!("{} {name} opens afterwards.", self.gate_message()));
        }
        if self.has_override(&app_ref(app), context) || context.session_id.is_none() {
            return AppRule::Allow;
        }
        if context.tasks.is_empty() {
            return AppRule::NoTask;
        }
        AppRule::Assess
    }

    /// What the extension shows during a check. Where Eclipse shows the notice itself, a second one
    /// on the page would say the same.
    pub(super) fn page_display(&self) -> AssessingDisplay {
        match self.state.settings.assessing_display {
            AssessingDisplay::Indicator if self.desktop.supported => AssessingDisplay::None,
            display => display,
        }
    }

    pub(super) fn app_is_ruled_out(&self, app: &str, context: &Context) -> bool {
        matches!(self.app_rule(app, app, context, Instant::now()), AppRule::Block(..))
    }
}

impl Engine {
    /// Watches the foreground window as long as something needs it. Never returns.
    pub async fn monitor(self: Arc<Self>, desktop: Arc<dyn Desktop>) {
        {
            let mut inner = self.lock();
            inner.desktop.supported = true;
            inner.desktop.title_access = desktop.title_access();
            self.announce(&mut inner, false); // The extension leaves the notice to Eclipse from now on.
        }
        loop {
            tokio::select! {
                _ = tokio::time::sleep(LOOK_INTERVAL) => {}
                _ = desktop.changed() => {}
            }
            let access = desktop.title_access();
            if std::mem::replace(&mut self.lock().desktop.title_access, access) != access {
                self.changes.send_modify(|count| *count += 1);
            }
            let mut look = self.look(&*desktop, Instant::now());
            if let Some(question) = look.question.take() {
                let engine = self.clone();
                tokio::spawn(async move { engine.ask(*question).await });
            }
        }
    }

    /// One look at the foreground window, including the reaction to it.
    pub fn look(&self, desktop: &dyn Desktop, now: Instant) -> Look {
        let mut inner = self.lock();
        let look = self.look_at(&mut inner, desktop, now);
        self.show_indicator(&inner, now);
        look
    }

    /// What the platform shows next to the application in use.
    pub fn indicator(&self) -> watch::Receiver<Option<Indicator>> {
        self.indicator.subscribe()
    }

    pub(super) fn show_indicator(&self, inner: &Inner, now: Instant) {
        let state = &inner.desktop;
        let window = state.current.as_ref().map_or(0, |current| current.window);
        // The user decides whether a check is visible. A page can be covered instead, an application
        // cannot. That something was not checked is always said.
        let display = inner.state.settings.assessing_display;
        let asking = state.asking.as_ref().filter(|_| state.current.is_some() && display != AssessingDisplay::None);
        let asking = asking.map(|asking| &asking.name);
        let page = inner.page_checks.last().filter(|_| display == AssessingDisplay::Indicator).map(|(_, page)| page);
        let (text, checking) = match (asking.or(page), &state.note) {
            (Some(name), _) => (Some(format!("Evaluating {name}…")), true),
            (None, Some((text, until))) if now < *until => (Some(text.clone()), false),
            _ => (None, false),
        };
        let shown = text.map(|text| Indicator { text, checking, window });
        self.indicator.send_if_modified(|current| {
            let changed = *current != shown;
            *current = shown;
            changed
        });
    }

    fn look_at(&self, inner: &mut Inner, desktop: &dyn Desktop, now: Instant) -> Look {
        inner.desktop.supported = true;
        if !inner.looks() {
            if inner.desktop.current.is_some() {
                self.manager.cancel(CONTEXT);
                inner.desktop.forget();
            }
            return Look::default();
        }
        let Some((front, app)) = desktop.foreground().and_then(|front| front.app().map(|app| (front, app))) else {
            // The time until now still belongs to the application used before.
            self.track_now(inner, now);
            self.manager.cancel(CONTEXT);
            (inner.desktop.current, inner.desktop.asking, inner.desktop.note) = (None, None, None);
            return Look::default();
        };
        let Foreground { program, name, window, process, system, .. } = front;
        let name = app_name(&app, name.as_deref());
        let title = (!system && inner.reads_title(&app))
            .then(|| desktop.title(window))
            .flatten()
            .map(|title| stable_title(&title));
        self.track_now(inner, now);
        let known = inner.desktop.current.as_ref().filter(|known| known.app == app);
        let same = known.is_some_and(|known| known.title == title);
        let since = known.filter(|_| same).map_or(now, |known| known.since);
        // A new title begins an unsteady time, unless the one before it did not last either.
        let unsteady = known.filter(|known| same || !known.is_steady(now)).map_or(now, |known| known.unsteady);
        let resisted = known.map_or(0, |known| known.resisted);
        let current =
            InUse { app: app.clone(), name: name.clone(), title, window, since, unsteady, seen: now, resisted };
        let (steady, restless) = (current.is_steady(now), now.saturating_duration_since(unsteady) >= RESTLESS);
        if !same && !restless {
            self.manager.cancel(CONTEXT);
            (inner.desktop.asking, inner.desktop.note) = (None, None);
        }
        // Without its title, a restless window is the same question at every look.
        let title = current.title.clone().filter(|_| steady);
        inner.desktop.current = Some(current);
        let context = context(inner);
        inner.observe_browser(&app, process, now);
        let rule = if system { AppRule::Allow } else { inner.app_rule(&app, &name, &context, now) };
        let look = match rule {
            AppRule::Allow => return Look::default(),
            AppRule::Block(source, message) => self.restrict(inner, &app, source, message, None, now),
            AppRule::Assess | AppRule::NoTask if !steady && !restless => {
                return Look::default();
            }
            AppRule::NoTask => {
                if inner.state.settings.ai_enabled {
                    let reason = self.fallback_reason(inner, None);
                    self.explain(inner, &app, &name, reason, now);
                }
                return Look::default();
            }
            AppRule::Assess => self.judge(inner, &app, (program, name), title, context, now),
        };
        if let (true, Some(current)) = (look.minimize, inner.desktop.current.as_mut()) {
            current.resisted += 1;
        }
        match (look.minimize, look.all) {
            (true, true) => desktop.minimize_all(window),
            (true, false) => desktop.minimize(window),
            _ => {}
        }
        look
    }

    fn track_now(&self, inner: &mut Inner, now: Instant) {
        if inner.track(now_ms(), now) {
            self.announce(inner, true);
        }
    }

    /// Uses a known decision or prepares the question for the model.
    fn judge(
        &self,
        inner: &mut Inner,
        app: &str,
        (program, name): (String, String),
        title: Option<String>,
        context: Context,
        now: Instant,
    ) -> Look {
        let status = self.manager.status();
        let (true, Some(model)) = (inner.state.settings.ai_enabled, status.model) else { return Look::default() };
        let title = title.unwrap_or_default();
        let key = keyed_digest(
            &inner.state.install_key,
            &[
                SCHEME,
                app,
                &name,
                &title,
                context.session_id.as_deref().unwrap_or_default(),
                &context.tasks_key,
                &model.fingerprint,
                PROMPT_VERSION,
                POLICY_VERSION,
            ],
        );
        let page = app_ref(app);
        let input = ClassificationInput {
            subject: Subject::Application,
            tasks: context.tasks.clone(),
            url: page.url.clone(),
            host: name.clone(),
            program,
            page: PageContent { title, ..Default::default() },
            explanation: None,
            incognito: false,
        };
        if let Some(label) = inner.cache.get(&key, now_ms()) {
            if !blocks(&inner.state.settings, input.subject, label) {
                self.stays_open(inner, app, &name, label, now);
                return Look::default();
            }
            let known = inner.blocked.iter().find(|entry| entry.page_ref == page && !entry.page.resolved);
            let id = known.map(|entry| entry.page.assessment_id.clone());
            let id = id.or_else(|| decide(inner, &page, input, &context, label, Source::Cache).assessment_id);
            let message = match label {
                Label::Neutral => format!("Uncertain: Eclipse could not tell how {name} helps with your task."),
                _ => format!("{name} does not seem to help with your current tasks."),
            };
            return self.restrict(inner, app, Source::Ai, message, id, now);
        }
        if !self.manager.is_ready() {
            // While the model is loading, the check follows by itself.
            if matches!(status.phase, AiPhase::Failed | AiPhase::Suspended | AiPhase::NoModel | AiPhase::NoRuntime) {
                let reason = self.fallback_reason(inner, None);
                self.explain(inner, app, &name, reason, now);
            }
            return Look::default();
        }
        let waits = |(failed, time, count): &(String, Instant, u32)| {
            let pause = MAX_RETRY.min(RETRY * 2u32.saturating_pow(count.saturating_sub(1)));
            *failed == key && now.saturating_duration_since(*time) < pause
        };
        if inner.desktop.asking.as_ref().is_some_and(|asking| asking.key == key)
            || inner.desktop.failed.as_ref().is_some_and(waits)
        {
            return Look::default();
        }
        let ticket = new_id();
        inner.desktop.asking = Some(Asking { key: key.clone(), ticket: ticket.clone(), name });
        inner.desktop.note = None;
        let timeout = Duration::from_secs(inner.state.settings.assessment_timeout_seconds.into());
        let question = Question { page, input, key, ticket, context, revision: inner.revision, timeout };
        Look { question: Some(Box::new(question)), ..Default::default() }
    }

    /// Says why the application stays open without a check, but not again and again.
    fn explain(&self, inner: &mut Inner, app: &str, name: &str, reason: &str, now: Instant) {
        let text = format!("{name} was not checked. {reason}");
        self.tell(inner, app, reason, text.clone(), now);
        self.set_outcome(inner, name, text);
    }

    /// The answer of the model leaves it open. An unclear one must not look like a fitting one.
    fn stays_open(&self, inner: &mut Inner, app: &str, name: &str, label: Label, now: Instant) {
        if label != Label::Neutral {
            return self.set_outcome(inner, name, format!("{name} fits your tasks."));
        }
        let text = format!("Uncertain: Eclipse could not tell how {name} helps with your task, so it stays open.");
        self.tell(inner, app, "unclear", text.clone(), now);
        self.set_outcome(inner, name, text);
    }

    fn set_outcome(&self, inner: &mut Inner, name: &str, text: String) {
        let outcome = Some(ApplicationCheck { name: name.into(), text });
        if inner.desktop.outcome != outcome {
            inner.desktop.outcome = outcome;
            self.changes.send_modify(|count| *count += 1);
        }
    }

    /// Shows a text next to the application for a moment.
    fn tell(&self, inner: &mut Inner, app: &str, reason: &str, text: String, now: Instant) {
        let repeated = inner.desktop.explained.as_ref().is_some_and(|(known, last, time)| {
            known == app && last == reason && now.saturating_duration_since(*time) < REPEAT_NOTE
        });
        if !repeated {
            inner.desktop.explained = Some((app.into(), reason.into(), now));
            inner.desktop.note = Some((text, now + NOTE_TIME));
        }
    }

    /// Shows that a page is checked, until the result is dropped.
    pub(super) fn show_page_check(&self, context: &str, page: &str) -> PageCheck<'_> {
        let number = new_id();
        let mut inner = self.lock();
        inner.page_checks.retain(|(other, _)| other.split(' ').next() != Some(context));
        let key = format!("{context} {number}");
        inner.page_checks.push((key.clone(), page.into()));
        self.show_indicator(&inner, Instant::now());
        PageCheck { engine: self, key }
    }

    /// Says why a page stays open without a check, as for applications.
    pub(super) fn tell_about_page(&self, inner: &mut Inner, page: &str, error: Option<InferenceError>) {
        let now = Instant::now();
        let reason = self.fallback_reason(inner, error);
        self.tell(inner, page, reason, format!("{page} was not checked. {reason}"), now);
        self.show_indicator(inner, now);
    }

    /// The answer is used by the next look, if the window is still the same.
    async fn ask(&self, question: Question) {
        let Question { page, input, key, ticket, context, revision, timeout } = question;
        let result = self.manager.classify(CONTEXT, &input, timeout).await;
        let mut inner = self.lock();
        let now = Instant::now();
        let current = inner.desktop.asking.as_ref().is_some_and(|asking| asking.ticket == ticket);
        if current {
            inner.desktop.asking = None;
        }
        match result {
            Ok(label) if inner.revision == revision => {
                inner.desktop.failed = None;
                let lifetime = Millis::from(inner.state.settings.cache_hours.max(1)) * 60 * MINUTE;
                inner.cache.put(key, label, now_ms(), lifetime);
                if blocks(&inner.state.settings, input.subject, label) {
                    decide(&mut inner, &page, input, &context, label, Source::Ai);
                } else if let (true, Some(app)) = (current, app_of(&page)) {
                    self.stays_open(&mut inner, app, &input.host, label, now);
                }
                self.changes.send_modify(|count| *count += 1);
            }
            Ok(_) | Err(InferenceError::Cancelled) => {}
            Err(error) => {
                let earlier = inner.desktop.failed.as_ref().filter(|(failed, ..)| *failed == key);
                let count = earlier.map_or(1, |(.., count)| count + 1);
                inner.desktop.failed = Some((key, now, count));
                if let (true, Some(app)) = (current, app_of(&page)) {
                    let reason = self.fallback_reason(&inner, Some(error));
                    self.explain(&mut inner, app, &input.host, reason, now);
                }
            }
        }
        self.show_indicator(&inner, now);
    }

    /// For tests: a look and, if necessary, the question that follows from it.
    #[cfg(any(test, feature = "mock-provider"))]
    pub async fn look_and_ask(&self, desktop: &dyn Desktop, now: Instant) -> bool {
        let mut look = self.look(desktop, now);
        if let Some(question) = look.question.take() {
            self.ask(*question).await;
        }
        look.minimize
    }

    /// Minimizes and explains, but not too often.
    fn restrict(
        &self,
        inner: &mut Inner,
        app: &str,
        source: Source,
        mut message: String,
        assessment_id: Option<String>,
        now: Instant,
    ) -> Look {
        let Some(reaction) = inner.desktop.cooldown.act(app, now) else { return Look::default() };
        if inner.desktop.current.as_ref().is_some_and(|current| current.resisted >= PATIENCE) {
            message +=
                " It did not react when Eclipse minimized it, so it may stay in front. Please minimize it yourself.";
            if !inner.desktop.title_access {
                message += " Allowing Eclipse under Accessibility in System Settings can help.";
            }
        }
        let browser = (source == Source::Browser).then(|| browsers::by_program(app)).flatten();
        let name = browser.map_or_else(
            || inner.desktop.current.as_ref().map_or(app, |known| known.name.as_str()).into(),
            |browser| browser.name.into(),
        );
        let browser = browser.map(|browser| browser.id);
        inner.desktop.outcome = None;
        let restriction = Restriction { name, source, message, assessment_id, browser };
        if reaction.notify || inner.restriction.as_ref() != Some(&restriction) {
            inner.restriction = Some(restriction);
            self.changes.send_modify(|count| *count += 1);
        }
        if reaction.notify {
            self.attention.send_modify(|count| *count += 1);
        }
        Look { minimize: true, all: browser.is_some(), question: None }
    }
}
