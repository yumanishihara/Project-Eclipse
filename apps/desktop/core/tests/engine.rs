//! Decision Engine tests with a simulated classifier: titles with "good" are
//! PRODUCTIVE, titles with "bad" are UNPRODUCTIVE, everything else is NEUTRAL, and an
//! explanation with "because" is accepted.

use eclipse_core::activity::MockDesktop;
use eclipse_core::engine::{Action, Decision, DisputeOutcome, EngineError, Preflight, Source};
use eclipse_core::inference::manager::{AiPhase, InferenceManager};
use eclipse_core::inference::mock::{MockFactory, MockMonitor, Script};
use eclipse_core::inference::{PageContent, Subject};
use eclipse_core::model::{BackendMode, Label, Lesson, LimitKind, Schedule, SetupStep, TaskCheck, UsageLimit};
use eclipse_core::protocol::PageRef;
use eclipse_core::ui::{BrowserState, GateState, ModelTest, SiteList, UiAction};
use eclipse_core::util::{now_ms, sha256_hex};
use eclipse_core::Engine;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

struct Fixture {
    engine: Arc<Engine>,
    manager: Arc<InferenceManager>,
    factory: Arc<MockFactory>,
    monitor: Arc<MockMonitor>,
    directory: tempfile::TempDir,
}

fn gguf(directory: &tempfile::TempDir) -> PathBuf {
    let mut data = b"GGUF\x03\x00\x00\x00".to_vec();
    data.extend(0u64.to_le_bytes());
    data.extend(1u64.to_le_bytes());
    data.extend(20u64.to_le_bytes());
    data.extend(b"general.architecture");
    data.extend(8u32.to_le_bytes());
    data.extend(4u64.to_le_bytes());
    data.extend(b"mock");
    let file = directory.path().join("model.gguf");
    std::fs::write(&file, data).unwrap();
    file
}

impl Fixture {
    /// Without tasks, consent or a session.
    fn empty() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let (factory, monitor) = (Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        let manager = Arc::new(InferenceManager::new(factory.clone(), monitor.clone()));
        let engine = Engine::open(directory.path(), manager.clone()).unwrap();
        Self { engine, manager, factory, monitor, directory }
    }

    /// The same data folder in a new process.
    fn restart(self) -> Self {
        let Self { factory, monitor, directory, .. } = self;
        let manager = Arc::new(InferenceManager::new(factory.clone(), monitor.clone()));
        let engine = Engine::open(directory.path(), manager.clone()).unwrap();
        Self { engine, manager, factory, monitor, directory }
    }

    /// With consent to pages only, as in tests without applications, a model, a task and a running session.
    async fn ready() -> Self {
        let fixture = Self::empty();
        fixture.engine.set_model_path(&gguf(&fixture.directory)).unwrap();
        fixture.act(UiAction::FinishOnboarding { consent: true });
        fixture.settings(json!({ "applicationMonitoring": false, "windowTitles": false }));
        fixture.act(UiAction::AddTask { title: "Study biology".into() });
        fixture.start(60).await;
        assert_eq!(fixture.manager.status().phase, AiPhase::Ready);
        fixture
    }

    /// Starts a session and checks its tasks, as the running application does.
    async fn start(&self, minutes: u32) {
        let tasks = self.engine.snapshot().tasks;
        if !tasks.iter().any(|task| task.is_current()) {
            // The tasks of an earlier session ended with it.
            self.act(UiAction::AddTask { title: tasks[0].title.clone() });
        }
        self.act(UiAction::StartSession { minutes });
        self.manager.step().await;
        self.engine.check_tasks().await;
        assert!(self.engine.snapshot().session.is_some());
        self.manager.step().await;
    }

    /// Lets the time pass for which the model stays loaded after a session.
    async fn release(&self) {
        tokio::time::pause();
        self.manager.step().await;
        tokio::time::advance(std::time::Duration::from_secs(31)).await;
        self.manager.step().await;
        tokio::time::resume();
    }

    fn settings(&self, patch: serde_json::Value) {
        self.act(UiAction::UpdateSettings { patch });
    }

    fn act(&self, action: UiAction) {
        self.engine.apply(action).unwrap();
    }

    fn preflight(&self, url: &str) -> Option<Decision> {
        match self.engine.preflight(&page(url)).unwrap() {
            Preflight::Decided { decision } => Some(decision),
            Preflight::Assess { .. } | Preflight::Private { .. } => None,
        }
    }

    async fn assess(&self, url: &str, title: &str) -> Decision {
        self.engine.assess("tab", &page(url), &content(title)).await.unwrap()
    }
}

fn page(url: &str) -> PageRef {
    PageRef { url: url.split(['?', '#']).next().unwrap().into(), page_key: sha256_hex(url.as_bytes()) }
}

fn content(title: &str) -> PageContent {
    PageContent { title: title.into(), ..Default::default() }
}

const URL: &str = "https://example.org/page";

#[tokio::test]
async fn nothing_is_enforced_without_a_session() {
    let fixture = Fixture::ready().await;
    fixture.act(UiAction::StopSession {});
    let decision = fixture.preflight("https://www.youtube.com/").unwrap();
    assert_eq!((decision.action, decision.source), (Action::Allow, Source::Inactive));
    assert!(fixture.engine.policy().borrow().strict.is_empty());
}

#[tokio::test]
async fn classifications_map_to_actions() {
    let fixture = Fixture::ready().await;
    assert!(fixture.preflight(URL).is_none());
    let good = fixture.assess("https://example.org/1", "good").await;
    assert_eq!((good.action, good.label, good.assessment_id), (Action::Allow, Some(Label::Productive), None));
    let neutral = fixture.assess("https://example.org/2", "home").await;
    assert_eq!((neutral.action, neutral.label), (Action::Allow, Some(Label::Neutral)));
    let bad = fixture.assess("https://example.org/3", "bad").await;
    assert_eq!((bad.action, bad.source), (Action::Block, Source::Ai));
    assert!(bad.assessment_id.is_some());
    fixture.act(UiAction::UpdateSettings { patch: json!({ "blockNeutral": true }) });
    assert_eq!(fixture.assess("https://example.org/2", "home").await.action, Action::Block);
}

#[tokio::test]
async fn deterministic_rules_never_ask_the_model() {
    let fixture = Fixture::ready().await;
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "blocked.example".into(), always: false });
    fixture.act(UiAction::AddSite { list: SiteList::Whitelist, pattern: "allowed.example".into(), always: false });
    for (url, action, source) in [
        ("https://a.blocked.example/", Action::Block, Source::Strict),
        ("https://allowed.example/", Action::Allow, Source::Whitelist),
    ] {
        let decision = fixture.preflight(url).unwrap();
        assert_eq!((decision.action, decision.source), (action, source), "{url}");
        // Even if the browser sent content, the rules apply before it is used.
        assert_eq!(fixture.assess(url, "bad").await.source, source);
    }
    assert_eq!(fixture.factory.requests(), 0);
}

#[tokio::test]
async fn the_older_blocking_switch_of_the_extension_moves_to_the_blocklist() {
    let fixture = Fixture::empty();
    fixture.act(UiAction::RemoveSite { list: SiteList::Strict, pattern: "x.com".into() });
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "own.example".into(), always: false });
    assert!(fixture.engine.policy().borrow().strict.is_empty(), "the blocklist applies during sessions only");
    for _ in 0..2 {
        fixture.engine.take_over_blocking().unwrap();
        let policy = fixture.engine.policy().borrow().clone();
        assert_eq!((policy.strict.len(), policy.strict_always, policy.session_active), (5, true, false));
        assert!(policy.strict.contains(&"x.com".to_string()));
    }
}

#[tokio::test]
async fn conflicting_rules_prefer_the_strict_list() {
    let fixture = Fixture::ready().await;
    for list in [SiteList::Strict, SiteList::Whitelist, SiteList::Privacy] {
        fixture.act(UiAction::AddSite { list, pattern: "both.example".into(), always: false });
    }
    assert_eq!(fixture.preflight("https://both.example/").unwrap().source, Source::Strict);
    let remove = UiAction::RemoveSite { list: SiteList::Strict, pattern: "both.example".into() };
    assert!(fixture.engine.apply(remove.clone()).unwrap_err().contains("during a focus session"));
    fixture.act(UiAction::StopSession {});
    fixture.act(remove);
    fixture.start(60).await;
    assert_eq!(fixture.preflight("https://both.example/").unwrap().source, Source::Whitelist);
}

/// What a browser must never send for a private website, and what Eclipse must never use.
fn secret_content() -> PageContent {
    PageContent {
        title: "bad secret title".into(),
        description: Some("secret description".into()),
        headings: vec!["secret heading".into()],
        search_query: Some("secret search".into()),
        excerpt: "secret text".into(),
    }
}

#[tokio::test]
async fn private_websites_are_assessed_by_their_name_alone() {
    let fixture = Fixture::ready().await;
    fixture.act(UiAction::AddSite { list: SiteList::Privacy, pattern: "own.example/inbox".into(), always: false });
    for (url, host, known) in [
        ("https://mail.google.com/mail/secret-folder", "mail.google.com", "mail.google.com"),
        ("https://www.mybank.com/secret-path", "www.mybank.com", "www.mybank.com"),
        ("https://own.example/inbox/secret-7", "own.example", "own.example"),
        // Without a host name, the address is all there is.
        ("http://192.168.0.2:8080/admin", "192.168.0.2", "http://192.168.0.2:8080/admin"),
    ] {
        assert!(matches!(fixture.engine.preflight(&page(url)).unwrap(), Preflight::Private { .. }), "{url}");
        for (label, action) in [("PRODUCTIVE", Action::Allow), ("UNPRODUCTIVE", Action::Block)] {
            fixture.act(UiAction::RemoveAllDecisions {});
            fixture.factory.script(answer(label));
            let decision = fixture.engine.assess("tab", &page(url), &secret_content()).await.unwrap();
            assert_eq!((decision.action, decision.source), (action, Source::Ai), "{url}");
            let input = fixture.factory.last_input().unwrap();
            assert_eq!((input.subject, input.host.as_str(), input.url.as_str()), (Subject::PrivateSite, host, known));
            assert_eq!(input.page, PageContent::default(), "nothing of the page reaches the model");
        }
        let blocked = fixture.engine.snapshot().blocked[0].clone();
        assert_eq!((blocked.address.as_str(), blocked.title.as_str()), (host, ""));
    }
    // Other pages of the same website are ordinary ones.
    assert!(matches!(fixture.engine.preflight(&page("https://own.example/blog")).unwrap(), Preflight::Assess { .. }));
    assert_eq!(fixture.assess("https://own.example/blog", "good").await.action, Action::Allow);
    assert_eq!(fixture.factory.last_input().unwrap().page.title, "good");
}

#[tokio::test]
async fn an_unknown_private_website_is_not_blocked_for_missing_details() {
    let fixture = Fixture::ready().await;
    fixture.settings(json!({ "blockNeutral": true }));
    let decision = fixture.assess("https://mail.google.com/", "").await;
    assert_eq!((decision.action, decision.label), (Action::Allow, Some(Label::Neutral)));
    assert_eq!(fixture.assess(URL, "home").await.action, Action::Block, "ordinary pages follow the setting");
}

#[tokio::test]
async fn decisions_about_private_websites_are_never_saved() {
    let fixture = Fixture::ready().await;
    let (first, second) = ("https://mail.google.com/secret-a", "https://mail.google.com/secret-b");
    fixture.factory.script(answer("UNPRODUCTIVE"));
    fixture.assess(first, "").await;
    let again = fixture.assess(second, "").await;
    assert_eq!(again.source, Source::Cache, "one decision for the whole website");
    let id = again.assessment_id.unwrap();
    assert_eq!(fixture.engine.snapshot().blocked.len(), 1);
    let id = fixture
        .engine
        .snapshot()
        .blocked
        .iter()
        .find(|page| !page.resolved)
        .map_or(id, |page| page.assessment_id.clone());
    let accepted = fixture.engine.dispute("d", &id, "because of secret words").await.unwrap();
    assert!(accepted.message.starts_with("Accepted. mail.google.com is allowed"), "{}", accepted.message);
    assert_eq!(fixture.preflight(first).unwrap().source, Source::Override);
    assert_eq!(fixture.preflight(second).unwrap().source, Source::Override);
    let snapshot = fixture.engine.snapshot();
    let (granted, task) = (snapshot.overrides[0].clone(), snapshot.tasks[0].id.clone());
    assert!(granted.private);
    assert!(fixture.engine.apply(UiAction::KeepOverride { id: granted.id.clone(), task }).is_err());
    // A change that writes every file.
    fixture.act(UiAction::AddTask { title: "Another task".into() });
    fixture.engine.tick_at(now_ms());
    for entry in std::fs::read_dir(fixture.directory.path()).unwrap() {
        let path = entry.unwrap().path();
        let Ok(data) = std::fs::read(&path) else { continue };
        let text = String::from_utf8_lossy(&data);
        for secret in ["mail.google.com", "secret", &granted.page_key, &granted.id] {
            assert!(!text.contains(secret), "{secret} in {}", path.display());
        }
    }
    let decisions = std::fs::read_to_string(fixture.directory.path().join("decisions.json")).unwrap_or_default();
    assert!(!decisions.contains("UNPRODUCTIVE"), "{decisions}");
}

#[tokio::test]
async fn private_websites_in_incognito_windows_stay_unassessed() {
    let fixture = Fixture::ready().await;
    let url = "https://mail.google.com/";
    assert!(matches!(fixture.engine.preflight_incognito(&page(url)).unwrap(),
        Preflight::Decided { decision } if (decision.action, decision.source) == (Action::Allow, Source::Privacy)));
    assert_eq!(fixture.incognito("1:tab", url, "bad").await.source, Source::Privacy);
    assert_eq!(fixture.factory.requests(), 0);
}

#[tokio::test]
async fn the_cache_depends_on_page_content_tasks_and_model() {
    let fixture = Fixture::ready().await;
    fixture.assess(URL, "bad").await;
    assert_eq!(fixture.assess(URL, "bad").await.source, Source::Cache);
    assert_eq!(fixture.factory.requests(), 1);
    // Another page with the same sanitized address, such as another video.
    assert_eq!(fixture.assess("https://example.org/page?v=2", "bad").await.source, Source::Ai);
    assert_eq!(fixture.assess(URL, "bad news").await.source, Source::Ai);
    fixture.act(UiAction::AddTask { title: "Second task".into() });
    fixture.engine.check_tasks().await;
    assert_eq!(fixture.assess(URL, "bad").await.source, Source::Ai);
    let id = fixture.engine.snapshot().tasks[1].id.clone();
    fixture.act(UiAction::RemoveTask { id });
    assert_eq!(fixture.assess(URL, "bad").await.source, Source::Cache);
    fixture.act(UiAction::ClearCache {});
    assert_eq!(fixture.assess(URL, "bad").await.source, Source::Ai);
    fixture.act(UiAction::UpdateSettings { patch: json!({ "cacheHours": 0 }) });
    assert_eq!(fixture.assess("https://example.org/new", "bad").await.source, Source::Ai);
    assert_eq!(fixture.assess("https://example.org/new", "bad").await.source, Source::Ai);
}

#[tokio::test]
async fn unavailable_ai_falls_back_to_the_blocklist() {
    let fixture = Fixture::ready().await;
    fixture.assess("https://example.org/known", "bad").await;
    fixture.factory.crash();
    fixture.manager.step().await;
    assert_eq!(fixture.preflight("https://youtube.com/").unwrap().action, Action::Block);
    let unknown = fixture.assess(URL, "bad").await;
    assert_eq!((unknown.action, unknown.source), (Action::Allow, Source::Fallback));
    // A stored decision is still valid.
    let known = fixture.assess("https://example.org/known", "bad").await;
    assert_eq!((known.action, known.source), (Action::Block, Source::Cache));
}

#[tokio::test(start_paused = true)]
async fn failing_assessments_allow_the_page() {
    let fixture = Fixture::ready().await;
    for script in [Script::Hang, Script::Raw("nonsense".into()), Script::Fail] {
        fixture.factory.script(script);
        let decision = fixture.assess(URL, "bad").await;
        assert_eq!((decision.action, decision.source), (Action::Allow, Source::Fallback));
    }
}

#[tokio::test]
async fn pages_are_not_read_without_consent_tasks_or_model() {
    let fixture = Fixture::empty();
    fixture.act(UiAction::AddTask { title: "Study".into() });
    fixture.act(UiAction::StartSession { minutes: 60 }); // Without a model there is nothing to wait for.
    let decision = fixture.preflight(URL).unwrap();
    assert_eq!((decision.action, decision.source), (Action::Allow, Source::Fallback));
    assert!(decision.message.contains("not agreed"));
    assert_eq!(fixture.preflight("https://youtube.com/").unwrap().action, Action::Block);

    let fixture = Fixture::ready().await;
    fixture.act(UiAction::UpdateSettings { patch: json!({ "aiEnabled": false }) });
    assert!(fixture.preflight(URL).unwrap().message.contains("AI assessment is off"));
    fixture.act(UiAction::UpdateSettings { patch: json!({ "aiEnabled": true }) });
    let id = fixture.engine.snapshot().tasks[0].id.clone();
    fixture.act(UiAction::UpdateTask { id, title: None, active: Some(false), done: None, summary: None });
    assert!(fixture.preflight(URL).unwrap().message.contains("No current task"));
}

#[tokio::test]
async fn results_for_an_old_situation_are_discarded() {
    let fixture = Fixture::ready().await;
    fixture.factory.set_delay(std::time::Duration::from_millis(100));
    for change in [
        UiAction::AddTask { title: "Another".into() },
        UiAction::AddSite { list: SiteList::Whitelist, pattern: "example.org".into(), always: false },
        UiAction::StopSession {},
    ] {
        let (engine, url) = (fixture.engine.clone(), format!("https://slow.example/{change:?}"));
        let running = tokio::spawn(async move { engine.assess("tab", &page(&url), &content("bad")).await });
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        fixture.act(change);
        assert_eq!(running.await.unwrap(), Err(EngineError::Superseded));
    }
    assert!(fixture.engine.snapshot().blocked.is_empty());
}

#[tokio::test]
async fn accepted_disputes_are_scoped() {
    let fixture = Fixture::ready().await;
    let blocked = fixture.assess(URL, "bad").await;
    let id = blocked.assessment_id.unwrap();
    let result = fixture.engine.dispute("d", &id, "It helps because it covers cells").await.unwrap();
    assert_eq!(result.outcome, DisputeOutcome::Accepted);
    assert_eq!(fixture.factory.last_input().unwrap().page.title, "bad");
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Override);
    // Not for another page of the site.
    assert!(fixture.preflight("https://example.org/other").is_none());
    // Not for other tasks.
    fixture.act(UiAction::AddTask { title: "Second".into() });
    fixture.engine.check_tasks().await;
    assert!(fixture.preflight(URL).is_none());
    let second = fixture.engine.snapshot().tasks[1].id.clone();
    fixture.act(UiAction::RemoveTask { id: second });
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Override);
    // Not in another session.
    fixture.act(UiAction::StopSession {});
    fixture.start(60).await;
    assert!(fixture.preflight(URL).is_none());
}

#[tokio::test]
async fn overrides_expire_and_can_be_removed() {
    let fixture = Fixture::ready().await;
    fixture.act(UiAction::UpdateSettings { patch: json!({ "overrideMinutes": 5 }) });
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    fixture.engine.dispute("d", &id, "because").await.unwrap();
    let revision = fixture.engine.policy().borrow().revision;
    fixture.engine.tick_at(now_ms() + 6 * 60_000);
    assert!(fixture.engine.snapshot().overrides.is_empty());
    assert!(fixture.engine.policy().borrow().revision > revision, "the browser must check the page again");
    assert_eq!(fixture.assess(URL, "bad").await.action, Action::Block);

    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    fixture.engine.dispute("d", &id, "because").await.unwrap();
    let id = fixture.engine.snapshot().overrides[0].id.clone();
    fixture.act(UiAction::RemoveOverride { id });
    assert!(fixture.preflight(URL).is_none());
}

