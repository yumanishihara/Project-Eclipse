//! Decision Engine tests with a simulated classifier: titles with "good" are
//! PRODUCTIVE, titles with "bad" are UNPRODUCTIVE, everything else is NEUTRAL, and an
//! explanation with "because" is accepted.

use eclipse_core::engine::{Action, Decision, DisputeOutcome, EngineError, Preflight, Source};
use eclipse_core::inference::manager::{AiPhase, InferenceManager};
use eclipse_core::inference::mock::{MockFactory, MockMonitor, Script};
use eclipse_core::inference::PageContent;
use eclipse_core::model::{Label, Schedule};
use eclipse_core::protocol::PageRef;
use eclipse_core::ui::{SiteList, UiAction};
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

    /// With consent, a model, a task and a running session.
    async fn ready() -> Self {
        let fixture = Self::empty();
        fixture.engine.set_model_path(&gguf(&fixture.directory)).unwrap();
        fixture.act(UiAction::FinishOnboarding { consent: true });
        fixture.act(UiAction::AddTask { title: "Study biology".into() });
        fixture.act(UiAction::StartSession { minutes: Some(60) });
        fixture.manager.step().await;
        assert_eq!(fixture.manager.status().phase, AiPhase::Ready);
        fixture
    }

    fn act(&self, action: UiAction) {
        self.engine.apply(action).unwrap();
    }

    fn preflight(&self, url: &str) -> Option<Decision> {
        match self.engine.preflight(&page(url)).unwrap() {
            Preflight::Decided { decision } => Some(decision),
            Preflight::Assess { .. } => None,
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
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "blocked.example".into() });
    fixture.act(UiAction::AddSite { list: SiteList::Whitelist, pattern: "allowed.example".into() });
    fixture.act(UiAction::AddSite { list: SiteList::Privacy, pattern: "private.example".into() });
    for (url, action, source) in [
        ("https://a.blocked.example/", Action::Block, Source::Strict),
        ("https://allowed.example/", Action::Allow, Source::Whitelist),
        ("https://private.example/", Action::Allow, Source::Privacy),
        ("https://mail.google.com/mail", Action::Allow, Source::Privacy),
    ] {
        let decision = fixture.preflight(url).unwrap();
        assert_eq!((decision.action, decision.source), (action, source), "{url}");
        // Even if the browser sent content, the rules apply before it is used.
        assert_eq!(fixture.assess(url, "bad").await.source, source);
    }
    assert_eq!(fixture.factory.requests(), 0);
}

#[tokio::test]
async fn conflicting_rules_prefer_the_strict_list() {
    let fixture = Fixture::ready().await;
    for list in [SiteList::Strict, SiteList::Whitelist, SiteList::Privacy] {
        fixture.act(UiAction::AddSite { list, pattern: "both.example".into() });
    }
    assert_eq!(fixture.preflight("https://both.example/").unwrap().source, Source::Strict);
    fixture.act(UiAction::RemoveSite { list: SiteList::Strict, pattern: "both.example".into() });
    assert_eq!(fixture.preflight("https://both.example/").unwrap().source, Source::Privacy);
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
    fixture.act(UiAction::StartSession { minutes: None });
    let decision = fixture.preflight(URL).unwrap();
    assert_eq!((decision.action, decision.source), (Action::Allow, Source::Fallback));
    assert!(decision.message.contains("Page reading"));
    assert_eq!(fixture.preflight("https://youtube.com/").unwrap().action, Action::Block);

    let fixture = Fixture::ready().await;
    fixture.act(UiAction::UpdateSettings { patch: json!({ "aiEnabled": false }) });
    assert!(fixture.preflight(URL).unwrap().message.contains("AI assessment is off"));
    fixture.act(UiAction::UpdateSettings { patch: json!({ "aiEnabled": true }) });
    let id = fixture.engine.snapshot().tasks[0].id.clone();
    fixture.act(UiAction::UpdateTask { id, title: None, active: Some(false), done: None });
    assert!(fixture.preflight(URL).unwrap().message.contains("No current task"));
}