#[tokio::test]
async fn rejected_disputes_keep_the_block() {
    let fixture = Fixture::ready().await;
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    let result = fixture.engine.dispute("d", &id, "let me in").await.unwrap();
    assert_eq!(result.outcome, DisputeOutcome::Rejected);
    assert_eq!(fixture.assess(URL, "bad").await.action, Action::Block);
    assert!(fixture.engine.dispute("d", &id, " ").await.is_err());
    assert!(fixture.engine.dispute("d", "unknown", "because").await.is_err());
}

#[tokio::test]
async fn strict_sites_cannot_be_disputed() {
    let fixture = Fixture::ready().await;
    assert_eq!(fixture.preflight("https://youtube.com/").unwrap().assessment_id, None);
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "example.org".into(), always: false });
    assert!(matches!(fixture.engine.dispute("d", &id, "because").await, Err(EngineError::Invalid(_))));
    // An override from before the rule does not help either.
    let fixture = Fixture::ready().await;
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    fixture.engine.dispute("d", &id, "because").await.unwrap();
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "example.org".into(), always: false });
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Strict);
}

#[tokio::test]
async fn disputes_without_ai_allow_the_page_for_a_short_time() {
    let fixture = Fixture::ready().await;
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    fixture.factory.crash();
    fixture.manager.step().await;
    let result = fixture.engine.dispute("d", &id, "I need this page").await.unwrap();
    assert_eq!(result.outcome, DisputeOutcome::Provisional);
    assert!(result.expires_at.unwrap() <= now_ms() + 10 * 60_000);
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Override);
}

#[tokio::test]
async fn disputes_after_a_task_change_are_refused() {
    let fixture = Fixture::ready().await;
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    fixture.act(UiAction::AddTask { title: "Another".into() });
    fixture.engine.check_tasks().await;
    assert!(matches!(fixture.engine.dispute("d", &id, "because").await, Err(EngineError::Invalid(_))));
}

#[tokio::test]
async fn sessions_end_by_themselves_and_can_be_extended() {
    let fixture = Fixture::ready().await;
    fixture.act(UiAction::ExtendSession { minutes: 30 });
    fixture.engine.tick_at(now_ms() + 80 * 60_000);
    assert!(fixture.engine.snapshot().session.is_some());
    fixture.engine.tick_at(now_ms() + 91 * 60_000);
    assert!(fixture.engine.snapshot().session.is_none());
    assert!(!fixture.engine.policy().borrow().session_active);
    for minutes in [0, 1441] {
        assert!(fixture.engine.apply(UiAction::StartSession { minutes }).is_err());
    }
}

fn all_day() -> Schedule {
    let every_day = (0..7).collect();
    // One minute is left out, because a window must have an end.
    Schedule {
        id: String::new(),
        name: "Always".into(),
        days: every_day,
        start_minute: 1,
        end_minute: 1439,
        enabled: true,
        task: None,
    }
}

#[tokio::test]
async fn schedules_start_sessions_and_a_stop_is_respected() {
    if all_day_is_over() {
        return;
    }
    let fixture = Fixture::empty();
    fixture.act(UiAction::AddTask { title: "Study".into() });
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    let session = fixture.engine.snapshot().session.expect("the window is now");
    assert!(session.schedule_id.is_some());
    fixture.act(UiAction::StopSession {});
    fixture.engine.tick_at(now_ms());
    assert!(fixture.engine.snapshot().session.is_none(), "must not start again in the same window");
    // Saving the schedule again is a new decision by the user.
    let mut schedule = fixture.engine.snapshot().schedules[0].clone();
    fixture.act(UiAction::SaveSchedule { schedule: schedule.clone() });
    assert_eq!(gate(&fixture), Some(GateState::NeedsTask), "the earlier task ended with its session");
    fixture.act(UiAction::AddTask { title: "Study".into() });
    assert!(fixture.engine.snapshot().session.is_some());
    // The schedule of the running session is locked.
    schedule.enabled = false;
    let error = fixture.engine.apply(UiAction::SaveSchedule { schedule: schedule.clone() }).unwrap_err();
    assert!(error.contains("during a focus session"));
    assert!(fixture.engine.apply(UiAction::RemoveSchedule { id: schedule.id.clone() }).is_err());
    fixture.act(UiAction::StopSession {});
    fixture.act(UiAction::SaveSchedule { schedule });
    assert!(fixture.engine.snapshot().session.is_none());
}

#[tokio::test]
async fn invalid_input_is_refused() {
    let fixture = Fixture::empty();
    let engine = &fixture.engine;
    for schedule in [
        Schedule { days: vec![], ..all_day() },
        Schedule { days: vec![7], ..all_day() },
        Schedule { end_minute: 0, ..all_day() },
        Schedule { start_minute: 1440, ..all_day() },
    ] {
        assert!(engine.apply(UiAction::SaveSchedule { schedule }).is_err());
    }
    assert!(engine.apply(UiAction::AddTask { title: " \n ".into() }).is_err());
    assert!(engine
        .apply(UiAction::AddSite { list: SiteList::Strict, pattern: "not a site".into(), always: false })
        .is_err());
    assert!(engine
        .apply(UiAction::AddSite { list: SiteList::Strict, pattern: "youtube.com".into(), always: false })
        .is_err());
    assert!(engine.apply(UiAction::AddExtensionId { id: "*".into() }).is_err());
    for patch in [
        json!({ "model": { "runtimePath": "C:\\evil.exe" } }),
        json!({ "model": { "modelPath": "x" } }),
        json!({ "strictList": [] }),
        json!({ "unknown": 1 }),
        json!({ "cacheHours": "many" }),
        json!([]),
    ] {
        assert!(engine.apply(UiAction::UpdateSettings { patch: patch.clone() }).is_err(), "{patch}");
    }
    engine.apply(UiAction::UpdateSettings { patch: json!({ "model": { "contextTokens": 1 } }) }).unwrap();
    assert_eq!(engine.snapshot().settings.model.context_tokens, 1024);
    assert!(engine.preflight(&PageRef { url: "file:///c:/".into(), page_key: "0".repeat(64) }).is_err());
}

#[tokio::test]
async fn state_survives_a_restart_without_page_contents() {
    let fixture = Fixture::ready().await;
    let id = fixture.assess("https://example.org/private-topic", "bad secret title").await.assessment_id.unwrap();
    fixture.engine.dispute("d", &id, "secret reason because").await.unwrap();
    let before = fixture.engine.snapshot();
    fixture.engine.close().await;
    assert!(!fixture.engine.policy().borrow().session_active, "closing must release the browser");
    assert!(fixture.engine.policy().borrow().strict.is_empty());

    for entry in std::fs::read_dir(fixture.directory.path()).unwrap() {
        let text = String::from_utf8_lossy(&std::fs::read(entry.unwrap().path()).unwrap()).into_owned();
        for secret in ["secret", "private-topic"] {
            assert!(!text.contains(secret), "{secret} must not be stored");
        }
    }
    let manager = Arc::new(InferenceManager::new(fixture.factory.clone(), fixture.monitor.clone()));
    let engine = Engine::open(fixture.directory.path(), manager).unwrap();
    let after = engine.snapshot();
    assert_eq!(after.tasks, before.tasks);
    assert_eq!(after.session, before.session);
    assert_eq!(after.settings, before.settings);
    assert_eq!(after.overrides, before.overrides);
    assert_eq!(after.cached_decisions, 1);
    assert!(engine.policy().borrow().session_active);
}

/// Makes saving fail on every system, without changing any stored file.
struct FullDisk(PathBuf);

impl FullDisk {
    fn new(fixture: &Fixture, name: &str) -> Self {
        let path = fixture.directory.path().join(name);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for FullDisk {
    fn drop(&mut self) {
        std::fs::remove_dir(&self.0).unwrap();
    }
}

fn reopen(fixture: &Fixture) -> Arc<Engine> {
    let manager = Arc::new(InferenceManager::new(fixture.factory.clone(), fixture.monitor.clone()));
    Engine::open(fixture.directory.path(), manager).unwrap()
}

#[tokio::test]
async fn a_change_that_cannot_be_saved_is_refused_and_undone() {
    let fixture = Fixture::ready().await;
    fixture.act(UiAction::AddSite { list: SiteList::Privacy, pattern: "kept.example".into(), always: false });
    let before = fixture.engine.snapshot();
    let revision = fixture.engine.policy().borrow().revision;
    let disk = FullDisk::new(&fixture, "state.tmp");
    for action in [
        UiAction::AddTask { title: "New".into() },
        UiAction::RemoveTask { id: before.tasks[0].id.clone() },
        UiAction::RemoveSite { list: SiteList::Privacy, pattern: "kept.example".into() },
        UiAction::UpdateSettings { patch: json!({ "blockNeutral": true }) },
        UiAction::ExtendSession { minutes: 30 },
    ] {
        let error = fixture.engine.apply(action).unwrap_err();
        assert!(error.contains("nothing was changed"), "{error}");
    }
    let after = fixture.engine.snapshot();
    assert_eq!((after.tasks, after.settings, after.session), (before.tasks, before.settings, before.session));
    assert_eq!(fixture.engine.policy().borrow().revision, revision);
    drop(disk);
    fixture.act(UiAction::AddTask { title: "New".into() });
    assert_eq!(reopen(&fixture).snapshot().tasks.len(), 2);
}

#[tokio::test]
async fn ending_a_session_and_withdrawing_consent_work_without_the_disk() {
    for action in [
        UiAction::StopSession {},
        UiAction::UpdateSettings { patch: json!({ "pageReadingConsent": false }) },
        UiAction::UpdateSettings { patch: json!({ "aiEnabled": false }) },
    ] {
        let fixture = Fixture::ready().await;
        fixture.assess(URL, "bad").await;
        let disk = FullDisk::new(&fixture, "state.tmp");
        let error = fixture.engine.apply(action.clone()).unwrap_err();
        assert!(error.contains("in effect") && error.contains("try again"), "{error}");
        assert_eq!(fixture.preflight(URL).unwrap().action, Action::Allow, "{action:?}");
        // It is saved as soon as that is possible.
        drop(disk);
        fixture.engine.tick_at(now_ms() + 11_000);
        let restarted = reopen(&fixture).snapshot();
        let current = fixture.engine.snapshot();
        assert_eq!((restarted.session, restarted.settings), (current.session, current.settings), "{action:?}");
    }
}

#[tokio::test]
async fn a_cache_that_cannot_be_deleted_is_not_reported_as_deleted() {
    let fixture = Fixture::ready().await;
    fixture.assess(URL, "bad").await;
    let disk = FullDisk::new(&fixture, "decisions.tmp");
    assert!(fixture.engine.apply(UiAction::ClearCache {}).unwrap_err().contains("Nothing was deleted"));
    assert_eq!(fixture.engine.snapshot().cached_decisions, 1);
    drop(disk);
    fixture.act(UiAction::ClearCache {});
    assert_eq!(fixture.engine.snapshot().cached_decisions, 0);
}

#[tokio::test]
async fn removed_entries_do_not_remain_in_any_file() {
    let fixture = Fixture::ready().await;
    fixture.act(UiAction::AddTask { title: "Confidential plan".into() });
    let id = fixture.engine.snapshot().tasks[1].id.clone();
    fixture.act(UiAction::RemoveTask { id });
    for entry in std::fs::read_dir(fixture.directory.path()).unwrap() {
        let path = entry.unwrap().path();
        assert!(!String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("Confidential"), "{path:?}");
    }
}

/// The user's situation can change, and change back, while the model works on a dispute.
#[tokio::test]
async fn an_answer_to_a_dispute_never_applies_to_a_new_situation() {
    let off = |key: &str| UiAction::UpdateSettings { patch: json!({ key: false }) };
    let on = |key: &str| UiAction::UpdateSettings { patch: json!({ key: true }) };
    for changes in [
        vec![UiAction::StopSession {}],
        vec![
            UiAction::StopSession {},
            UiAction::AddTask { title: "Study biology".into() },
            UiAction::StartSession { minutes: 60 },
        ],
        vec![UiAction::UpdateSettings { patch: json!({ "pageReadingConsent": false }) }],
        vec![
            UiAction::UpdateSettings { patch: json!({ "pageReadingConsent": false }) },
            UiAction::UpdateSettings { patch: json!({ "pageReadingConsent": true }) },
        ],
        vec![off("aiEnabled")],
        vec![off("aiEnabled"), on("aiEnabled")],
        vec![UiAction::AddTask { title: "Another".into() }],
        vec![UiAction::AddSite { list: SiteList::Strict, pattern: "example.org".into(), always: false }],
        vec![
            UiAction::AddSite { list: SiteList::Privacy, pattern: "example.org".into(), always: false },
            UiAction::RemoveSite { list: SiteList::Privacy, pattern: "example.org".into() },
        ],
    ] {
        let fixture = Fixture::ready().await;
        let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
        fixture.factory.set_delay(std::time::Duration::from_millis(60));
        let engine = fixture.engine.clone();
        let running = tokio::spawn(async move { engine.dispute("d", &id, "because").await });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        for change in changes.clone() {
            fixture.act(change);
        }
        let result = running.await.unwrap();
        assert!(matches!(result, Err(EngineError::Superseded | EngineError::Invalid(_))), "{changes:?}: {result:?}");
        assert!(fixture.engine.snapshot().overrides.is_empty(), "{changes:?}");
    }
}

#[tokio::test]
async fn a_dispute_needs_consent_and_ai() {
    for (key, change) in [
        ("consent", UiAction::UpdateSettings { patch: json!({ "pageReadingConsent": false }) }),
        ("ai", UiAction::UpdateSettings { patch: json!({ "aiEnabled": false }) }),
    ] {
        let fixture = Fixture::ready().await;
        let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
        fixture.act(change);
        let requests = fixture.factory.requests();
        assert!(matches!(fixture.engine.dispute("d", &id, "because").await, Err(EngineError::Invalid(_))), "{key}");
        assert_eq!(fixture.factory.requests(), requests, "{key}: no stored page may reach the model");
    }
}

#[tokio::test]
async fn every_current_task_reaches_the_model_completely() {
    let fixture = Fixture::ready().await;
    let titles: Vec<String> = (0..9).map(|number| format!("{number} {}", "xy".repeat(99))).collect();
    for title in &titles {
        fixture.act(UiAction::AddTask { title: title.clone() });
    }
    fixture.engine.check_tasks().await;
    fixture.assess(URL, "good").await;
    let input = fixture.factory.last_input().unwrap();
    assert_eq!(input.tasks.len(), 10);
    let prompt = eclipse_core::inference::prompt::build(&input, 2048, 24).user;
    for title in &titles {
        assert!(prompt.contains(title));
    }
    let error = fixture.engine.apply(UiAction::AddTask { title: "One more".into() }).unwrap_err();
    assert!(error.contains("up to 10"), "{error}");
    // A smaller context window would no longer hold them.
    let patch = json!({ "model": { "contextTokens": 1024 } });
    assert!(fixture.engine.apply(UiAction::UpdateSettings { patch }).is_err());
    assert_eq!(fixture.engine.snapshot().tasks.len(), 10);
}

#[tokio::test]
async fn tasks_from_an_earlier_version_are_set_aside_instead_of_ignored() {
    let fixture = Fixture::empty();
    fixture.act(UiAction::AddTask { title: "Task 0".into() });
    let file = fixture.directory.path().join("state.json");
    let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let task = state["tasks"][0].clone();
    state["tasks"] = (0..13)
        .map(|number| {
            let mut task = task.clone();
            task["id"] = json!(format!("t{number}"));
            task["title"] = json!(format!("Task {number}"));
            task
        })
        .collect();
    std::fs::write(&file, state.to_string()).unwrap();
    let snapshot = reopen(&fixture).snapshot();
    assert_eq!(snapshot.tasks.len(), 13, "nothing is deleted");
    assert_eq!(snapshot.tasks.iter().filter(|task| task.active).count(), 10);
    assert!(snapshot.notice.unwrap().contains("3 of them were set aside"));
}

/// The largest configuration the application accepts still reaches the browser.
#[tokio::test]
async fn the_largest_blocklist_fits_into_one_message() {
    let fixture = Fixture::empty();
    fixture.act(UiAction::AddTask { title: "Task".into() });
    // Written directly, because a thousand separate changes would take long.
    let (domain, limit) = ("a".repeat(60), eclipse_core::rules::MAX_PATTERN_CHARS);
    let patterns: Vec<String> = (0..eclipse_core::model::MAX_LIST_ENTRIES)
        .map(|number| {
            let start = format!("{domain}.d{number}.com/");
            let pattern = format!("{start}{}", "p".repeat(limit)).chars().take(limit).collect::<String>();
            eclipse_core::rules::normalize_pattern(&pattern).unwrap()
        })
        .collect();
    let file = fixture.directory.path().join("state.json");
    let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    state["settings"]["strictList"] = json!(patterns);
    state["limits"] = patterns[..eclipse_core::model::MAX_LIMITS]
        .iter()
        .enumerate()
        .map(|(id, target)| {
            json!({ "id": format!("{id:024}"), "kind": "website", "target": target, "minutesPerDay": 1, "enabled": true })
        })
        .collect();
    std::fs::write(&file, state.to_string()).unwrap();
    let engine = reopen(&fixture);
    engine.apply(UiAction::StartSession { minutes: 5 }).unwrap();
    let policy = engine.policy().borrow().clone();
    assert_eq!(policy.strict.len(), patterns.len());
    let size = serde_json::to_vec(&policy).unwrap().len();
    assert!(size > 300_000 && size + 200 < eclipse_core::framing::MAX_FRAME, "{size}");
}

/// Every way to reach the model, before, between and after sessions.
#[tokio::test]
async fn ai_is_used_during_focus_sessions_only() {
    let fixture = Fixture::ready().await;
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    assert_eq!(fixture.engine.snapshot().cached_decisions, 1);
    let requests = fixture.factory.requests();
    fixture.act(UiAction::StopSession {});
    // Neither the model nor an earlier answer is used.
    let decision = fixture.assess(URL, "bad").await;
    assert_eq!((decision.action, decision.source), (Action::Allow, Source::Inactive));
    assert!(fixture.engine.dispute("d", &id, "because").await.is_err());
    let snapshot = fixture.engine.snapshot();
    assert_eq!((snapshot.cached_decisions, snapshot.blocked.len()), (0, 0));
    fixture.manager.step().await;
    assert_eq!(fixture.manager.status().phase, AiPhase::Ready, "another session may follow at once");
    fixture.release().await;
    assert_eq!(fixture.manager.status().phase, AiPhase::Idle, "the model is released");
    assert_eq!(fixture.factory.requests(), requests);
    // An answer from an earlier session is not used in the next one.
    fixture.start(10).await;
    assert_eq!(fixture.assess(URL, "bad").await.source, Source::Ai);
}

#[tokio::test]
async fn answers_after_the_end_of_a_session_are_dropped() {
    for end in ["stop", "time"] {
        let fixture = Fixture::ready().await;
        fixture.factory.set_delay(std::time::Duration::from_millis(60));
        let engine = fixture.engine.clone();
        let running = tokio::spawn(async move { engine.assess("tab", &page(URL), &content("bad")).await });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        match end {
            "stop" => fixture.act(UiAction::StopSession {}),
            _ => fixture.engine.tick_at(now_ms() + 61 * 60_000),
        }
        assert_eq!(running.await.unwrap(), Err(EngineError::Superseded), "{end}");
        let snapshot = fixture.engine.snapshot();
        assert_eq!((snapshot.cached_decisions, snapshot.blocked.len()), (0, 0), "{end}");
    }
}

// ----- Incognito windows -----

/// Every file of Eclipse as text.
fn files(fixture: &Fixture) -> String {
    let entries = std::fs::read_dir(fixture.directory.path()).unwrap();
    entries
        .filter_map(|entry| std::fs::read(entry.unwrap().path()).ok())
        .fold(String::new(), |all, data| all + &String::from_utf8_lossy(&data))
}

impl Fixture {
    async fn incognito(&self, context: &str, url: &str, title: &str) -> Decision {
        self.engine.assess_incognito(context, &page(url), &content(title)).await.unwrap()
    }
}

#[tokio::test]
async fn decisions_about_incognito_pages_never_enter_or_leave_the_cache() {
    let fixture = Fixture::ready().await;
    for (title, action) in [("bad", Action::Block), ("good", Action::Allow), ("home", Action::Allow)] {
        // Every check asks the model, and nothing appears where decisions are kept.
        for round in 1..=2 {
            let before = fixture.factory.requests();
            let decision = fixture.incognito("1:tab", URL, title).await;
            assert_eq!((decision.action, decision.source), (action, Source::Ai), "{title} {round}");
            assert_eq!(fixture.factory.requests(), before + 1, "{title} {round}");
        }
        // (The list of blocked pages holds the regular page of an earlier round.)
        let snapshot = fixture.engine.snapshot();
        assert_eq!((snapshot.cached_decisions, snapshot.blocked.len()), (0, usize::from(title != "bad")));
        // A regular page with the same address and content has to be checked itself.
        let before = fixture.factory.requests();
        assert_eq!(fixture.assess(URL, title).await.source, Source::Ai);
        assert_eq!(fixture.factory.requests(), before + 1);
        // Its decision is kept as before, but an Incognito page does not get it.
        assert_eq!(fixture.assess(URL, title).await.source, Source::Cache);
        assert_eq!(fixture.incognito("1:tab", URL, title).await.source, Source::Ai);
        assert_eq!(fixture.factory.requests(), before + 2);
        fixture.act(UiAction::ClearCache {});
    }
}

#[tokio::test]
async fn an_accepted_explanation_for_an_incognito_page_leaves_nothing_behind() {
    let fixture = Fixture::ready().await;
    let secret = "https://secret-incognito.example/page";
    let id = fixture.incognito("1:tab", secret, "bad private title").await.assessment_id.unwrap();
    // Another tab, another browser and the window of Eclipse cannot use it.
    for other in ["1:other:d", "2:tab:d", "ui"] {
        assert!(fixture.engine.dispute(other, &id, "because").await.is_err(), "{other}");
    }
    let rejected = fixture.engine.dispute("1:tab:d", &id, "let me in").await.unwrap();
    assert_eq!((rejected.outcome, fixture.engine.incognito_pages()), (DisputeOutcome::Rejected, 1));
    let result = fixture.engine.dispute("1:tab:d", &id, "because private words").await.unwrap();
    assert_eq!((result.outcome, result.expires_at), (DisputeOutcome::Accepted, None));
    assert_eq!(fixture.engine.incognito_pages(), 0);
    assert!(fixture.engine.snapshot().overrides.is_empty());
    // The same page needs a new check in every kind of window.
    assert!(fixture.preflight(secret).is_none());
    assert!(matches!(fixture.engine.preflight_incognito(&page(secret)).unwrap(), Preflight::Assess { .. }));
    assert_eq!(fixture.incognito("1:tab", secret, "bad private title").await.action, Action::Block);
    assert_eq!(fixture.assess(secret, "bad private title").await.action, Action::Block);
    fixture.act(UiAction::ClearCache {});
    fixture.act(UiAction::AddTask { title: "Saves the state".into() });
    fixture.engine.close().await;
    let files = files(&fixture);
    for text in ["secret-incognito", "private title", "private words", &page(secret).page_key] {
        assert!(!files.contains(text), "{text}");
    }
}

#[tokio::test]
async fn an_exception_from_a_regular_window_is_not_used_in_an_incognito_window() {
    let fixture = Fixture::ready().await;
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    fixture.engine.dispute("d", &id, "because").await.unwrap();
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Override);
    assert_eq!(fixture.incognito("1:tab", URL, "bad").await.action, Action::Block);
}

#[tokio::test]
async fn rules_of_the_user_apply_to_incognito_pages_without_ai() {
    let fixture = Fixture::ready().await;
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "blocked.example".into(), always: false });
    fixture.act(UiAction::AddSite { list: SiteList::Whitelist, pattern: "allowed.example".into(), always: false });
    for (url, source) in [("https://blocked.example/", Source::Strict), ("https://allowed.example/", Source::Whitelist)]
    {
        assert_eq!(fixture.incognito("1:tab", url, "bad").await.source, source);
        assert!(matches!(fixture.engine.preflight_incognito(&page(url)).unwrap(),
            Preflight::Decided { decision } if decision.source == source));
    }
    assert_eq!((fixture.factory.requests(), fixture.engine.incognito_pages()), (0, 0));
}

#[tokio::test]
async fn the_decision_about_an_incognito_page_ends_with_its_situation() {
    for end in ["left", "task", "session", "consent", "rules", "browser", "time"] {
        let fixture = Fixture::ready().await;
        let id = fixture.incognito("1:tab", URL, "bad").await.assessment_id.unwrap();
        assert_eq!(fixture.engine.incognito_pages(), 1);
        match end {
            "left" => fixture.engine.cancel("1:tab"),
            "task" => {
                fixture.act(UiAction::AddTask { title: "Another".into() });
                fixture.engine.check_tasks().await;
            }
            "session" => fixture.act(UiAction::StopSession {}),
            "consent" => fixture.settings(json!({ "pageReadingConsent": false })),
            "rules" => fixture.settings(json!({ "blockNeutral": true })),
            "browser" => fixture.engine.browser_disconnected("1:"),
            _ => fixture.engine.tick_at(now_ms() + 61 * 60_000),
        }
        assert_eq!(fixture.engine.incognito_pages(), 0, "{end}");
        assert!(fixture.engine.dispute("1:tab:d", &id, "because").await.is_err(), "{end}");
    }
}

#[tokio::test]
async fn a_late_answer_about_an_incognito_page_changes_nothing() {
    for dispute in [false, true] {
        for end in ["left", "session", "browser", "newer"] {
            let fixture = Fixture::ready().await;
            let id = fixture.incognito("1:tab", URL, "bad").await.assessment_id.unwrap();
            fixture.factory.set_delay(std::time::Duration::from_millis(60));
            let engine = fixture.engine.clone();
            let running = tokio::spawn(async move {
                if dispute {
                    engine.dispute("1:tab:d", &id, "because").await.map(|_| ())
                } else {
                    engine.assess_incognito("1:tab", &page(URL), &content("bad")).await.map(|_| ())
                }
            });
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            match end {
                "left" => fixture.engine.cancel("1:tab"),
                "session" => fixture.act(UiAction::StopSession {}),
                "browser" => fixture.engine.browser_disconnected("1:"),
                _ => {
                    fixture.incognito("1:tab", "https://example.org/next", "good").await;
                }
            }
            assert_eq!(running.await.unwrap(), Err(EngineError::Superseded), "{dispute} {end}");
            let snapshot = fixture.engine.snapshot();
            let kept = (snapshot.cached_decisions, snapshot.blocked.len(), snapshot.overrides.len());
            assert_eq!((kept, fixture.engine.incognito_pages()), ((0, 0, 0), 0), "{dispute} {end}");
        }
    }
}

#[tokio::test]
async fn a_runtime_that_may_still_hold_an_incognito_page_ends() {
    let fixture = Fixture::ready().await;
    fixture.factory.set_keeps(true);
    fixture.incognito("1:tab", URL, "good secret").await;
    assert!(fixture.factory.held().is_some(), "the request failed");
    // The task that clears it needs a moment.
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(fixture.factory.running(), 0, "nothing can use what is left");
    fixture.factory.set_keeps(false);
    fixture.manager.step().await;
    assert_ne!(fixture.manager.status().phase, AiPhase::Ready, "the manager notices it");
}

#[tokio::test]
async fn the_runtime_holds_nothing_of_an_incognito_page_when_the_next_request_starts() {
    let fixture = Fixture::ready().await;
    fixture.assess(URL, "good").await;
    assert_eq!(fixture.factory.held().as_deref(), Some("good"), "regular requests may share a beginning");
    for script in [None, Some(Script::Fail), Some(Script::Raw("invalid".into()))] {
        script.into_iter().for_each(|script| fixture.factory.script(script));
        fixture.incognito("1:tab", URL, "good secret").await;
        assert!(fixture.factory.last_input().unwrap().incognito);
        // The next request waits for the clearing, so its own title is what is held afterwards.
        fixture.assess("https://example.org/next", "good next").await;
        assert_eq!(fixture.factory.held_before(), None);
        fixture.act(UiAction::ClearCache {});
    }
    // Also after a request that was cancelled in the middle.
    fixture.factory.script(Script::Hang);
    let engine = fixture.engine.clone();
    let running = tokio::spawn(async move { engine.assess_incognito("1:tab", &page(URL), &content("secret")).await });
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    fixture.engine.cancel("1:tab");
    assert!(running.await.unwrap().is_err());
    fixture.assess("https://example.org/last", "good last").await;
    assert_eq!(fixture.factory.held_before(), None);
}

// ----- Starting a session -----

fn gate(fixture: &Fixture) -> Option<GateState> {
    fixture.engine.snapshot().gate.map(|gate| gate.state)
}

fn all_day_is_over() -> bool {
    use chrono::Timelike;
    let now = chrono::Local::now();
    (now.hour() == 23 && now.minute() >= 57) || (now.hour() == 0 && now.minute() < 1)
}

#[tokio::test]
async fn a_session_needs_a_task_that_makes_sense() {
    let fixture = Fixture::empty();
    let start = || fixture.engine.apply(UiAction::StartSession { minutes: 25 });
    assert!(start().unwrap_err().contains("Declare the task"));
    for title in ["", "  ", "...", "123", "aaaa", "?!"] {
        assert!(fixture.engine.apply(UiAction::AddTask { title: title.into() }).is_err(), "{title}");
    }
    for title in ["数学", "Go", "Übungsblatt 3"] {
        fixture.act(UiAction::AddTask { title: title.into() });
    }
    start().unwrap();
    assert!(fixture.engine.snapshot().session.is_some());
    // The same applies to a finished task.
    let fixture = Fixture::empty();
    fixture.act(UiAction::AddTask { title: "Study".into() });
    let id = fixture.engine.snapshot().tasks[0].id.clone();
    fixture.act(UiAction::UpdateTask { id, title: None, active: None, done: Some(true), summary: None });
    assert!(fixture.engine.apply(UiAction::StartSession { minutes: 25 }).is_err());
}

#[tokio::test]
async fn an_unclear_task_never_starts_a_session_silently() {
    let fixture = Fixture::empty();
    fixture.engine.set_model_path(&gguf(&fixture.directory)).unwrap();
    fixture.act(UiAction::FinishOnboarding { consent: true });
    for title in ["Study biology", "unclear things", "watch fun videos"] {
        fixture.act(UiAction::AddTask { title: title.into() });
    }
    fixture.manager.step().await;
    fixture.engine.check_tasks().await;
    assert_eq!((fixture.factory.task_checks(), fixture.factory.starts()), (0, 0), "nothing is judged before a start");

    fixture.act(UiAction::StartSession { minutes: 25 });
    assert_eq!(gate(&fixture), Some(GateState::Checking));
    fixture.manager.step().await;
    fixture.engine.check_tasks().await;
    let snapshot = fixture.engine.snapshot();
    assert_eq!((gate(&fixture), snapshot.session.is_none()), (Some(GateState::Unclear), true));
    let checks: Vec<TaskCheck> = snapshot.tasks.iter().map(|task| task.check).collect();
    assert_eq!(checks, [TaskCheck::Accepted, TaskCheck::Unclear, TaskCheck::Unproductive]);
    assert!(!fixture.engine.policy().borrow().session_active);
    assert!(fixture.engine.policy().borrow().strict.is_empty(), "a start by hand restricts nothing while it waits");
    fixture.release().await;
    assert_eq!(fixture.manager.status().phase, AiPhase::Idle, "nothing is left to check");

    // One is changed and checked again, the other is confirmed.
    let [changed, confirmed] = [1, 2].map(|index: usize| snapshot.tasks[index].id.clone());
    fixture.act(UiAction::UpdateTask {
        id: changed,
        title: Some("Write the essay".into()),
        active: None,
        done: None,
        summary: None,
    });
    fixture.act(UiAction::ConfirmTask { id: confirmed });
    assert!(fixture.engine.snapshot().session.is_none());
    fixture.manager.step().await;
    fixture.engine.check_tasks().await;
    let snapshot = fixture.engine.snapshot();
    assert!(snapshot.gate.is_none());
    let session = snapshot.session.unwrap();
    let length = session.ends_at.unwrap() - session.started_at;
    assert_eq!(length, 25 * 60_000, "the time of the check is not taken away");
    assert_eq!(fixture.factory.task_checks(), 4);
    // Every task is used, including the confirmed one.
    fixture.manager.step().await;
    fixture.assess(URL, "good").await;
    assert_eq!(fixture.factory.last_input().unwrap().tasks, ["Study biology", "Write the essay", "watch fun videos"]);
}

#[tokio::test]
async fn a_start_can_be_cancelled_or_confirmed_while_it_waits() {
    let fixture = Fixture::empty();
    fixture.engine.set_model_path(&gguf(&fixture.directory)).unwrap();
    fixture.act(UiAction::AddTask { title: "Study".into() });
    fixture.act(UiAction::StartSession { minutes: 25 });
    fixture.act(UiAction::StopSession {});
    assert!(fixture.engine.snapshot().gate.is_none() && fixture.engine.snapshot().session.is_none());
    assert!(fixture.engine.apply(UiAction::StopSession {}).is_err());
    fixture.act(UiAction::StartSession { minutes: 25 });
    let id = fixture.engine.snapshot().tasks[0].id.clone();
    fixture.act(UiAction::ConfirmTask { id });
    assert!(fixture.engine.snapshot().session.is_some());
    assert_eq!(fixture.factory.task_checks(), 0);
}

#[tokio::test(start_paused = true)]
async fn without_ai_a_session_starts_and_says_so() {
    // The model never becomes ready, fails to load, or gives no valid answer.
    for (case, limit) in [("slow", 61), ("failing", 4), ("invalid", 1)] {
        let fixture = Fixture::empty();
        fixture.engine.set_model_path(&gguf(&fixture.directory)).unwrap();
        match case {
            "slow" => fixture.factory.set_load_time(std::time::Duration::from_secs(120)),
            "failing" => fixture.factory.fail_backend(eclipse_core::model::BackendMode::Cpu),
            _ => fixture.monitor.set_available(100), // Not enough memory.
        }
        fixture.act(UiAction::AddTask { title: "Study".into() });
        tokio::spawn(fixture.engine.clone().run());
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        fixture.act(UiAction::StartSession { minutes: 25 });
        // The limit is measured in real time, so only the state of the runtime matters here.
        if case == "slow" {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            assert_eq!(gate(&fixture), Some(GateState::Checking));
        }
        tokio::time::sleep(std::time::Duration::from_secs(limit + 5)).await;
        let snapshot = fixture.engine.snapshot();
        assert!(snapshot.session.is_some(), "{case}");
        assert_eq!(snapshot.tasks[0].check, TaskCheck::NotChecked, "{case}");
        // It is checked for the next session.
        fixture.act(UiAction::StopSession {});
        fixture.act(UiAction::AddTask { title: "Study".into() });
        fixture.act(UiAction::StartSession { minutes: 25 });
        assert_eq!(fixture.engine.snapshot().tasks[0].check, TaskCheck::Unchecked, "{case}");
    }
}

#[tokio::test]
async fn tasks_of_a_running_session_count_only_after_their_check() {
    let fixture = Fixture::ready().await;
    fixture.act(UiAction::AddTask { title: "unclear".into() });
    fixture.assess(URL, "good").await;
    assert_eq!(fixture.factory.last_input().unwrap().tasks, ["Study biology"]);
    fixture.engine.check_tasks().await;
    let snapshot = fixture.engine.snapshot();
    assert_eq!(snapshot.tasks[1].check, TaskCheck::Unclear);
    fixture.assess("https://example.org/2", "good").await;
    assert_eq!(fixture.factory.last_input().unwrap().tasks, ["Study biology"]);
    fixture.act(UiAction::ConfirmTask { id: snapshot.tasks[1].id.clone() });
    fixture.assess("https://example.org/3", "good").await;
    assert_eq!(fixture.factory.last_input().unwrap().tasks, ["Study biology", "unclear"]);
    // Without any valid task only the blocklist applies, and the model is released.
    for task in fixture.engine.snapshot().tasks {
        fixture.act(UiAction::UpdateTask { id: task.id, title: None, active: None, done: Some(true), summary: None });
    }
    assert!(fixture.engine.snapshot().session.is_some());
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Fallback);
    assert_eq!(fixture.preflight("https://youtube.com/").unwrap().source, Source::Strict);
    fixture.release().await;
    assert_eq!(fixture.manager.status().phase, AiPhase::Idle);
}

#[tokio::test]
async fn a_schedule_without_a_task_waits_and_can_always_be_skipped() {
    if all_day_is_over() {
        return;
    }
    let fixture = Fixture::empty();
    let attention = fixture.engine.attention();
    fixture.act(UiAction::AddSite { list: SiteList::Whitelist, pattern: "allowed.example".into(), always: false });
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    assert_eq!((gate(&fixture), fixture.engine.snapshot().session.is_none()), (Some(GateState::NeedsTask), true));
    assert_eq!(*attention.borrow(), 1, "the window opens once");
    fixture.engine.tick_at(now_ms());
    assert_eq!(*attention.borrow(), 1);
    {
        let policy = fixture.engine.policy();
        assert!(policy.borrow().gate && !policy.borrow().session_active && !policy.borrow().strict.is_empty());
    }
    let ordinary = fixture.preflight(URL).unwrap();
    assert_eq!((ordinary.action, ordinary.source, ordinary.assessment_id), (Action::Block, Source::Gate, None));
    for (url, source) in [
        ("https://youtube.com/", Source::Strict),
        ("https://allowed.example/", Source::Whitelist),
        ("https://mail.google.com/", Source::Privacy),
        ("https://www.mybank.com/", Source::Privacy),
    ] {
        assert_eq!(fixture.preflight(url).unwrap().source, source, "{url}");
    }
    assert!(fixture.engine.apply(UiAction::StartSession { minutes: 5 }).is_err());
    fixture.act(UiAction::StopSession {});
    assert_eq!(gate(&fixture), None);
    fixture.engine.tick_at(now_ms());
    assert_eq!((gate(&fixture), fixture.preflight(URL).unwrap().source), (None, Source::Inactive));
}

#[tokio::test]
async fn eclipse_can_be_quit_only_outside_of_sessions() {
    let fixture = Fixture::empty();
    let can_quit = || {
        assert_eq!(fixture.engine.can_quit(), fixture.engine.snapshot().can_quit);
        fixture.engine.can_quit()
    };
    assert!(can_quit());
    // Started by hand, ended by the user and by its time.
    for by_time in [false, true] {
        fixture.act(UiAction::AddTask { title: format!("Study biology {by_time}") });
        fixture.act(UiAction::StartSession { minutes: 25 });
        let session = fixture.engine.snapshot().session.unwrap();
        assert!(!can_quit());
        if by_time {
            fixture.engine.tick_at(session.ends_at.unwrap() + 1000);
        } else {
            fixture.act(UiAction::StopSession {});
        }
        assert!(can_quit());
    }
    if all_day_is_over() {
        return;
    }
    // By a schedule: also while it waits for a task, which can be skipped.
    fixture.act(UiAction::RemoveAllTasks {});
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    assert!(fixture.engine.snapshot().session.is_none() && !can_quit());
    fixture.act(UiAction::AddTask { title: "Study biology".into() });
    assert!(fixture.engine.snapshot().session.unwrap().schedule_id.is_some() && !can_quit());
    fixture.act(UiAction::StopSession {});
    assert!(can_quit());
}