#[tokio::test]
async fn results_for_an_old_situation_are_discarded() {
    let fixture = Fixture::ready().await;
    fixture.factory.set_delay(std::time::Duration::from_millis(100));
    for change in [
        UiAction::AddTask { title: "Another".into() },
        UiAction::AddSite { list: SiteList::Whitelist, pattern: "example.org".into() },
        UiAction::StopSession {},
    ] {
        let _ = fixture.engine.apply(UiAction::StartSession { minutes: Some(10) });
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
    assert!(fixture.preflight(URL).is_none());
    let second = fixture.engine.snapshot().tasks[1].id.clone();
    fixture.act(UiAction::RemoveTask { id: second });
    assert_eq!(fixture.preflight(URL).unwrap().source, Source::Override);
    // Not in another session.
    fixture.act(UiAction::StopSession {});
    fixture.act(UiAction::StartSession { minutes: None });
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
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "example.org".into() });
    assert!(matches!(fixture.engine.dispute("d", &id, "because").await, Err(EngineError::Invalid(_))));
    // An override from before the rule does not help either.
    fixture.act(UiAction::RemoveSite { list: SiteList::Strict, pattern: "example.org".into() });
    let id = fixture.assess(URL, "bad").await.assessment_id.unwrap();
    fixture.engine.dispute("d", &id, "because").await.unwrap();
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "example.org".into() });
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
        assert!(fixture.engine.apply(UiAction::StartSession { minutes: Some(minutes) }).is_err());
    }
}

fn all_day() -> Schedule {
    let every_day = (0..7).collect();
    // One minute is left out, because a window must have an end.
    Schedule {
        id: String::new(),
        name: "Always".into(),
        days: every_day,
        start_minute: 0,
        end_minute: 1439,
        enabled: true,
    }
}

#[tokio::test]
async fn schedules_start_sessions_and_a_stop_is_respected() {
    use chrono::Timelike;
    if chrono::Local::now().hour() == 23 && chrono::Local::now().minute() >= 58 {
        return;
    }
    let fixture = Fixture::empty();
    fixture.act(UiAction::SaveSchedule { schedule: all_day() });
    let session = fixture.engine.snapshot().session.expect("the window is now");
    assert!(session.schedule_id.is_some());
    fixture.act(UiAction::StopSession {});
    fixture.engine.tick_at(now_ms());
    assert!(fixture.engine.snapshot().session.is_none(), "must not start again in the same window");
    // Saving the schedule again is a new decision by the user.
    let mut schedule = fixture.engine.snapshot().schedules[0].clone();
    fixture.act(UiAction::SaveSchedule { schedule: schedule.clone() });
    assert!(fixture.engine.snapshot().session.is_some());
    schedule.enabled = false;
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
    assert!(engine.apply(UiAction::AddSite { list: SiteList::Strict, pattern: "not a site".into() }).is_err());
    assert!(engine.apply(UiAction::AddSite { list: SiteList::Strict, pattern: "youtube.com".into() }).is_err());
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
    fixture.act(UiAction::AddSite { list: SiteList::Strict, pattern: "kept.example".into() });
    let before = fixture.engine.snapshot();
    let revision = fixture.engine.policy().borrow().revision;
    let disk = FullDisk::new(&fixture, "state.tmp");
    for action in [
        UiAction::AddTask { title: "New".into() },
        UiAction::RemoveTask { id: before.tasks[0].id.clone() },
        UiAction::RemoveSite { list: SiteList::Strict, pattern: "kept.example".into() },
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
        vec![UiAction::StopSession {}, UiAction::StartSession { minutes: Some(60) }],
        vec![UiAction::UpdateSettings { patch: json!({ "pageReadingConsent": false }) }],
        vec![
            UiAction::UpdateSettings { patch: json!({ "pageReadingConsent": false }) },
            UiAction::UpdateSettings { patch: json!({ "pageReadingConsent": true }) },
        ],
        vec![off("aiEnabled")],
        vec![off("aiEnabled"), on("aiEnabled")],
        vec![UiAction::AddTask { title: "Another".into() }],
        vec![UiAction::AddSite { list: SiteList::Strict, pattern: "example.org".into() }],
        vec![
            UiAction::AddSite { list: SiteList::Strict, pattern: "example.org".into() },
            UiAction::RemoveSite { list: SiteList::Strict, pattern: "example.org".into() },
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
    let titles: Vec<String> = (0..9).map(|number| format!("{number} {}", "x".repeat(198))).collect();
    for title in &titles {
        fixture.act(UiAction::AddTask { title: title.clone() });
    }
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
    std::fs::write(&file, state.to_string()).unwrap();
    let engine = reopen(&fixture);
    engine.apply(UiAction::StartSession { minutes: Some(5) }).unwrap();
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
    assert_eq!(fixture.manager.status().phase, AiPhase::Idle, "the model is released");
    assert_eq!(fixture.factory.requests(), requests);
    // An answer from an earlier session is not used in the next one.
    fixture.act(UiAction::StartSession { minutes: Some(10) });
    fixture.manager.step().await;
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