#[tokio::test]
async fn a_schedule_continues_with_a_task_and_after_a_restart() {
    if all_day_is_over() {
        return;
    }
    let fixture = Fixture::empty();
    fixture.engine.set_model_path(&gguf(&fixture.directory)).unwrap();
    fixture.act(UiAction::FinishOnboarding { consent: true });
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    let engine = reopen(&fixture);
    assert_eq!(engine.snapshot().gate.unwrap().state, GateState::NeedsTask);
    drop(engine);

    fixture.act(UiAction::AddTask { title: "unclear".into() });
    assert_eq!(gate(&fixture), Some(GateState::Checking));
    assert_eq!(fixture.preflight(URL).unwrap().action, Action::Allow, "a declared task is not punished");
    fixture.manager.step().await;
    fixture.engine.check_tasks().await;
    assert_eq!((gate(&fixture), fixture.preflight(URL).unwrap().source), (Some(GateState::Unclear), Source::Gate));
    let id = fixture.engine.snapshot().tasks[0].id.clone();
    fixture.act(UiAction::UpdateTask {
        id,
        title: Some("Study biology".into()),
        active: None,
        done: None,
        summary: None,
    });
    fixture.manager.step().await;
    fixture.engine.check_tasks().await;
    let session = fixture.engine.snapshot().session.unwrap();
    assert!(session.schedule_id.is_some());

    // Sleep until after the window: the session is over and nothing waits.
    fixture.engine.tick_at(session.ends_at.unwrap() + 1000);
    assert!(fixture.engine.snapshot().session.is_none() && gate(&fixture).is_none());
}

#[tokio::test]
async fn a_schedule_does_not_interrupt_a_session_and_takes_over_afterwards() {
    if all_day_is_over() {
        return;
    }
    let fixture = Fixture::empty();
    fixture.act(UiAction::AddTask { title: "Study".into() });
    fixture.act(UiAction::StartSession { minutes: 1 });
    let manual = fixture.engine.snapshot().session.unwrap();
    for _ in 0..2 {
        fixture.act(UiAction::SaveSchedule { schedule: all_day() }); // Two overlapping ones.
    }
    assert_eq!(fixture.engine.snapshot().session, Some(manual.clone()));
    fixture.engine.tick_at(manual.ends_at.unwrap());
    assert_eq!(gate(&fixture), Some(GateState::NeedsTask), "the task ended with its time");
    fixture.act(UiAction::DeclareTask { title: "Study more".into(), minutes: None });
    let scheduled = fixture.engine.snapshot().session.unwrap();
    assert!(scheduled.schedule_id.is_some());
    // One stop is enough for both.
    fixture.act(UiAction::StopSession {});
    fixture.engine.tick_at(now_ms());
    assert!(fixture.engine.snapshot().session.is_none() && gate(&fixture).is_none());
}

#[tokio::test]
async fn setting_the_clock_back_does_not_prolong_a_session() {
    let fixture = Fixture::ready().await;
    let before = fixture.engine.snapshot().session.unwrap();
    let hour = 3_600_000;
    fixture.engine.tick_at(now_ms() - 5 * hour);
    let after = fixture.engine.snapshot().session.unwrap();
    let moved = before.ends_at.unwrap() - after.ends_at.unwrap();
    assert!((moved - 5 * hour).abs() < 2000, "{moved}");
    assert_eq!(after.ends_at.unwrap() - after.started_at, hour);
    fixture.engine.tick_at(now_ms() - 5 * hour + 61 * 60_000);
    assert!(fixture.engine.snapshot().session.is_none());
}

#[tokio::test]
async fn open_ended_sessions_of_earlier_versions_get_an_end() {
    let fixture = Fixture::ready().await;
    let file = fixture.directory.path().join("state.json");
    let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    state["session"]["endsAt"] = serde_json::Value::Null;
    state["tasks"][0].as_object_mut().unwrap().remove("check");
    std::fs::write(&file, state.to_string()).unwrap();
    let engine = reopen(&fixture);
    let end = engine.snapshot().session.unwrap().ends_at.unwrap() - now_ms();
    assert!(end > 59 * 60_000 && end <= 60 * 60_000, "{end}");
    assert_eq!(engine.snapshot().tasks[0].check, TaskCheck::Unchecked);
}

#[tokio::test]
async fn finished_tasks_are_a_history_that_can_be_deleted() {
    let fixture = Fixture::empty();
    fixture.act(UiAction::AddTask { title: "Confidential essay".into() });
    fixture.act(UiAction::AddTask { title: "Study".into() });
    let id = fixture.engine.snapshot().tasks[0].id.clone();
    fixture.act(UiAction::UpdateTask { id: id.clone(), title: None, active: None, done: Some(true), summary: None });
    assert!(fixture.engine.apply(UiAction::AddTask { title: "study".into() }).is_err(), "already in the list");
    // Declared again: the same entry, not a second one.
    fixture.act(UiAction::AddTask { title: "Confidential essay".into() });
    let tasks = fixture.engine.snapshot().tasks;
    assert_eq!((tasks.len(), &tasks[1].id, tasks[1].active, tasks[1].done), (2, &id, true, false));
    fixture.act(UiAction::UpdateTask { id, title: None, active: None, done: Some(true), summary: None });
    fixture.act(UiAction::RemoveFinishedTasks {});
    assert_eq!(fixture.engine.snapshot().tasks.len(), 1);
    for entry in std::fs::read_dir(fixture.directory.path()).unwrap() {
        let path = entry.unwrap().path();
        assert!(!String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("Confidential"), "{path:?}");
    }
}

// ----- Limits -----

fn limit(kind: LimitKind, target: &str, minutes: u32) -> UiAction {
    let limit = UsageLimit { id: String::new(), kind, target: target.into(), minutes_per_day: minutes, enabled: true };
    UiAction::SaveLimit { limit }
}

/// Sets the counter of a limit as if the time had passed.
fn reopen_with_usage(fixture: &Fixture, seconds: u64) -> Arc<Engine> {
    let id = fixture.engine.snapshot().limits[0].limit.id.clone();
    let day = eclipse_core::usage::local_day(now_ms());
    let usage = json!({ "date": day, "used": { id: seconds * 1000 } });
    std::fs::write(fixture.directory.path().join("usage.json"), usage.to_string()).unwrap();
    reopen(fixture)
}

#[tokio::test]
async fn website_limits_work_without_session_task_or_ai() {
    let fixture = Fixture::empty();
    fixture.act(limit(LimitKind::Website, "https://www.Example.org/", 30));
    assert_eq!(fixture.engine.policy().borrow().limits[0].pattern, "example.org");
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Inactive);
    let engine = reopen_with_usage(&fixture, 30 * 60);
    assert!(engine.snapshot().limits[0].used_up);
    assert!(engine.policy().borrow().limits[0].used_up);
    let decide = |url: &str| match engine.preflight(&page(url)).unwrap() {
        Preflight::Decided { decision } => (decision.action, decision.source, decision.assessment_id),
        other => panic!("{other:?}"),
    };
    assert_eq!(decide(URL), (Action::Block, Source::Limit, None));
    assert_eq!(decide("https://other.example/").1, Source::Inactive);
    // Also during a session, where the whitelist does not help.
    for action in [
        UiAction::AddSite { list: SiteList::Whitelist, pattern: "example.org".into(), always: false },
        UiAction::AddTask { title: "Study".into() },
        UiAction::StartSession { minutes: 10 },
    ] {
        engine.apply(action).unwrap();
    }
    assert_eq!(decide(URL).1, Source::Limit);
    // More time, no time limit, and a new day.
    let mut changed = engine.snapshot().limits[0].limit.clone();
    changed.minutes_per_day = 31;
    engine.apply(UiAction::SaveLimit { limit: changed.clone() }).unwrap();
    assert_eq!((decide(URL).1, engine.snapshot().limits[0].used_seconds), (Source::Whitelist, 1800));
    changed.minutes_per_day = 1;
    engine.apply(UiAction::SaveLimit { limit: changed.clone() }).unwrap();
    assert_eq!(decide(URL).1, Source::Limit);
    changed.enabled = false;
    engine.apply(UiAction::SaveLimit { limit: changed.clone() }).unwrap();
    assert_eq!(decide(URL).1, Source::Whitelist);
    engine.apply(UiAction::RemoveLimit { id: changed.id }).unwrap();
    assert!(engine.snapshot().limits.is_empty());
    assert_eq!(fixture.factory.requests() + fixture.factory.task_checks(), 0, "AI is not involved");
}

#[tokio::test]
async fn limits_count_only_what_a_browser_reports_now() {
    let fixture = Fixture::empty();
    let engine = &fixture.engine;
    fixture.act(limit(LimitKind::Website, "example.org", 30));
    let id = engine.snapshot().limits[0].limit.id.clone();
    let problem = || engine.snapshot().limits[0].problem;
    assert!(problem().unwrap().contains("no browser is connected"));
    engine.browser_connected("1:", None);
    assert!(problem().unwrap().contains("does not report"));
    // Two browsers report the same website. The time counts once.
    engine.browser_connected("2:", None);
    for _ in 0..12 {
        engine.report_activity("1:", vec![id.clone(), "unknown".into()]);
        engine.report_activity("2:", vec![id.clone()]);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    engine.report_activity("1:", vec![]);
    engine.report_activity("2:", vec![]);
    assert_eq!((problem(), engine.snapshot().limits[0].used_seconds), (None, 1));
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    engine.tick_at(now_ms());
    assert_eq!(engine.snapshot().limits[0].used_seconds, 1, "another page is in use");
    // The browser disappears without a word.
    engine.report_activity("1:", vec![id]);
    engine.browser_disconnected("1:");
    engine.browser_disconnected("2:");
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    engine.tick_at(now_ms());
    assert_eq!(engine.snapshot().limits[0].used_seconds, 1);
    assert!(problem().is_some());
}

#[tokio::test]
async fn limits_are_checked_for_mistakes() {
    let fixture = Fixture::empty();
    for (kind, target, minutes) in [
        (LimitKind::Website, "nothing", 10),
        (LimitKind::Website, "example.org", 0),
        (LimitKind::Website, "example.org", 1441),
        (LimitKind::Application, "*.exe", 10),
        (LimitKind::Application, "explorer.exe", 10),
        (LimitKind::Application, "Project-Eclipse.exe", 10),
    ] {
        assert!(fixture.engine.apply(limit(kind, target, minutes)).is_err(), "{target} {minutes}");
    }
    fixture.act(limit(LimitKind::Application, "Discord.exe", 10));
    assert!(fixture.engine.apply(limit(LimitKind::Application, "discord", 20)).is_err(), "twice");
    fixture.act(limit(LimitKind::Website, "discord.com", 20));
    assert!(fixture.engine.snapshot().limits[0].problem.is_some(), "applications are not observed");
}

// ----- Applications -----

struct Apps {
    fixture: Fixture,
    desktop: MockDesktop,
    now: std::cell::Cell<std::time::Instant>,
}

impl Apps {
    /// A session in which applications may be observed.
    async fn ready(titles: bool) -> Self {
        let fixture = Fixture::ready().await;
        fixture.settings(
            json!({ "applicationMonitoring": true, "windowTitles": titles, "assessingDisplay": "indicator" }),
        );
        Self { fixture, desktop: MockDesktop::default(), now: std::time::Instant::now().into() }
    }

    /// Shows a window for some seconds. Returns how often it was minimized.
    async fn use_app(&self, program: &str, title: &str, seconds: u32) -> usize {
        let before = self.desktop.minimized();
        for _ in 0..seconds {
            self.desktop.show(program, title);
            self.now.set(self.now.get() + std::time::Duration::from_secs(1));
            self.fixture.engine.look_and_ask(&self.desktop, self.now.get()).await;
        }
        self.desktop.minimized() - before
    }
}

#[tokio::test]
async fn applications_are_judged_by_what_the_user_does_in_them() {
    let apps = Apps::ready(true).await;
    assert_eq!(apps.use_app("Discord.exe", "good study group", 6).await, 0);
    assert_eq!(apps.fixture.factory.requests(), 1, "one question for one window");
    assert_eq!(apps.use_app("Discord.exe", "(4) good study group", 6).await, 0);
    assert_eq!(apps.fixture.factory.requests(), 1, "a counter is nothing new");
    let input = apps.fixture.factory.last_input().unwrap();
    assert_eq!((input.subject, input.host.as_str(), input.tasks.len()), (Subject::Application, "Discord", 1));

    // The same program, but something else.
    assert!(apps.use_app("Discord.exe", "bad movie night", 1).await == 0, "not judged while switching windows");
    assert!(apps.use_app("Discord.exe", "bad movie night", 5).await >= 1);
    assert_eq!(apps.fixture.factory.requests(), 2);
    let snapshot = apps.fixture.engine.snapshot();
    assert!(snapshot.restriction.as_ref().unwrap().message.contains("Discord"));
    assert_eq!((snapshot.blocked.len(), snapshot.blocked[0].application), (1, true));

    // It can be explained, for this program, session and task.
    let id = snapshot.restriction.unwrap().assessment_id.unwrap();
    let result = apps.fixture.engine.dispute("ui", &id, "because my group plans the talk").await.unwrap();
    assert_eq!(result.outcome, DisputeOutcome::Accepted);
    assert!(result.message.contains("Discord is allowed"), "{}", result.message);
    assert!(apps.fixture.engine.snapshot().restriction.is_none());
    assert_eq!(apps.use_app("Discord.exe", "bad movie night", 40).await, 0);
    apps.fixture.act(UiAction::AddTask { title: "Another".into() });
    apps.fixture.engine.check_tasks().await;
    assert!(apps.use_app("Discord.exe", "bad movie night", 5).await >= 1);
}

#[tokio::test]
async fn desktop_permissions_are_separate_and_start_switched_off() {
    let fixture = Fixture::ready().await;
    assert!(fixture.engine.snapshot().settings.page_reading_consent);
    let apps = Apps { fixture, desktop: MockDesktop::default(), now: std::time::Instant::now().into() };
    apps.fixture.act(UiAction::AddSite { list: SiteList::BlockedApps, pattern: "game.exe".into(), always: false });
    // Neither the browser permission nor the title permission alone is enough.
    apps.fixture.settings(json!({ "windowTitles": true }));
    assert_eq!(apps.use_app("game.exe", "bad", 5).await, 0);
    assert_eq!((apps.fixture.factory.requests(), apps.desktop.titles_read.lock().unwrap().len()), (0, 0));

    // Without titles only the name is known.
    apps.fixture.settings(json!({ "applicationMonitoring": true, "windowTitles": false }));
    assert_eq!(apps.use_app("tool.exe", "bad secret", 5).await, 0);
    assert_eq!(apps.fixture.factory.last_input().unwrap().page.title, "");
    assert!(apps.desktop.titles_read.lock().unwrap().is_empty());
    assert!(apps.use_app("game.exe", "", 2).await >= 1, "rules of the user need no title");

    // Applications work without permission for pages.
    apps.fixture.settings(json!({ "pageReadingConsent": false, "windowTitles": true }));
    apps.fixture.manager.step().await;
    assert_eq!(apps.fixture.manager.status().phase, AiPhase::Ready);
    assert!(apps.use_app("tool.exe", "bad", 5).await >= 1);
    assert_eq!(apps.fixture.preflight(URL).unwrap().source, Source::Fallback);

    // Withdrawing it ends everything at once.
    apps.fixture.settings(json!({ "applicationMonitoring": false }));
    let snapshot = apps.fixture.engine.snapshot();
    assert!(snapshot.restriction.is_none() && snapshot.blocked.is_empty());
    assert_eq!(apps.use_app("game.exe", "bad", 5).await, 0);
    apps.fixture.release().await;
    assert_eq!(apps.fixture.manager.status().phase, AiPhase::Idle);
}

#[tokio::test]
async fn essential_and_private_applications_stay_usable_and_unread() {
    let apps = Apps::ready(true).await;
    apps.fixture.settings(json!({ "blockNeutral": true }));
    let blocked = UiAction::AddSite { list: SiteList::BlockedApps, pattern: "taskmgr.exe".into(), always: true };
    assert!(apps.fixture.engine.apply(blocked).is_err());
    for program in ["explorer.exe", "Taskmgr.exe", "Narrator.exe", "KeePassXC.exe", "chrome.exe", "project-eclipse.exe"]
    {
        assert_eq!(apps.use_app(program, "bad", 5).await, 0, "{program}");
    }
    assert!(apps.desktop.titles_read.lock().unwrap().is_empty());
    assert_eq!(apps.fixture.factory.requests(), 0);
}

#[tokio::test]
async fn enforcement_on_the_desktop_does_not_loop() {
    let apps = Apps::ready(true).await;
    apps.fixture.act(UiAction::AddSite { list: SiteList::BlockedApps, pattern: "game".into(), always: false });
    let attention = apps.fixture.engine.attention();
    // The window comes back every second for a minute.
    let minimized = apps.use_app("game.exe", "bad", 60).await;
    assert!((3..=5).contains(&minimized), "{minimized}");
    assert_eq!(*attention.borrow(), 1, "one notice");
    assert_eq!(apps.fixture.engine.snapshot().restriction.unwrap().source, Source::Strict);
    apps.fixture.act(UiAction::StopSession {});
    assert!(apps.fixture.engine.snapshot().restriction.is_none());
    assert_eq!(apps.use_app("game.exe", "bad", 5).await, 0);
}

#[tokio::test]
async fn an_application_that_ignores_eclipse_is_reported() {
    use std::sync::atomic::Ordering::Relaxed;
    let apps = Apps::ready(false).await;
    apps.fixture.act(UiAction::AddSite { list: SiteList::BlockedApps, pattern: "game".into(), always: false });
    let message = || apps.fixture.engine.snapshot().restriction.unwrap().message;
    apps.desktop.stubborn.store(true, Relaxed);
    apps.use_app("game.exe", "", 2).await;
    assert!(!message().contains("did not react"), "{}", message());
    apps.use_app("game.exe", "", 60).await;
    assert!(message().contains("It did not react"), "{}", message());
    // One that obeys and is opened again and again is something else.
    let apps = Apps::ready(false).await;
    apps.fixture.act(UiAction::AddSite { list: SiteList::BlockedApps, pattern: "game".into(), always: false });
    for _ in 0..30 {
        apps.use_app("game.exe", "", 1).await;
        apps.use_app("explorer.exe", "", 1).await;
    }
    assert!(!apps.fixture.engine.snapshot().restriction.unwrap().message.contains("did not react"));
}

#[tokio::test]
async fn a_part_of_the_system_is_never_restricted() {
    let apps = Apps::ready(true).await;
    apps.fixture.act(UiAction::AddSite { list: SiteList::BlockedApps, pattern: "someagent".into(), always: false });
    apps.desktop.system.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(apps.use_app("SomeAgent.app", "bad", 10).await, 0);
    assert_eq!(apps.fixture.factory.requests(), 0);
}

#[tokio::test]
async fn application_limits_work_outside_sessions_and_know_only_names() {
    let fixture = Fixture::empty();
    fixture.engine.set_model_path(&gguf(&fixture.directory)).unwrap();
    fixture.settings(json!({ "applicationMonitoring": true, "windowTitles": true }));
    let apps = Apps { fixture, desktop: MockDesktop::default(), now: std::time::Instant::now().into() };
    // Nothing needs the foreground window yet.
    apps.use_app("game.exe", "bad", 3).await;
    apps.fixture.act(limit(LimitKind::Application, "game.exe", 1));
    apps.use_app("editor.exe", "bad", 10).await;
    assert_eq!(apps.fixture.engine.snapshot().limits[0].used_seconds, 0);
    assert_eq!(apps.use_app("Game.exe", "bad", 55).await, 0);
    let used = apps.fixture.engine.snapshot().limits[0].used_seconds;
    assert!((53..=55).contains(&used), "{used}");
    assert!(apps.use_app("Game.exe", "bad", 10).await >= 1);
    let snapshot = apps.fixture.engine.snapshot();
    assert!(snapshot.limits[0].used_up);
    assert_eq!(snapshot.restriction.unwrap().source, Source::Limit);
    assert!(apps.desktop.titles_read.lock().unwrap().is_empty());
    apps.fixture.manager.step().await;
    assert_eq!((apps.fixture.factory.starts(), apps.fixture.factory.requests()), (0, 0), "AI is not involved");
}

#[tokio::test]
async fn a_waiting_schedule_covers_applications_too() {
    if all_day_is_over() {
        return;
    }
    let fixture = Fixture::empty();
    fixture.settings(json!({ "applicationMonitoring": true }));
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    let apps = Apps { fixture, desktop: MockDesktop::default(), now: std::time::Instant::now().into() };
    assert_eq!(apps.use_app("game.exe", "", 1).await, 1);
    assert_eq!(apps.fixture.engine.snapshot().restriction.unwrap().source, Source::Gate);
    for program in ["taskmgr.exe", "explorer.exe", "chrome.exe", "keepass.exe"] {
        assert_eq!(apps.use_app(program, "", 2).await, 0, "{program}");
    }
    apps.fixture.act(UiAction::AddTask { title: "Study".into() });
    assert!(apps.fixture.engine.snapshot().session.is_some());
    assert_eq!(apps.use_app("game.exe", "", 5).await, 0, "without AI only explicit rules apply");
}

// ----- The borders of a session -----

#[tokio::test]
async fn a_late_answer_about_a_task_changes_nothing() {
    for change in ["cancel", "edit", "remove", "ai off"] {
        let fixture = Fixture::empty();
        fixture.engine.set_model_path(&gguf(&fixture.directory)).unwrap();
        fixture.act(UiAction::AddTask { title: "Study".into() });
        fixture.act(UiAction::StartSession { minutes: 25 });
        fixture.manager.step().await;
        fixture.factory.set_task_delay(std::time::Duration::from_millis(80));
        let id = fixture.engine.snapshot().tasks[0].id.clone();
        let engine = fixture.engine.clone();
        let running = tokio::spawn(async move { engine.check_tasks().await });
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert_eq!(fixture.factory.task_checks(), 1, "the check is running");
        fixture.factory.set_task_delay(std::time::Duration::ZERO);
        match change {
            "cancel" => fixture.act(UiAction::StopSession {}),
            // The mock would accept the old title.
            "edit" => fixture.act(UiAction::UpdateTask {
                id,
                title: Some("unclear".into()),
                active: None,
                done: None,
                summary: None,
            }),
            "remove" => fixture.act(UiAction::RemoveTask { id }),
            _ => fixture.settings(json!({ "aiEnabled": false })),
        }
        running.await.unwrap();
        let snapshot = fixture.engine.snapshot();
        assert_eq!(snapshot.session.is_some(), change == "ai off", "{change}");
        let check = snapshot.tasks.first().map(|task| task.check);
        let expected = match change {
            "cancel" => Some(TaskCheck::Unchecked),
            "edit" => Some(TaskCheck::Unclear),
            "remove" => None,
            _ => Some(TaskCheck::NotChecked),
        };
        assert_eq!(check, expected, "{change}");
    }
}

#[tokio::test]
async fn a_late_answer_about_an_application_changes_nothing() {
    for change in ["stop", "permission", "title", "other window"] {
        let apps = Apps::ready(true).await;
        apps.fixture.factory.set_delay(std::time::Duration::from_millis(80));
        apps.desktop.show("tool.exe", "bad things");
        let start = apps.now.get();
        let after = |seconds| start + std::time::Duration::from_secs(seconds);
        apps.fixture.engine.look_and_ask(&apps.desktop, start).await;
        let question = apps.fixture.engine.look_and_ask(&apps.desktop, after(3));
        let interruption = async {
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            match change {
                "stop" => apps.fixture.act(UiAction::StopSession {}),
                "permission" => apps.fixture.settings(json!({ "applicationMonitoring": false })),
                "title" => apps.fixture.settings(json!({ "windowTitles": false })),
                _ => {
                    apps.desktop.show("explorer.exe", "");
                    apps.fixture.engine.look_and_ask(&apps.desktop, after(4)).await;
                }
            }
        };
        tokio::join!(question, interruption);
        assert_eq!(apps.fixture.factory.requests(), 1, "{change}: it was asked");
        assert_eq!(apps.desktop.minimized(), 0, "{change}");
        let snapshot = apps.fixture.engine.snapshot();
        assert!(snapshot.restriction.is_none() && snapshot.blocked.is_empty(), "{change}");
        assert_eq!(snapshot.cached_decisions, 0, "{change}");
    }
}

#[tokio::test]
async fn ordinary_use_never_reaches_the_model() {
    let apps = Apps::ready(true).await;
    let (fixture, factory) = (&apps.fixture, &apps.fixture.factory);
    fixture.act(limit(LimitKind::Website, "example.org", 30));
    fixture.act(limit(LimitKind::Application, "game.exe", 30));
    fixture.act(UiAction::StopSession {});
    fixture.release().await;
    let counts = || (factory.starts(), factory.requests(), factory.task_checks());
    let before = counts();
    let titles = apps.desktop.titles_read.lock().unwrap().len();
    for number in 0..5 {
        let url = format!("https://example.org/{number}");
        assert_eq!(fixture.preflight(&url).unwrap().source, Source::Inactive);
        assert_eq!(fixture.assess(&url, "bad").await.source, Source::Inactive);
        apps.use_app("game.exe", "bad", 4).await;
        apps.use_app("tool.exe", "bad", 4).await;
        fixture.act(UiAction::AddTask { title: format!("Task number {number}") });
        fixture.engine.check_tasks().await;
        fixture.engine.tick_at(now_ms());
        fixture.manager.step().await;
    }
    assert_eq!(counts(), before);
    assert_eq!(apps.desktop.titles_read.lock().unwrap().len(), titles);
    assert_eq!((fixture.manager.status().phase, apps.desktop.minimized()), (AiPhase::Idle, 0));
    assert_eq!(fixture.engine.snapshot().cached_decisions, 0);
}

#[tokio::test]
async fn limits_and_starts_that_cannot_be_saved_are_refused() {
    let fixture = Fixture::empty();
    fixture.act(UiAction::AddTask { title: "Study".into() });
    fixture.act(limit(LimitKind::Website, "example.org", 30));
    let engine = reopen_with_usage(&fixture, 30 * 60);
    let id = engine.snapshot().limits[0].limit.id.clone();
    let disk = FullDisk::new(&fixture, "state.tmp");
    for action in [
        limit(LimitKind::Website, "other.example", 30),
        UiAction::RemoveLimit { id: id.clone() },
        UiAction::StartSession { minutes: 10 },
        UiAction::SaveSchedule { schedule: all_day() },
    ] {
        assert!(engine.apply(action.clone()).is_err(), "{action:?}");
    }
    let snapshot = engine.snapshot();
    assert_eq!((snapshot.limits.len(), snapshot.limits[0].used_up), (1, true));
    assert!(snapshot.session.is_none() && snapshot.gate.is_none() && snapshot.schedules.is_empty());
    drop(disk);
    // A removed limit leaves no counter behind.
    engine.apply(UiAction::RemoveLimit { id: id.clone() }).unwrap();
    let file = std::fs::read_to_string(fixture.directory.path().join("usage.json")).unwrap_or_default();
    assert!(!file.contains(&id));
}

#[tokio::test]
async fn a_browser_without_its_extension_is_restricted_in_and_outside_sessions() {
    let apps = Apps::ready(false).await;
    let engine = &apps.fixture.engine;
    let restricted = || engine.snapshot().restriction.map(|last| (last.source, last.browser, last.assessment_id));
    // The start of a browser takes a moment.
    assert_eq!(apps.use_app("msedge.exe", "", 20).await, 0);
    assert!(apps.use_app("msedge.exe", "", 2).await >= 1);
    assert_eq!(restricted(), Some((Source::Browser, Some("edge"), None)));
    // Other programs and connected browsers are not affected.
    engine.browser_connected("1:", Some("chrome"));
    assert_eq!(apps.use_app("chrome.exe", "", 30).await, 0);
    assert_eq!(apps.use_app("editor.exe", "", 5).await, 0);
    // A new start of the browser gets its own time.
    apps.desktop.process.store(7, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(apps.use_app("msedge.exe", "", 15).await, 0);
    assert!(apps.use_app("msedge.exe", "", 10).await >= 1);
    // Everything is normal again as soon as the extension answers.
    engine.browser_connected("2:", Some("edge"));
    assert_eq!(restricted(), None);
    assert_eq!(apps.use_app("msedge.exe", "", 10).await, 0);

    // Without a session, the same rules apply.
    apps.fixture.act(UiAction::StopSession {});
    assert_eq!(apps.use_app("msedge.exe", "", 10).await, 0);
    assert_eq!(apps.use_app("vivaldi.exe", "", 20).await, 0);
    assert!(apps.use_app("vivaldi.exe", "", 5).await >= 1);
    assert_eq!(restricted(), Some((Source::Browser, Some("vivaldi"), None)));
    assert_eq!(apps.use_app("editor.exe", "bad", 10).await, 0, "ordinary programs are free");
    // Quitting Eclipse always ends it.
    engine.close().await;
    assert_eq!(apps.use_app("vivaldi.exe", "", 60).await, 0);
}

#[tokio::test]
async fn an_extension_that_worked_before_gets_two_minutes_to_reconnect() {
    let apps = Apps::ready(false).await;
    let engine = &apps.fixture.engine;
    engine.set_installed_browsers(vec!["edge"]);
    let state = || engine.snapshot().browsers[0].state;
    assert_eq!(state(), BrowserState::NotInstalled);
    engine.browser_connected("1:", Some("edge"));
    assert_eq!(state(), BrowserState::Connected);
    engine.browser_disconnected("1:");
    assert_eq!(state(), BrowserState::Disconnected);
    assert_eq!(apps.use_app("msedge.exe", "", 119).await, 0);
    apps.now.set(std::time::Instant::now());
    engine.browser_connected("2:", Some("edge"));
    assert_eq!(apps.use_app("msedge.exe", "", 2).await, 0);
    engine.browser_disconnected("2:");
    assert_eq!(apps.use_app("msedge.exe", "", 119).await, 0, "the time begins again");
    assert!(apps.use_app("msedge.exe", "", 5).await >= 1);
    // It is remembered after a restart.
    assert_eq!(reopen(&apps.fixture).snapshot().browsers.len(), 0, "not looked for yet");
    let reopened = reopen(&apps.fixture);
    reopened.set_installed_browsers(vec!["edge", "firefox"]);
    let states: Vec<_> = reopened.snapshot().browsers.iter().map(|browser| browser.state).collect();
    assert_eq!(states, [BrowserState::Disconnected, BrowserState::NotInstalled]);
}

#[tokio::test]
async fn a_browser_whose_private_windows_are_not_covered_is_incomplete() {
    let apps = Apps::ready(false).await;
    let engine = &apps.fixture.engine;
    engine.browser_connected("1:", Some("chrome"));
    engine.set_incognito_access("1:", false);
    let snapshot = engine.snapshot();
    assert_eq!((snapshot.browsers[0].state, snapshot.browsers[0].restricted), (BrowserState::Incomplete, true));
    assert_eq!(apps.use_app("chrome.exe", "", 20).await, 0);
    assert!(apps.use_app("chrome.exe", "", 5).await >= 1);
    assert!(engine.snapshot().restriction.unwrap().message.contains("Incognito"));
    // Chrome restarts the extension when the user allows it.
    apps.fixture.act(UiAction::SetUpBrowser { id: "chrome".into() });
    engine.browser_disconnected("1:");
    engine.browser_connected("2:", Some("chrome"));
    engine.set_incognito_access("2:", true);
    let snapshot = engine.snapshot();
    assert_eq!((snapshot.browsers[0].state, snapshot.browsers[0].setup_seconds), (BrowserState::Connected, None));
    assert_eq!(apps.use_app("chrome.exe", "", 60).await, 0);
}

#[tokio::test]
async fn a_restricted_browser_can_be_opened_three_times_for_a_setup() {
    let apps = Apps::ready(false).await;
    let engine = &apps.fixture.engine;
    engine.set_installed_browsers(vec!["firefox"]);
    let status = || engine.snapshot().browsers[0].clone();
    let open = || engine.apply(UiAction::SetUpBrowser { id: "firefox".into() });
    let minute = 60_000;
    assert!(apps.use_app("firefox.exe", "", 25).await >= 1);
    for left in [2, 1, 0] {
        open().unwrap();
        open().unwrap(); // While it is open, nothing more is used up.
        assert!(engine.snapshot().restriction.is_none());
        assert_eq!((status().passes_left, status().restricted), (left, false));
        assert!((590..=600).contains(&status().setup_seconds.unwrap()));
        assert_eq!(apps.use_app("firefox.exe", "", 60).await, 0, "time to install the extension");
        assert!(apps.use_app("msedge.exe", "", 25).await >= 1, "only for the one that was chosen");
        engine.age_browser_passes(10 * minute);
        assert!(apps.use_app("firefox.exe", "", 40).await >= 1, "the time is limited");
    }
    assert!(open().unwrap_err().contains("24 hours"));
    assert!(status().passes_again.is_some() && status().restricted);
    // Neither a restart nor 23 hours change that.
    assert!(reopen(&apps.fixture).apply(UiAction::SetUpBrowser { id: "firefox".into() }).is_err());
    engine.age_browser_passes(23 * 60 * minute);
    assert!(open().is_err());
    // The extension itself always works at once.
    engine.browser_connected("1:", Some("firefox"));
    assert_eq!(apps.use_app("firefox.exe", "", 60).await, 0);
    engine.browser_disconnected("1:");
    engine.age_browser_passes(60 * minute);
    open().unwrap();
    assert_eq!(status().passes_left, 2);
    assert!(engine.apply(UiAction::SetUpBrowser { id: "notepad".into() }).is_err());
}

#[tokio::test]
async fn eclipse_does_not_guess_about_browsers() {
    let apps = Apps::ready(false).await;
    let engine = &apps.fixture.engine;
    // This connection may belong to any browser that has an extension.
    engine.browser_connected("1:", None);
    assert_eq!(apps.use_app("vivaldi.exe", "", 200).await, 0);
    assert!(apps.use_app("safari", "", 2).await >= 1, "there is no extension for this one");
    assert!(engine.snapshot().restriction.unwrap().message.contains("does not support Safari"));
    apps.fixture.act(UiAction::SetUpBrowser { id: "safari".into() });
    assert_eq!(apps.use_app("safari", "", 60).await, 0, "time to get another browser");
    engine.browser_disconnected("1:");
    // Before the user agreed, Eclipse does not know what is in front.
    apps.fixture.settings(json!({ "applicationMonitoring": false }));
    assert_eq!(apps.use_app("vivaldi.exe", "", 60).await, 0);
}

#[tokio::test]
async fn an_extension_that_stops_answering_counts_as_missing() {
    let apps = Apps::ready(false).await;
    let engine = &apps.fixture.engine;
    engine.browser_connected("1:", Some("brave"));
    assert_eq!(apps.use_app("brave.exe", "", 165).await, 0);
    assert!(apps.use_app("brave.exe", "", 30).await >= 1);
    assert!(engine.snapshot().restriction.is_some());
    engine.browser_disconnected("1:");
    engine.browser_connected("2:", Some("brave"));
    assert!(engine.snapshot().restriction.is_none());
}

#[tokio::test]
async fn private_windows_are_reported_for_each_browser() {
    let fixture = Fixture::empty();
    let engine = &fixture.engine;
    engine.browser_connected("1:", Some("chrome"));
    engine.browser_connected("2:", Some("edge"));
    engine.set_incognito_access("1:", true);
    assert_eq!(engine.snapshot().incognito_access, Some(true));
    engine.set_incognito_access("2:", false);
    let snapshot = engine.snapshot();
    let access: Vec<_> = snapshot.browsers.iter().map(|browser| (browser.id, browser.private_access)).collect();
    assert_eq!(access, [("chrome", Some(true)), ("edge", Some(false))]);
    assert_eq!(snapshot.incognito_access, Some(false));
    engine.browser_disconnected("2:");
    assert_eq!(engine.snapshot().incognito_access, Some(true));
}

#[tokio::test]
async fn an_accepted_page_can_be_kept_for_one_task_only() {
    let fixture = Fixture::ready().await;
    let snapshot = || fixture.engine.snapshot();
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    fixture.engine.dispute("d", &id, "because").await.unwrap();
    let task = snapshot().tasks[0].clone();
    assert_eq!((task.sessions, task.last_used.is_some()), (1, true));
    assert!(task.exceptions.is_empty(), "nothing is kept without a decision of the user");
    let granted = snapshot().overrides[0].id.clone();
    fixture.act(UiAction::KeepOverride { id: granted, task: task.id.clone() });
    assert_eq!(snapshot().tasks[0].exceptions[0].host, "example.org");

    // In another session, even with a second task.
    fixture.act(UiAction::StopSession {});
    assert!(fixture.preflight(URL).is_none_or(|decision| decision.source != Source::Override));
    fixture.act(UiAction::AddTask { title: "Second".into() });
    fixture.act(UiAction::AddTask { title: "Study biology".into() });
    fixture.start(60).await;
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Override);
    assert!(fixture.preflight("https://example.org/other").is_none());
    // Not when only the other task is current.
    let act = |active| UiAction::UpdateTask {
        id: task.id.clone(),
        title: None,
        active: Some(active),
        done: None,
        summary: None,
    };
    fixture.act(act(false));
    assert!(fixture.preflight(URL).is_none());
    fixture.act(act(true));
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Override);
    // The user's own rules stay stronger.
    // As a private website it is another subject, without this exception.
    fixture.act(UiAction::AddSite { list: SiteList::Privacy, pattern: "example.org".into(), always: false });
    assert!(fixture.preflight(URL).is_none());
    fixture.act(UiAction::RemoveSite { list: SiteList::Privacy, pattern: "example.org".into() });

    // Another task under the same entry starts without exceptions.
    let rename = |title: &str| UiAction::UpdateTask {
        id: task.id.clone(),
        title: Some(title.into()),
        active: None,
        done: None,
        summary: Some("  Chapter 4,\n exam in May ".into()),
    };
    fixture.act(rename("STUDY biology"));
    let renamed = || snapshot().tasks.into_iter().find(|other| other.id == task.id).unwrap();
    assert_eq!(renamed().exceptions.len(), 1);
    assert_eq!(renamed().summary, "Chapter 4, exam in May");
    fixture.act(rename("Plan a holiday"));
    assert!(renamed().exceptions.is_empty());
}

#[tokio::test]
async fn an_answer_without_ai_or_from_a_private_page_cannot_be_kept() {
    let fixture = Fixture::ready().await;
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    fixture.factory.script(Script::Raw("nonsense".into()));
    fixture.engine.dispute("d", &id, "because").await.unwrap();
    let snapshot = fixture.engine.snapshot();
    let (granted, task) = (snapshot.overrides[0].clone(), snapshot.tasks[0].id.clone());
    assert!(granted.provisional);
    assert!(fixture.engine.apply(UiAction::KeepOverride { id: granted.id, task }).is_err());

    let fixture = Fixture::ready().await;
    let id = fixture.incognito("1:tab", URL, "bad").await.assessment_id.unwrap();
    let before = fixture.engine.snapshot().tasks;
    fixture.engine.dispute("1:tab:d", &id, "because").await.unwrap();
    let task = before[0].id.clone();
    assert!(fixture.engine.apply(UiAction::KeepOverride { id, task }).is_err());
    assert_eq!(fixture.engine.snapshot().tasks, before, "the history of tasks knows nothing about it");
}

impl Apps {
    fn indicator(&self) -> Option<(String, bool)> {
        self.fixture.engine.indicator().borrow().clone().map(|shown| (shown.text, shown.checking))
    }

    fn after(&self, seconds: u32) -> std::time::Instant {
        self.now.set(self.now.get() + std::time::Duration::from_secs(seconds.into()));
        self.now.get()
    }

    /// Looks while the check runs, and returns what was shown during it and afterwards.
    async fn shown_during_check(&self) -> (Option<(String, bool)>, Option<(String, bool)>) {
        let check = self.fixture.engine.look_and_ask(&self.desktop, self.after(3));
        let look = async {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            self.indicator()
        };
        let (_, during) = tokio::join!(check, look);
        (during, self.indicator())
    }
}

const SHORT: std::time::Duration = std::time::Duration::from_millis(60);

#[tokio::test]
async fn the_indicator_follows_the_check_of_an_application() {
    let apps = Apps::ready(true).await;
    apps.fixture.factory.set_delay(SHORT);
    assert_eq!(apps.indicator(), None, "monitoring alone shows nothing");
    for (title, minimized) in [("bad things", 1), ("good things", 0)] {
        apps.desktop.show("steam.exe", title);
        apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(1)).await;
        assert_eq!(apps.indicator(), None, "not before the check begins");
        let (during, afterwards) = apps.shown_during_check().await;
        assert_eq!(during, Some(("Evaluating Steam…".into(), true)));
        assert_eq!(afterwards, None, "gone as soon as there is a decision");
        let before = apps.desktop.minimized();
        apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(1)).await;
        assert_eq!(apps.desktop.minimized() - before, minimized, "{title}: the decision is enforced");
    }
    // Known applications are neither asked about nor announced again.
    let requests = apps.fixture.factory.requests();
    let mut indicator = apps.fixture.engine.indicator();
    indicator.borrow_and_update();
    for _ in 0..3 {
        apps.use_app("steam.exe", "good things", 4).await;
        apps.use_app("explorer.exe", "", 2).await;
        apps.use_app("chrome.exe", "", 2).await;
    }
    assert_eq!(apps.fixture.factory.requests(), requests);
    assert!(!indicator.has_changed().unwrap(), "it never appeared");
}

#[tokio::test]
async fn the_indicator_ends_with_a_cancelled_check() {
    for change in ["other window", "stop", "permission", "no window"] {
        let apps = Apps::ready(true).await;
        apps.fixture.factory.set_delay(std::time::Duration::from_millis(300));
        apps.desktop.show("steam.exe", "bad things");
        apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(1)).await;
        let check = apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(3));
        let interruption = async {
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            assert!(apps.indicator().is_some_and(|(_, checking)| checking), "{change}");
            match change {
                "stop" => apps.fixture.act(UiAction::StopSession {}),
                "permission" => apps.fixture.settings(json!({ "applicationMonitoring": false })),
                "no window" => *apps.desktop.current.lock().unwrap() = None,
                _ => apps.desktop.show("explorer.exe", ""),
            }
            apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(1)).await;
            assert_eq!(apps.indicator(), None, "{change}");
        };
        tokio::join!(check, interruption);
        assert_eq!(apps.indicator(), None, "{change}: the late end shows nothing");
        assert_eq!(apps.desktop.minimized(), 0, "{change}");
        assert_eq!(apps.fixture.engine.snapshot().cached_decisions, 0, "{change}");
    }
}

#[tokio::test]
async fn a_failed_check_of_an_application_is_explained_and_repeated_later() {
    let apps = Apps::ready(true).await;
    apps.fixture.factory.set_delay(SHORT);
    apps.fixture.factory.script(Script::Raw("nonsense".into()));
    apps.desktop.show("steam.exe", "bad things");
    apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(1)).await;
    let (during, afterwards) = apps.shown_during_check().await;
    assert!(during.unwrap().1);
    assert_eq!(afterwards, Some(("Steam was not checked. The model gave no valid answer.".into(), false)));
    assert_eq!(apps.fixture.engine.snapshot().cached_decisions, 0, "a failure is not a decision");
    apps.now.set(std::time::Instant::now());
    apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(8)).await;
    assert_eq!(apps.indicator(), None, "the message ends by itself");
    assert_eq!((apps.desktop.minimized(), apps.fixture.factory.requests()), (0, 1), "it stays usable");
    apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(30)).await;
    assert_eq!(apps.fixture.factory.requests(), 2);
    apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(1)).await;
    assert_eq!(apps.desktop.minimized(), 1, "the second check succeeded");
}

#[tokio::test]
async fn without_ai_the_user_learns_that_applications_are_not_checked() {
    let apps = Apps::ready(true).await;
    apps.fixture.factory.crash();
    apps.fixture.manager.step().await;
    assert_eq!(apps.fixture.manager.status().phase, AiPhase::Failed);
    assert_eq!(apps.use_app("steam.exe", "bad things", 4).await, 0);
    let (text, checking) = apps.indicator().unwrap();
    assert!(text.starts_with("Steam was not checked. AI is not available") && !checking, "{text}");
    apps.use_app("steam.exe", "bad things", 8).await;
    assert_eq!(apps.indicator(), None);
    apps.use_app("explorer.exe", "", 2).await;
    apps.use_app("steam.exe", "bad things", 4).await;
    assert_eq!(apps.indicator(), None, "not again for the same application");
    // It is checked as soon as AI is back.
    apps.fixture.act(UiAction::RetryAi {});
    apps.fixture.manager.step().await;
    assert_eq!(apps.use_app("steam.exe", "bad things", 4).await, 1);
}

#[tokio::test]
async fn switching_quickly_starts_no_check_and_shows_nothing() {
    let apps = Apps::ready(true).await;
    let mut indicator = apps.fixture.engine.indicator();
    indicator.borrow_and_update();
    for number in 0..30 {
        apps.use_app(&format!("tool{}.exe", number % 6), "bad things", 1).await;
    }
    assert_eq!((apps.fixture.factory.requests(), apps.desktop.minimized()), (0, 0));
    assert!(!indicator.has_changed().unwrap());
}

// ----- Applications are judged by the current task -----

const EDITOR: &str = "main.cpp - Project Eclipse - Visual Studio Code";

fn answer(label: &str) -> Script {
    Script::Raw(format!(r#"{{"classification":"{label}"}}"#))
}

impl Apps {
    async fn set_task(&self, title: &str) {
        let known = self.fixture.engine.snapshot().tasks;
        self.fixture.act(UiAction::AddTask { title: title.into() });
        for task in known {
            self.fixture.act(UiAction::RemoveTask { id: task.id });
        }
        self.fixture.engine.check_tasks().await;
    }

    fn outcome(&self) -> Option<String> {
        self.fixture.engine.snapshot().application_check.map(|check| check.text)
    }
}

#[tokio::test]
async fn the_model_learns_the_task_the_name_the_file_and_the_title() {
    let apps = Apps::ready(true).await;
    apps.set_task("Writing emails").await;
    *apps.desktop.name.lock().unwrap() = Some("Visual Studio Code".into());
    apps.fixture.factory.script(answer("UNPRODUCTIVE"));
    assert!(apps.use_app("Code.exe", EDITOR, 5).await >= 1);
    let input = apps.fixture.factory.last_input().unwrap();
    assert_eq!(input.tasks, ["Writing emails"]);
    assert_eq!((input.host.as_str(), input.program.as_str()), ("Visual Studio Code", "Code.exe"));
    assert_eq!(input.page.title, EDITOR);
    // The window of Eclipse uses the same name.
    let snapshot = apps.fixture.engine.snapshot();
    let restriction = snapshot.restriction.unwrap();
    assert_eq!(restriction.name, "Visual Studio Code");
    assert_eq!(restriction.message, "Visual Studio Code does not seem to help with your current tasks.");
    assert_eq!((snapshot.blocked[0].host.as_str(), apps.outcome()), ("Visual Studio Code", None));

    // Without a name, a title or both, the file name remains.
    *apps.desktop.name.lock().unwrap() = None;
    apps.fixture.settings(json!({ "windowTitles": false }));
    apps.use_app("GitHubDesktop.exe", "bad", 5).await;
    let input = apps.fixture.factory.last_input().unwrap();
    assert_eq!((input.host.as_str(), input.program.as_str()), ("Githubdesktop", "GitHubDesktop.exe"));
    assert_eq!(input.page.title, "");
}

#[tokio::test]
async fn a_decision_about_an_application_belongs_to_the_task() {
    let apps = Apps::ready(true).await;
    apps.set_task("Writing Python code").await;
    apps.fixture.factory.script(answer("PRODUCTIVE"));
    assert_eq!(apps.use_app("Code.exe", EDITOR, 6).await, 0);
    assert_eq!((apps.outcome().as_deref(), apps.fixture.factory.requests()), (Some("Code fits your tasks."), 1));

    // The same window stays in front while the task changes.
    apps.set_task("Writing emails").await;
    assert_eq!(apps.outcome(), None, "it was about the earlier task");
    apps.fixture.factory.script(answer("UNPRODUCTIVE"));
    assert!(apps.use_app("Code.exe", EDITOR, 6).await >= 1);
    assert_eq!(apps.fixture.factory.requests(), 2);
    assert_eq!(apps.fixture.factory.last_input().unwrap().tasks, ["Writing emails"]);

    // Both decisions are kept, each for its task, and another file is a new question.
    apps.set_task("Writing Python code").await;
    assert_eq!((apps.use_app("Code.exe", EDITOR, 6).await, apps.fixture.factory.requests()), (0, 2));
    apps.set_task("Writing emails").await;
    assert!(apps.use_app("Code.exe", EDITOR, 40).await >= 1);
    assert_eq!(apps.fixture.factory.requests(), 2);
    apps.use_app("Code.exe", "reply to Ms Rivera.txt - Visual Studio Code", 5).await;
    assert_eq!(apps.fixture.factory.requests(), 3);

    // Nothing of it survives the session.
    apps.fixture.act(UiAction::StopSession {});
    assert_eq!((apps.fixture.engine.snapshot().cached_decisions, apps.outcome()), (0, None));
}

#[tokio::test]
async fn an_open_application_says_why_it_is_open() {
    let apps = Apps::ready(false).await;
    // Unclear: said once next to the application, and in the window.
    apps.use_app("Slack.exe", "", 4).await;
    assert_eq!(
        apps.indicator(),
        Some(("Uncertain: Eclipse could not tell how Slack helps with your task, so it stays open.".into(), false))
    );
    assert!(apps.outcome().unwrap().starts_with("Uncertain"));
    // A fitting one says so only in the window.
    apps.fixture.factory.script(answer("PRODUCTIVE"));
    apps.use_app("Code.exe", "", 5).await;
    assert_eq!((apps.indicator(), apps.outcome().as_deref()), (None, Some("Code fits your tasks.")));
    // Failed checks are neither.
    tokio::time::pause(); // So that the limit of the check passes at once.
    for (script, reason) in [
        (Script::Raw("PRODUCTIVE".into()), "The model gave no valid answer."),
        (Script::Fail, "The assessment failed."),
        (Script::Hang, "The assessment took too long."),
    ] {
        apps.fixture.factory.script(script);
        let program = format!("tool{}.exe", reason.len());
        assert_eq!(apps.use_app(&program, "", 4).await, 0);
        let expected = format!("Tool{} was not checked. {reason}", reason.len());
        assert_eq!(apps.outcome(), Some(expected));
    }
    // With the permission withdrawn, nothing about applications remains.
    apps.fixture.settings(json!({ "applicationMonitoring": false }));
    assert_eq!(apps.outcome(), None);
}

#[tokio::test]
async fn without_a_clear_task_applications_are_open_but_not_silently() {
    let apps = Apps::ready(true).await;
    apps.set_task("something unclear").await;
    assert_eq!(apps.use_app("Code.exe", EDITOR, 5).await, 0);
    assert_eq!(apps.fixture.factory.requests(), 0);
    assert!(apps.outcome().unwrap().starts_with("Code was not checked. Your task is not clear yet."));
    // Confirming it is enough. The window is still the same.
    let id = apps.fixture.engine.snapshot().tasks[0].id.clone();
    apps.fixture.act(UiAction::ConfirmTask { id });
    apps.fixture.manager.step().await;
    apps.fixture.factory.script(answer("UNPRODUCTIVE"));
    // Only now the title may be read, so the window is new.
    assert!(apps.use_app("Code.exe", EDITOR, 5).await >= 1);
}

#[tokio::test]
async fn a_title_that_never_rests_does_not_prevent_the_check() {
    let apps = Apps::ready(true).await;
    // A spinner is not a new title.
    for spinner in ["⠋", "⠙", "⠹", "⠸"] {
        apps.use_app("WindowsTerminal.exe", &format!("{spinner} bad build"), 1).await;
    }
    assert_eq!((apps.desktop.minimized(), apps.fixture.factory.requests()), (1, 1));
    // Another title every second: the name decides, with one question.
    for step in 0..20u8 {
        let title = format!("good part {}", char::from(b'a' + step));
        if step == 0 {
            apps.fixture.factory.script(answer("UNPRODUCTIVE"));
        }
        apps.use_app("player.exe", &title, 1).await;
    }
    assert_eq!(apps.fixture.factory.last_input().unwrap().page.title, "");
    assert_eq!(apps.fixture.factory.requests(), 2);
    assert!(apps.desktop.minimized() >= 2);
}

/// From a real window in front to the minimized window, with the simulated model. Whether
/// Windows gives a window of a test the focus depends on the computer.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn an_unrelated_window_is_really_minimized() {
    use std::time::{Duration, Instant};
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, IsIconic, IsWindow, PeekMessageW, SetForegroundWindow, SetWindowTextW,
        ShowWindow, PM_REMOVE, SW_RESTORE, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };
    let (sender, receiver) = std::sync::mpsc::channel();
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    // SAFETY: the window belongs to this thread, which handles its messages until the end.
    let thread = std::thread::spawn(move || unsafe {
        let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
        let none = WINDOW_EX_STYLE(0);
        let window =
            CreateWindowExW(none, w!("STATIC"), w!("good start"), style, 0, 0, 300, 200, None, None, None, None)
                .unwrap();
        sender.send(window.0 as isize).unwrap();
        while stopped.try_recv().is_err() {
            let mut message = Default::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let id = receiver.recv().unwrap();
    let window = move || windows::Win32::Foundation::HWND(id as *mut _);
    let desktop = eclipse_core::platform::desktop().unwrap();
    let in_front = || desktop.foreground().is_some_and(|front| front.window == id);
    for _ in 0..10 {
        if in_front() {
            break;
        }
        // SAFETY: the window exists until the thread is told to stop.
        let _ = unsafe { SetForegroundWindow(window()) };
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    if !in_front() {
        println!("NOT TESTED: this computer does not give the test window the focus.");
        stop.send(()).unwrap();
        thread.join().unwrap();
        return;
    }
    let fixture = Fixture::ready().await;
    fixture.settings(json!({ "applicationMonitoring": true, "windowTitles": true }));
    let watch = tokio::spawn(fixture.engine.clone().monitor(desktop.clone()));
    // SAFETY: as above, here and below.
    let minimized = || unsafe { IsIconic(window()) }.as_bool();
    let wait = |seconds| Instant::now() + Duration::from_secs(seconds);
    let limit = wait(15);
    while fixture.engine.snapshot().application_check.is_none() && Instant::now() < limit {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(fixture.engine.snapshot().application_check.unwrap().text.ends_with("fits your tasks."));
    assert!(!minimized(), "a fitting window stays");
    for round in 0..2 {
        if round == 0 {
            unsafe { SetWindowTextW(window(), w!("bad movie night")) }.unwrap();
        } else {
            // The user opens it again.
            let _ = unsafe { ShowWindow(window(), SW_RESTORE) };
            let _ = unsafe { SetForegroundWindow(window()) };
        }
        let limit = wait(15);
        while !minimized() {
            assert!(Instant::now() < limit, "round {round}: the window was not minimized");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    let snapshot = fixture.engine.snapshot();
    assert!(snapshot.restriction.unwrap().message.contains("does not seem to help"));
    assert!(snapshot.blocked[0].application && snapshot.blocked[0].title == "bad movie night");
    assert!(unsafe { IsWindow(Some(window())) }.as_bool(), "it still exists");
    println!("TESTED: a real window was left open, minimized and minimized again.");
    watch.abort();
    stop.send(()).unwrap();
    thread.join().unwrap();
}

// ----- Tasks from the chatbar -----

impl Fixture {
    fn declare(&self, title: &str, minutes: Option<u32>) {
        self.act(UiAction::DeclareTask { title: title.into(), minutes });
    }

    async fn think(&self) {
        self.manager.step().await;
        self.engine.check_tasks().await;
    }

    /// Whether the last declaration was accepted, and why not.
    fn verdict(&self) -> (bool, String) {
        let verdict = self.engine.snapshot().verdict.expect("an answer");
        (verdict.accepted, verdict.message)
    }

    fn current(&self) -> Vec<String> {
        let tasks = self.engine.snapshot().tasks;
        tasks.into_iter().filter(|task| task.is_current()).map(|task| task.title).collect()
    }
}

/// With everything allowed and a model, but nothing declared.
fn agreed() -> Fixture {
    let fixture = Fixture::empty();
    fixture.engine.set_model_path(&gguf(&fixture.directory)).unwrap();
    fixture.act(UiAction::FinishOnboarding { consent: true });
    fixture
}

#[tokio::test]
async fn a_declared_task_starts_a_session_once_it_is_accepted() {
    let fixture = agreed();
    fixture.declare("Study biology", Some(25));
    let snapshot = fixture.engine.snapshot();
    assert!(snapshot.checking_task && snapshot.session.is_none() && snapshot.verdict.is_none());
    fixture.think().await;
    let session = fixture.engine.snapshot().session.unwrap();
    assert_eq!(session.ends_at.unwrap() - session.started_at, 25 * 60_000);
    assert_eq!(fixture.verdict(), (true, String::new()));
    assert!(!fixture.engine.snapshot().checking_task);
    assert!(fixture.engine.apply(UiAction::DeclareTask { title: "study BIOLOGY".into(), minutes: None }).is_err());

    // A task without a duration uses the default. Nothing of an accepted task is asked again.
    fixture.act(UiAction::StopSession {});
    fixture.settings(json!({ "defaultSessionMinutes": 5 }));
    let checks = fixture.factory.task_checks();
    fixture.declare("Study biology", None);
    let session = fixture.engine.snapshot().session.unwrap();
    assert_eq!(session.ends_at.unwrap() - session.started_at, 5 * 60_000);
    assert_eq!((fixture.factory.task_checks(), fixture.engine.snapshot().tasks.len()), (checks, 1));
    for (title, minutes) in [("", None), ("Study", Some(0)), ("Study", Some(1441))] {
        assert!(fixture.engine.apply(UiAction::DeclareTask { title: title.into(), minutes }).is_err());
    }
}

#[tokio::test]
async fn a_rejected_task_says_why_and_can_be_replaced_or_kept() {
    let fixture = agreed();
    fixture.declare("watch fun videos", Some(25));
    fixture.think().await;
    assert_eq!(fixture.verdict(), (false, "Task not productive.".into()));
    assert!(fixture.engine.snapshot().session.is_none());
    fixture.declare("unclear things", Some(25));
    fixture.think().await;
    assert!(fixture.verdict().1.contains("could not understand"));
    assert_eq!(fixture.engine.snapshot().tasks.len(), 1, "an attempt does not belong to the history");
    let verdict = fixture.engine.snapshot().verdict.unwrap();
    fixture.act(UiAction::ConfirmTask { id: verdict.task.unwrap() });
    assert!(fixture.engine.snapshot().session.is_some() && fixture.verdict().0);
    assert!(fixture.engine.snapshot().verdict.unwrap().number > verdict.number);
}

#[tokio::test]
async fn a_cancelled_task_has_no_later_effect() {
    let fixture = agreed();
    fixture.factory.set_task_delay(SHORT);
    fixture.declare("Study biology", Some(25));
    fixture.manager.step().await;
    let engine = fixture.engine.clone();
    let check = tokio::spawn(async move { engine.check_tasks().await });
    tokio::time::sleep(SHORT / 3).await;
    fixture.act(UiAction::CancelTask {});
    check.await.unwrap();
    let snapshot = fixture.engine.snapshot();
    assert!(snapshot.session.is_none() && snapshot.gate.is_none() && snapshot.verdict.is_none());
    assert!(!snapshot.checking_task && snapshot.tasks.is_empty());
    fixture.act(UiAction::CancelTask {}); // Nothing left to cancel.

    // A task of the history stays there.
    fixture.declare("Study biology", Some(25));
    fixture.think().await;
    fixture.act(UiAction::StopSession {});
    fixture.declare("Write the essay", Some(25));
    fixture.act(UiAction::CancelTask {});
    let titles: Vec<String> = fixture.engine.snapshot().tasks.into_iter().map(|task| task.title).collect();
    assert_eq!(titles, ["Study biology"]);
}

#[tokio::test]
async fn another_task_counts_only_once_it_is_accepted() {
    let fixture = Fixture::ready().await;
    let session = fixture.engine.snapshot().session.unwrap();
    fixture.declare("watch fun videos", None);
    assert_eq!(fixture.current(), ["Study biology"], "the earlier task counts during the check");
    fixture.engine.check_tasks().await;
    assert!(!fixture.verdict().0);
    assert_eq!(fixture.current(), ["Study biology"]);
    fixture.declare("Write the essay", None);
    fixture.act(UiAction::CancelTask {});
    fixture.engine.check_tasks().await;
    assert_eq!(fixture.current(), ["Study biology"]);
    fixture.declare("Write the essay", None);
    fixture.engine.check_tasks().await;
    assert_eq!((fixture.verdict().0, fixture.current()), (true, vec!["Write the essay".to_string()]));
    assert_eq!(fixture.engine.snapshot().session.unwrap().id, session.id, "the same session goes on");
    fixture.assess(URL, "good").await;
    assert_eq!(fixture.factory.last_input().unwrap().tasks, ["Write the essay"]);
    // Back to the first one, which needs no check.
    fixture.declare("Study biology", None);
    assert_eq!((fixture.verdict().0, fixture.current()), (true, vec!["Study biology".to_string()]));
}

#[tokio::test]
async fn the_screen_is_covered_at_once_or_after_the_time_to_type() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    let covered = || fixture.engine.snapshot().gate.map(|gate| gate.covered);
    let second = 1000;
    // The device starts during a schedule and nothing is declared.
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    assert_eq!(covered(), Some(true));
    fixture.act(UiAction::Typing {});
    fixture.declare("unclear things", None);
    assert_eq!(covered(), Some(true), "only an accepted task uncovers it");
    fixture.think().await;
    assert_eq!(covered(), Some(true));
    fixture.declare("Study biology", None);
    fixture.think().await;
    assert_eq!((covered(), fixture.engine.snapshot().session.is_some()), (None, true));

    // The task is finished while the schedule goes on.
    let attention = *fixture.engine.attention().borrow();
    let start = now_ms();
    fixture.act(UiAction::FinishTask {});
    assert_eq!((gate(&fixture), covered()), (Some(GateState::NeedsTask), Some(false)));
    assert_eq!(*fixture.engine.attention().borrow(), attention + 1, "the chatbar opens");
    assert!(!fixture.engine.policy().borrow().gate, "there is time to type");
    fixture.engine.tick_at(start + 29 * second);
    assert_eq!(covered(), Some(false));
    fixture.engine.tick_at(start + 32 * second);
    assert_eq!(covered(), Some(true));
    assert!(fixture.engine.policy().borrow().gate);
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Gate);
    fixture.act(UiAction::StopSession {});
    assert_eq!(covered(), None, "it can always be skipped");
}

#[tokio::test]
async fn typing_postpones_the_cover() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    fixture.declare("Study biology", Some(1));
    fixture.think().await;
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    let covered = || fixture.engine.snapshot().gate.unwrap().covered;
    let end = fixture.engine.snapshot().session.unwrap().ends_at.unwrap();
    fixture.engine.tick_at(end);
    assert!(!covered());
    fixture.engine.tick_at(end + 1000);
    // The clock of this test is ahead, so the time of typing is moved there too.
    fixture.act(UiAction::Typing {});
    fixture.engine.tick_at(now_ms() + 20_000);
    assert!(!covered());
    fixture.engine.tick_at(now_ms() + 31_000);
    assert!(covered(), "the user stopped typing");
}

#[tokio::test]
async fn overlapping_schedules_are_one_session() {
    use chrono::Timelike;
    let now = chrono::Local::now();
    let minute = (now.hour() * 60 + now.minute()) as u16;
    if !(10..=1420).contains(&minute) {
        return;
    }
    let fixture = Fixture::empty();
    let schedule = |end_minute| Schedule { start_minute: 1, end_minute, ..all_day() };
    fixture.act(UiAction::SaveSchedule { schedule: schedule(minute + 2) });
    fixture.act(UiAction::SaveSchedule { schedule: schedule(minute + 10) });
    fixture.declare("Study biology", None);
    let first = fixture.engine.snapshot().session.unwrap();
    fixture.engine.tick_at(first.ends_at.unwrap() + 1000);
    let second = fixture.engine.snapshot().session.expect("no second declaration");
    assert_eq!(second.id, first.id);
    assert!(second.schedule_id != first.schedule_id && second.ends_at > first.ends_at);
    assert_eq!(fixture.current(), ["Study biology"]);
    fixture.engine.tick_at(second.ends_at.unwrap() + 1000);
    assert!(fixture.engine.snapshot().session.is_none() && gate(&fixture).is_none());
    assert!(fixture.current().is_empty(), "the task ends with its session");
}

// ----- AI outside focus sessions -----

#[tokio::test]
async fn outside_sessions_a_recreational_task_is_enough() {
    let fixture = agreed();
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Inactive);
    fixture.settings(json!({ "evaluateOutsideSessions": true }));
    let gate = fixture.engine.snapshot().gate.unwrap();
    assert!(gate.open && !gate.covered && gate.state == GateState::NeedsTask, "no blur outside sessions");
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Gate);
    assert_eq!(fixture.preflight("https://youtube.com/").unwrap().source, Source::Gate, "only during focus sessions");
    fixture.manager.step().await;
    assert_eq!(fixture.manager.status().phase, AiPhase::Ready, "loaded before the first question");

    fixture.declare("watch fun videos", Some(30));
    fixture.think().await;
    let snapshot = fixture.engine.snapshot();
    assert!(snapshot.session.unwrap().leisure && !snapshot.locked && fixture.verdict().0);
    assert!(fixture.engine.policy().borrow().strict.is_empty());
    assert_eq!(fixture.assess("https://youtube.com/1", "good").await.action, Action::Allow);
    assert_eq!(fixture.assess("https://example.org/2", "bad").await.action, Action::Block);
    assert_eq!(fixture.factory.last_input().unwrap().tasks, ["watch fun videos"]);

    // When its time is over, the next task is needed.
    let end = fixture.engine.snapshot().session.unwrap().ends_at.unwrap();
    fixture.engine.tick_at(end + 1000);
    assert!(fixture.engine.snapshot().gate.unwrap().open);
    fixture.engine.tick_at(now_ms());

    // A productive task is a focus session, with its locks and the whole blocklist.
    fixture.declare("Study biology", Some(30));
    fixture.think().await;
    assert!(fixture.engine.snapshot().locked);
    assert_eq!(fixture.preflight("https://youtube.com/").unwrap().source, Source::Strict);
    fixture.act(UiAction::StopSession {});
    fixture.settings(json!({ "evaluateOutsideSessions": false }));
    assert!(fixture.engine.snapshot().gate.is_none());
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Inactive);
    // A recreational task is not accepted for a focus session.
    fixture.declare("watch fun videos", Some(30));
    fixture.think().await;
    assert!(!fixture.verdict().0);
}

#[tokio::test]
async fn a_schedule_ends_a_leisure_period() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    fixture.settings(json!({ "evaluateOutsideSessions": true }));
    fixture.declare("watch fun videos", Some(30));
    fixture.think().await;
    assert!(fixture.engine.snapshot().session.is_some());
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    let snapshot = fixture.engine.snapshot();
    assert!(snapshot.session.is_none());
    let gate = snapshot.gate.unwrap();
    assert!(!gate.open && gate.schedule_id.is_some() && gate.state == GateState::NeedsTask);
    fixture.declare("watch fun videos", None);
    fixture.think().await;
    assert!(!fixture.verdict().0, "a focus session needs a productive task");
}

// ----- Settings -----

#[tokio::test]
async fn entries_are_blocked_always_or_only_during_sessions() {
    let apps = Apps::ready(false).await;
    let fixture = &apps.fixture;
    let set = |list, pattern: &str, always| UiAction::SetAlways { list, pattern: pattern.into(), always };
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "always.example".into(), always: true });
    fixture.act(UiAction::AddSite { list: SiteList::BlockedApps, pattern: "game.exe".into(), always: true });
    fixture.act(UiAction::AddSite { list: SiteList::BlockedApps, pattern: "chat.exe".into(), always: false });
    assert_eq!(fixture.preflight("https://always.example/").unwrap().source, Source::Strict);
    assert_eq!(fixture.preflight("https://youtube.com/").unwrap().source, Source::Strict);
    fixture.act(set(SiteList::Strict, "x.com", true));
    assert!(fixture.engine.apply(set(SiteList::Strict, "x.com", false)).is_err(), "not weaker during a session");
    assert!(fixture.engine.apply(set(SiteList::Strict, "unknown.example", true)).is_err());

    fixture.act(UiAction::StopSession {});
    assert_eq!(fixture.preflight("https://youtube.com/").unwrap().source, Source::Inactive);
    for url in ["https://always.example/", "https://x.com/"] {
        assert_eq!(fixture.preflight(url).unwrap().source, Source::Strict);
    }
    assert!(fixture.engine.policy().borrow().strict_always);
    assert!(apps.use_app("game.exe", "", 2).await >= 1);
    assert_eq!(apps.use_app("chat.exe", "", 5).await, 0);
    fixture.act(set(SiteList::Strict, "x.com", false));
    assert_eq!(fixture.preflight("https://x.com/").unwrap().source, Source::Inactive);
    fixture.act(UiAction::RemoveSite { list: SiteList::BlockedApps, pattern: "game".into() });
    assert!(fixture.engine.snapshot().settings.always_apps.is_empty());
}

#[tokio::test]
async fn a_focus_session_cannot_be_weakened() {
    let fixture = Fixture::ready().await;
    let refused = |action: UiAction| {
        let error = fixture.engine.apply(action.clone()).expect_err(&format!("{action:?}"));
        assert!(error.contains("during a focus session"), "{error}");
    };
    let before = fixture.engine.snapshot().settings;
    for patch in [
        json!({ "assessmentTimeoutSeconds": 60 }),
        json!({ "model": { "backend": "cpu" } }),
        json!({ "model": { "gpuLayers": 3 } }),
        json!({ "model": { "threads": 1 } }),
        json!({ "model": { "contextTokens": 4096 } }),
        json!({ "model": { "loadTimeoutSeconds": 90 } }),
        json!({ "resources": { "cooldownSeconds": 90 } }),
    ] {
        refused(UiAction::UpdateSettings { patch });
    }
    refused(UiAction::ResetSettings {});
    refused(UiAction::ResetAdvanced {});
    refused(UiAction::ClearModel {});
    refused(UiAction::ClearRuntime {});
    refused(UiAction::RemoveSite { list: SiteList::Strict, pattern: "x.com".into() });
    assert!(fixture.engine.set_model_path(&gguf(&fixture.directory)).unwrap_err().contains("during a focus"));
    assert_eq!(fixture.engine.snapshot().settings, before);
    // Everything else can be changed, and stricter is always possible.
    for patch in [
        json!({ "appearance": "dark", "alwaysShowChatbar": true, "notifications": true }),
        json!({ "blockNeutral": true }),
        json!({ "resources": { "releaseDelaySeconds": 60 } }),
        json!({ "keepModelLoaded": true }),
    ] {
        fixture.settings(patch);
    }
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "new.example".into(), always: false });
    fixture.act(UiAction::SaveSchedule { schedule: Schedule { enabled: false, ..all_day() } });
    fixture.act(UiAction::StopSession {});
    fixture.settings(json!({ "assessmentTimeoutSeconds": 60 }));
    assert_eq!(fixture.engine.snapshot().settings.assessment_timeout_seconds, 60);
}

#[tokio::test]
async fn values_outside_their_limits_are_corrected() {
    let fixture = Fixture::empty();
    let settings = fixture.engine.snapshot().settings;
    assert_eq!((settings.default_session_minutes, settings.assessment_timeout_seconds), (60, 20));
    assert_eq!((settings.model.load_timeout_seconds, settings.model.context_tokens), (60, 2048));
    assert_eq!((settings.resources.cooldown_seconds, settings.resources.release_delay_seconds), (60, 30));
    assert!(settings.session_indicator && settings.check_updates);
    assert!(!settings.always_show_chatbar && !settings.notifications && !settings.timer_with_task);
    assert!(!settings.evaluate_outside_sessions && !settings.block_neutral && !settings.keep_model_loaded);
    fixture.settings(json!({
        "defaultSessionMinutes": 0, "assessmentTimeoutSeconds": 1, "builtinPrivacy": false,
        "model": { "loadTimeoutSeconds": 1, "contextTokens": 1 },
        "resources": { "cooldownSeconds": 1, "releaseDelaySeconds": 1 }
    }));
    let settings = fixture.engine.snapshot().settings;
    assert_eq!((settings.default_session_minutes, settings.assessment_timeout_seconds), (1, 10));
    assert_eq!((settings.model.load_timeout_seconds, settings.resources.cooldown_seconds), (30, 30));
    assert_eq!((settings.resources.release_delay_seconds, settings.builtin_privacy), (10, true));
    fixture.settings(json!({ "resources": { "cooldownSeconds": 500 } }));
    assert_eq!(fixture.engine.snapshot().settings.resources.cooldown_seconds, 120);
    for (start, end) in [(0, 60), (1436, 60), (60, 4), (60, 60)] {
        let schedule = Schedule { start_minute: start, end_minute: end, ..all_day() };
        assert!(fixture.engine.apply(UiAction::SaveSchedule { schedule }).is_err(), "{start} {end}");
    }
    for (start, end) in [(1, 5), (1435, 1439)] {
        let schedule = Schedule { start_minute: start, end_minute: end, enabled: false, ..all_day() };
        fixture.act(UiAction::SaveSchedule { schedule });
    }
}

#[tokio::test]
async fn a_reset_keeps_what_the_user_made() {
    let fixture = agreed();
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "own.example".into(), always: true });
    fixture.act(UiAction::SaveSchedule { schedule: Schedule { enabled: false, ..all_day() } });
    fixture.act(UiAction::AddTask { title: "Study biology".into() });
    fixture
        .settings(json!({ "appearance": "dark", "blockNeutral": true, "model": { "backend": "cpu", "threads": 2 } }));
    let before = fixture.engine.snapshot();
    fixture.act(UiAction::ResetAdvanced {});
    let advanced = fixture.engine.snapshot().settings;
    assert_eq!((advanced.model.threads, advanced.block_neutral), (None, true));
    assert_eq!(advanced.model.backend, before.settings.model.backend, "belongs to another page");
    fixture.act(UiAction::ResetSettings {});
    let after = fixture.engine.snapshot();
    assert!(!after.settings.block_neutral && after.settings.consent() && after.onboarded);
    assert_eq!(after.settings.appearance, Default::default());
    assert_eq!(after.settings.model.model_path, before.settings.model.model_path);
    assert_eq!(after.settings.strict_list, before.settings.strict_list);
    assert_eq!(
        (after.settings.always_sites, after.tasks, after.schedules),
        (before.settings.always_sites, before.tasks, before.schedules)
    );
}

#[tokio::test]
async fn strict_block_covers_uncertain_answers_but_never_failures() {
    let fixture = Fixture::ready().await;
    fixture.settings(json!({ "blockNeutral": true }));
    let uncertain = fixture.assess("https://example.org/1", "home").await;
    assert_eq!((uncertain.action, uncertain.label), (Action::Block, Some(Label::Neutral)));
    assert!(uncertain.message.starts_with("Uncertain"));
    tokio::time::pause();
    for (number, script) in [Script::Fail, Script::Hang, Script::Raw("nonsense".into())].into_iter().enumerate() {
        fixture.factory.script(script);
        let failed = fixture.assess(&format!("https://example.org/f{number}"), "bad").await;
        assert_eq!((failed.action, failed.source, failed.label), (Action::Allow, Source::Fallback, None));
    }
}

#[tokio::test]
async fn a_model_can_stay_loaded_without_being_used() {
    let fixture = agreed();
    fixture.manager.step().await;
    assert_eq!(fixture.manager.status().phase, AiPhase::Idle);
    fixture.settings(json!({ "keepModelLoaded": true }));
    fixture.manager.step().await;
    assert_eq!(fixture.manager.status().phase, AiPhase::Ready);
    fixture.release().await;
    assert_eq!(fixture.manager.status().phase, AiPhase::Ready);
    assert_eq!(fixture.assess(URL, "bad").await.source, Source::Inactive);
    assert_eq!(fixture.factory.requests(), 0, "being loaded is no permission to ask");
}

#[tokio::test]
async fn saved_tasks_and_decisions_can_be_deleted() {
    let fixture = Fixture::ready().await;
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    assert_eq!(fixture.engine.snapshot().blocked[0].address, URL);
    fixture.engine.dispute("ui", &id, "because").await.unwrap();
    let (granted, task) =
        (fixture.engine.snapshot().overrides[0].id.clone(), fixture.engine.snapshot().tasks[0].id.clone());
    fixture.act(UiAction::KeepOverride { id: granted, task });
    fixture.act(UiAction::RemoveAllDecisions {});
    let snapshot = fixture.engine.snapshot();
    assert!(snapshot.overrides.is_empty() && snapshot.tasks[0].exceptions.is_empty());
    assert_eq!(snapshot.cached_decisions, 0);
    assert!(!files(&fixture).contains("example.org"));
    fixture.act(UiAction::RemoveAllTasks {});
    assert_eq!(fixture.current(), ["Study biology"], "the task in use stays");
    fixture.act(UiAction::StopSession {});
    fixture.act(UiAction::RemoveAllTasks {});
    assert!(fixture.engine.snapshot().tasks.is_empty());
}

#[tokio::test]
async fn messages_that_are_not_essential_need_the_permission_of_the_user() {
    let fixture = Fixture::ready().await;
    fixture.act(UiAction::StopSession {});
    fixture.engine.tell_news("An update is available.");
    assert_eq!(fixture.engine.snapshot().news, None);
    fixture.settings(json!({ "notifications": true }));
    fixture.declare("Study biology", None);
    assert!(fixture.engine.snapshot().news.unwrap().text.contains("has begun"));
}

#[tokio::test]
async fn the_screening_box_names_the_page_or_says_what_is_wrong() {
    let fixture = Fixture::ready().await;
    fixture.settings(json!({ "assessingDisplay": "indicator" }));
    fixture.factory.set_delay(SHORT);
    let indicator = fixture.engine.indicator();
    let shown = || indicator.borrow().clone().map(|shown| (shown.text, shown.checking));
    let url = page("https://example.org/a");
    let text = content("good");
    let look = async {
        tokio::time::sleep(SHORT / 3).await;
        shown()
    };
    let (_, during) = tokio::join!(fixture.engine.assess("1", &url, &text), look);
    assert_eq!(during, Some(("Evaluating example.org…".into(), true)));
    assert_eq!(shown(), None);
    let look = async {
        tokio::time::sleep(SHORT / 3).await;
        shown()
    };
    let (_, during) = tokio::join!(fixture.engine.assess_incognito("1", &url, &text), look);
    assert_eq!(during, Some(("Evaluating a private page…".into(), true)));
    fixture.factory.script(Script::Fail);
    fixture.assess("https://example.org/b", "good").await;
    assert_eq!(shown(), Some(("example.org was not checked. The assessment failed.".into(), false)));
    // Dropping the request ends the message too.
    fixture.factory.script(Script::Hang);
    let hanging = tokio::time::timeout(SHORT, fixture.assess("https://example.org/c", "good")).await;
    assert!(hanging.is_err() && shown().is_none_or(|(_, checking)| !checking));
}

#[tokio::test]
async fn the_user_decides_what_is_shown_during_a_check() {
    use eclipse_core::model::AssessingDisplay;
    assert_eq!(eclipse_core::model::Settings::default().assessing_display, AssessingDisplay::None);
    // The setting, whether an application and a page are named, and what the extension shows.
    for (display, application, website, extension) in [
        ("none", false, false, AssessingDisplay::None),
        ("indicator", true, true, AssessingDisplay::None),
        ("overlay", true, false, AssessingDisplay::Overlay),
    ] {
        let apps = Apps::ready(true).await;
        let fixture = &apps.fixture;
        fixture.settings(json!({ "assessingDisplay": display }));
        fixture.factory.set_delay(SHORT);
        apps.desktop.show("steam.exe", "bad things");
        fixture.engine.look_and_ask(&apps.desktop, apps.after(1)).await;
        let (during, _) = apps.shown_during_check().await;
        assert_eq!(during.is_some(), application, "{display}");
        assert_eq!(fixture.factory.requests(), 1, "{display}: it is checked all the same");
        for private in [false, true] {
            let (url, text) = (page("https://example.org/a"), content("good"));
            let look = async {
                tokio::time::sleep(SHORT / 3).await;
                apps.indicator()
            };
            let check = async {
                match private {
                    true => fixture.engine.assess_incognito("1", &url, &text).await,
                    false => fixture.engine.assess("1", &url, &text).await,
                }
            };
            let (_, during) = tokio::join!(check, look);
            assert_eq!(during.is_some(), website, "{display}");
        }
        fixture.settings(json!({ "blockNeutral": true }));
        assert_eq!(fixture.engine.policy().borrow().display, extension, "{display}");
        // A page or application that was not checked is not a check, so it is always named.
        fixture.factory.script(Script::Fail);
        fixture.assess("https://example.org/b", "good").await;
        assert!(apps.indicator().is_some_and(|(text, checking)| text.contains("not checked") && !checking));
    }
}

#[tokio::test]
async fn show_nothing_also_ends_a_notice_that_is_visible() {
    let apps = Apps::ready(true).await;
    apps.fixture.factory.set_delay(SHORT);
    apps.desktop.show("steam.exe", "bad things");
    apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(1)).await;
    let change = async {
        tokio::time::sleep(SHORT / 3).await;
        assert!(apps.indicator().is_some());
        apps.fixture.settings(json!({ "assessingDisplay": "none" }));
        assert_eq!(apps.indicator(), None);
    };
    tokio::join!(apps.fixture.engine.look_and_ask(&apps.desktop, apps.after(3)), change);
    assert_eq!(apps.indicator(), None);
}

// ----- A task that comes with the schedule -----

fn with_task(task: &str) -> Schedule {
    Schedule { task: Some(task.into()), ..all_day() }
}

#[tokio::test]
async fn a_schedule_with_a_task_begins_without_a_question_and_uses_it() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    fixture.act(UiAction::SaveSchedule { schedule: with_task("  Study   biology ") });
    let snapshot = fixture.engine.snapshot();
    let session = snapshot.session.expect("no declaration is needed");
    assert!(snapshot.gate.is_none() && !fixture.engine.policy().borrow().gate);
    assert_eq!(fixture.current(), ["Study biology"]);
    assert_eq!(session.assigned_task.as_ref(), Some(&snapshot.tasks[0].id));
    assert_eq!(session.schedule_id.as_ref(), Some(&snapshot.schedules[0].id));
    fixture.think().await;
    assert_eq!(fixture.factory.task_checks(), 0, "the user chose the task when planning");
    // The rules and AI work as in every focus session.
    assert!(fixture.engine.snapshot().locked && !fixture.engine.can_quit());
    assert_eq!(fixture.preflight("https://youtube.com/").unwrap().source, Source::Strict);
    assert_eq!(fixture.assess("https://example.org/1", "good").await.action, Action::Allow);
    assert_eq!(fixture.assess("https://example.org/2", "bad").await.action, Action::Block);
    assert_eq!(fixture.factory.last_input().unwrap().tasks, ["Study biology"]);
    // The task ends with the session, which can be ended at any time.
    fixture.act(UiAction::StopSession {});
    fixture.engine.tick_at(now_ms());
    assert!(fixture.engine.snapshot().session.is_none() && fixture.current().is_empty() && fixture.engine.can_quit());
}

#[tokio::test]
async fn an_assigned_task_stays_until_the_session_ends() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    // From an earlier session.
    fixture.declare("Something else", Some(5));
    fixture.think().await;
    fixture.act(UiAction::StopSession {});
    fixture.act(UiAction::SaveSchedule { schedule: with_task("Study biology") });
    assert_eq!(fixture.current(), ["Study biology"], "the other task is only in the history");
    let snapshot = fixture.engine.snapshot();
    let id_of = |title: &str| snapshot.tasks.iter().find(|task| task.title == title).unwrap().id.clone();
    let (own, other) = (id_of("Study biology"), id_of("Something else"));
    let update = |id: &str, title: Option<&str>, active, done| UiAction::UpdateTask {
        id: id.into(),
        title: title.map(Into::into),
        active,
        done,
        summary: None,
    };
    for action in [
        UiAction::DeclareTask { title: "Watch films".into(), minutes: None },
        UiAction::DeclareTask { title: "Study biology".into(), minutes: None },
        UiAction::AddTask { title: "Watch films".into() },
        UiAction::FinishTask {},
        update(&own, Some("Watch films"), None, None),
        update(&own, None, Some(false), None),
        update(&own, None, None, Some(true)),
        update(&other, None, Some(true), None),
        UiAction::RemoveTask { id: own.clone() },
        UiAction::ConfirmTask { id: other.clone() },
        UiAction::StartSession { minutes: 5 },
        UiAction::SaveSchedule { schedule: Schedule { task: None, ..snapshot.schedules[0].clone() } },
        UiAction::SaveSchedule { schedule: Schedule { task: Some("Films".into()), ..snapshot.schedules[0].clone() } },
        UiAction::RemoveSchedule { id: snapshot.schedules[0].id.clone() },
    ] {
        assert!(fixture.engine.apply(action.clone()).is_err(), "{action:?}");
    }
    // These succeed, and leave the task alone.
    for action in [
        UiAction::CancelTask {},
        UiAction::Typing {},
        UiAction::RemoveFinishedTasks {},
        UiAction::UpdateTask {
            id: own.clone(),
            title: None,
            active: None,
            done: None,
            summary: Some("Biology".into()),
        },
        UiAction::RemoveTask { id: other.clone() },
        UiAction::RemoveAllTasks {},
    ] {
        fixture.act(action);
    }
    fixture.think().await;
    let after = fixture.engine.snapshot();
    assert_eq!(fixture.current(), ["Study biology"]);
    assert_eq!(after.session, snapshot.session);
    assert_eq!((after.tasks[0].id.as_str(), after.schedules), (own.as_str(), snapshot.schedules));
}

#[tokio::test]
async fn a_dispute_does_not_change_an_assigned_task() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    fixture.act(UiAction::SaveSchedule { schedule: with_task("Study biology") });
    fixture.think().await;
    let before = fixture.engine.snapshot();
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    assert_eq!(fixture.engine.dispute("d", &id, "no reason").await.unwrap().outcome, DisputeOutcome::Rejected);
    assert_eq!(fixture.engine.dispute("d", &id, "needed because").await.unwrap().outcome, DisputeOutcome::Accepted);
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Override);
    let after = fixture.engine.snapshot();
    assert_eq!((after.session, after.tasks), (before.session, before.tasks));
}

#[tokio::test]
async fn an_assigned_task_can_be_changed_and_removed_before_the_session() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    for empty in ["", "  \n", "!!", "a"] {
        let error = fixture.engine.apply(UiAction::SaveSchedule { schedule: with_task(empty) }).unwrap_err();
        assert!(error.starts_with("Describe the task"), "{error}");
    }
    let save = |schedule: Schedule| {
        fixture.act(UiAction::SaveSchedule { schedule });
        fixture.engine.snapshot().schedules[0].clone()
    };
    let saved = save(Schedule { enabled: false, ..with_task("Study biology") });
    assert_eq!(saved.task.as_deref(), Some("Study biology"));
    assert!(fixture.engine.snapshot().tasks.is_empty(), "planning is not using");
    let saved = save(Schedule { task: Some("Study physics".into()), ..saved });
    assert_eq!(saved.task.as_deref(), Some("Study physics"));
    let saved = save(Schedule { task: None, enabled: true, ..saved });
    assert_eq!(gate(&fixture), Some(GateState::NeedsTask), "as without an assigned task");
    // Assigning one while the session waits is enough to begin it.
    save(Schedule { task: Some("Study physics".into()), ..saved });
    assert_eq!(fixture.current(), ["Study physics"]);
    assert!(fixture.engine.snapshot().session.unwrap().assigned_task.is_some());
}

#[tokio::test]
async fn without_an_assigned_task_everything_stays_as_it_was() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    assert_eq!(gate(&fixture), Some(GateState::NeedsTask));
    fixture.declare("Study biology", None);
    fixture.think().await;
    assert_eq!(fixture.engine.snapshot().session.unwrap().assigned_task, None);
    fixture.declare("Study physics", None);
    fixture.think().await;
    assert_eq!(fixture.current(), ["Study physics"]);
    fixture.act(UiAction::FinishTask {});
    assert_eq!(gate(&fixture), Some(GateState::NeedsTask));
}

#[tokio::test]
async fn an_assigned_task_and_its_lock_survive_a_restart() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    fixture.act(UiAction::SaveSchedule { schedule: with_task("Study biology") });
    let before = fixture.engine.snapshot();
    let locked = |engine: &Engine| {
        let now = engine.snapshot();
        assert_eq!((now.session.as_ref(), now.tasks), (before.session.as_ref(), before.tasks.clone()));
        assert!(now.gate.is_none() && now.locked);
        assert!(engine.apply(UiAction::DeclareTask { title: "Watch films".into(), minutes: None }).is_err());
        assert!(engine.apply(UiAction::FinishTask {}).is_err());
    };
    // After an end by force, nothing was closed.
    locked(&reopen(&fixture));
    fixture.engine.close().await;
    let engine = reopen(&fixture);
    locked(&engine);
    // As after a short sleep.
    engine.tick_at(now_ms() + 1000);
    locked(&engine);
    engine.apply(UiAction::StopSession {}).unwrap();
    assert!(reopen(&fixture).snapshot().session.is_none(), "a session that was ended does not return");
}

#[tokio::test]
async fn files_from_before_assigned_tasks_still_work() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    fixture.declare("Study biology", None);
    fixture.think().await;
    let before = fixture.engine.snapshot();
    let path = fixture.directory.path().join("state.json");
    let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(state["schedules"][0].as_object_mut().unwrap().remove("task").is_some());
    assert!(state["session"].as_object_mut().unwrap().remove("assignedTask").is_some());
    std::fs::write(&path, state.to_string()).unwrap();
    let engine = reopen(&fixture);
    let after = engine.snapshot();
    assert_eq!((after.session, after.schedules, after.tasks), (before.session, before.schedules, before.tasks));
    engine.apply(UiAction::FinishTask {}).unwrap();
}

#[tokio::test]
async fn overlapping_schedules_keep_their_own_tasks() {
    use chrono::Timelike;
    let now = chrono::Local::now();
    let minute = (now.hour() * 60 + now.minute()) as u16;
    if !(10..=1420).contains(&minute) {
        return;
    }
    // The task of the first schedule, of the second one, and what happens when the first one is over.
    for (first, second, same_session, locked, task) in [
        (Some("Study biology"), Some("Study physics"), false, true, "Study physics"),
        (Some("Study biology"), Some("study biology"), true, true, "Study biology"),
        (Some("Study biology"), None, true, false, "Study biology"),
    ] {
        let fixture = agreed();
        let schedule = |end_minute, task: Option<&str>| Schedule {
            start_minute: 1,
            end_minute,
            task: task.map(Into::into),
            ..all_day()
        };
        fixture.act(UiAction::SaveSchedule { schedule: schedule(minute + 2, first) });
        fixture.act(UiAction::SaveSchedule { schedule: schedule(minute + 10, second) });
        let before = fixture.engine.snapshot().session.unwrap();
        assert!(before.assigned_task.is_some());
        fixture.engine.tick_at(before.ends_at.unwrap() + 1000);
        let after = fixture.engine.snapshot().session.expect("nobody is asked");
        assert_eq!(after.id == before.id, same_session, "{first:?} {second:?}");
        assert_eq!(after.assigned_task.is_some(), locked, "{first:?} {second:?}");
        assert_eq!(fixture.current(), [task]);
        assert!(after.schedule_id != before.schedule_id && after.ends_at > before.ends_at);
    }
}

#[tokio::test]
async fn a_running_session_is_finished_before_an_assigned_task_begins() {
    if all_day_is_over() {
        return;
    }
    let fixture = agreed();
    fixture.declare("Study physics", Some(1));
    fixture.think().await;
    fixture.act(UiAction::SaveSchedule { schedule: with_task("Study biology") });
    let session = fixture.engine.snapshot().session.unwrap();
    assert!(session.assigned_task.is_none() && fixture.current() == ["Study physics"]);
    fixture.engine.tick_at(session.ends_at.unwrap() + 1000);
    assert!(fixture.engine.snapshot().session.unwrap().assigned_task.is_some());
    assert_eq!(fixture.current(), ["Study biology"]);
}

/// Runs the background work of the engine until `done`.
async fn until(fixture: &Fixture, what: &str, done: impl Fn(&eclipse_core::ui::Snapshot) -> bool) {
    for _ in 0..1500 {
        fixture.manager.step().await;
        if done(&fixture.engine.snapshot()) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("{what}: {:?} {:?}", fixture.engine.snapshot().model_test, fixture.manager.status());
}

#[tokio::test]
async fn the_setup_continues_where_it_was() {
    let fixture = Fixture::empty();
    let setup = || fixture.engine.snapshot().setup;
    assert!(!setup().finished && setup().step == SetupStep::Welcome);
    for action in [UiAction::SetupAt { step: SetupStep::Model }, UiAction::FinishSetup {}] {
        assert!(fixture.engine.apply(action).is_err(), "nothing goes on without the agreement");
    }
    fixture.act(UiAction::FinishOnboarding { consent: true });
    assert_eq!(setup().step, SetupStep::Browser);
    fixture.act(UiAction::SetupAt { step: SetupStep::Tutorial });
    fixture.act(UiAction::Learn { lesson: Lesson::Task });
    fixture.act(UiAction::Learn { lesson: Lesson::Task });
    fixture.act(UiAction::PostponeSetup {});
    let saved = setup();
    assert!(saved.postponed && saved.learned == [Lesson::Task]);

    let fixture = fixture.restart();
    let setup = || fixture.engine.snapshot().setup;
    assert_eq!(setup(), saved);
    fixture.act(UiAction::ResetSettings {});
    assert_eq!(setup(), saved, "settings are something else");
    fixture.act(UiAction::SetupAt { step: SetupStep::Finish });
    assert!(!setup().postponed, "the user opened it again");
    fixture.act(UiAction::FinishSetup {});
    // Looking at it again later does not make it unfinished.
    fixture.act(UiAction::SetupAt { step: SetupStep::Browser });
    assert!(setup().finished);
    let after = fixture.engine.snapshot();
    assert!(after.session.is_none() && after.schedules.is_empty() && after.tasks.is_empty());
}

#[tokio::test]
async fn whoever_used_eclipse_before_needs_no_setup() {
    for (onboarded, finished) in [(true, true), (false, false)] {
        let fixture = Fixture::empty();
        let file = fixture.directory.path().join("state.json");
        let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        state.as_object_mut().unwrap().remove("setup").unwrap();
        state["onboarded"] = onboarded.into();
        std::fs::write(&file, state.to_string()).unwrap();
        assert_eq!(fixture.restart().engine.snapshot().setup.finished, finished);
    }
}

#[tokio::test]
async fn the_chosen_model_is_tested_and_leaves_the_memory() {
    let fixture = Fixture::empty();
    fixture.act(UiAction::FinishOnboarding { consent: true });
    assert!(fixture.engine.apply(UiAction::TestModel {}).is_err(), "there is no model");
    let model = gguf(&fixture.directory);
    fixture.engine.set_model_path(&model).unwrap();
    assert_eq!(fixture.engine.snapshot().model_test, None, "a file alone proves nothing");
    fixture.settings(json!({ "resources": { "releaseDelaySeconds": 10 } }));
    tokio::spawn(fixture.engine.clone().run());

    fixture.factory.set_failure("The runtime is damaged.");
    fixture.factory.fail_backend(BackendMode::Cpu);
    fixture.act(UiAction::TestModel {});
    assert_eq!(fixture.engine.snapshot().model_test, Some(ModelTest::Running));
    until(&fixture, "it fails", |state| matches!(state.model_test, Some(ModelTest::Failed { .. }))).await;
    let Some(ModelTest::Failed { message }) = fixture.engine.snapshot().model_test else { unreachable!() };
    assert!(message.contains("damaged"), "{message}");

    fixture.factory.clear_failures();
    fixture.act(UiAction::TestModel {});
    until(&fixture, "it works", |state| state.model_test == Some(ModelTest::Passed)).await;
    let input = fixture.factory.last_input().unwrap();
    assert_eq!((input.subject, input.tasks.len()), (Subject::Task, 1));
    assert!(fixture.engine.snapshot().session.is_none(), "no session begins");
    until(&fixture, "it leaves the memory", |state| state.ai.phase == AiPhase::Idle).await;
    assert_eq!(fixture.factory.running(), 0);

    // Another file needs a test of its own.
    let other = fixture.directory.path().join("other.gguf");
    std::fs::copy(&model, &other).unwrap();
    fixture.engine.set_model_path(&other).unwrap();
    assert_eq!(fixture.engine.snapshot().model_test, None);
    fixture.engine.set_model_path(&model).unwrap();
    assert_eq!(fixture.engine.snapshot().model_test, Some(ModelTest::Passed));
}
