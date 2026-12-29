//! The complete desktop side of the messaging path over the real local channel.

use eclipse_core::framing::{read_frame, write_frame, MAX_FRAME};
use eclipse_core::inference::manager::{AiPhase, InferenceManager};
use eclipse_core::inference::mock::{MockFactory, MockMonitor, Script};
use eclipse_core::platform::{self, Stream};
use eclipse_core::registration::{origin, EXTENSION_ID};
use eclipse_core::ui::UiAction;
use eclipse_core::{ipc, Engine};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

struct Desktop {
    engine: Arc<Engine>,
    factory: Arc<MockFactory>,
    opened: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
    directory: tempfile::TempDir,
}

fn start_in(directory: tempfile::TempDir) -> Desktop {
    let factory = Arc::new(MockFactory::default());
    let manager = Arc::new(InferenceManager::new(factory.clone(), Arc::new(MockMonitor::default())));
    let engine = Engine::open(directory.path(), manager).unwrap();
    let opened = Arc::new(AtomicUsize::new(0));
    let counter = opened.clone();
    let open = Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    let task = tokio::spawn(ipc::Server::bind(engine.clone(), open).unwrap().run());
    Desktop { engine, factory, opened, task, directory }
}

async fn start() -> Desktop {
    let desktop = start_in(tempfile::tempdir().unwrap());
    let file = desktop.directory.path().join("m.gguf");
    let mut data = b"GGUF\x03\x00\x00\x00".to_vec();
    data.extend(0u64.to_le_bytes());
    data.extend(1u64.to_le_bytes());
    data.extend(20u64.to_le_bytes());
    data.extend(b"general.architecture\x08\x00\x00\x00");
    data.extend(4u64.to_le_bytes());
    data.extend(b"mock");
    std::fs::write(&file, data).unwrap();
    desktop.engine.set_model_path(&file).unwrap();
    for action in [
        UiAction::FinishOnboarding { consent: true },
        UiAction::AddTask { title: "Study".into() },
        UiAction::StartSession { minutes: 30 },
    ] {
        desktop.engine.apply(action).unwrap();
    }
    tokio::spawn(desktop.engine.clone().run());
    let mut policy = desktop.engine.policy();
    policy.wait_for(|policy| policy.ai.phase == AiPhase::Ready && policy.session_active).await.unwrap();
    desktop
}

async fn connect(desktop: &Desktop) -> Box<dyn Stream> {
    ipc::connect(desktop.directory.path(), &origin(EXTENSION_ID), None).await.unwrap()
}

async fn read(stream: &mut Box<dyn Stream>) -> Value {
    let frame = tokio::time::timeout(Duration::from_secs(5), read_frame(stream)).await.unwrap();
    serde_json::from_slice(&frame.unwrap().unwrap()).unwrap()
}

async fn answer_to(stream: &mut Box<dyn Stream>, id: &str) -> Value {
    loop {
        let message = read(stream).await;
        if message["replyTo"] == id {
            return message;
        }
    }
}

async fn send(stream: &mut Box<dyn Stream>, id: &str, kind: &str, payload: Value) {
    let message = json!({ "v": 1, "id": id, "type": kind, "payload": payload });
    write_frame(stream, message.to_string().as_bytes()).await.unwrap();
}

fn page(name: &str) -> Value {
    let url = format!("https://example.org/{name}");
    json!({ "url": url, "pageKey": eclipse_core::util::sha256_hex(url.as_bytes()) })
}

fn assess(context: &str, title: &str) -> Value {
    json!({ "context": context, "page": page(title), "content": { "title": title }, "incognito": false })
}

#[tokio::test]
async fn policy_comes_first_and_changes_are_pushed() {
    let desktop = start().await;
    let mut browser = connect(&desktop).await;
    let first = read(&mut browser).await;
    assert_eq!((first["event"].as_str(), &first["payload"]["sessionActive"]), (Some("policy"), &json!(true)));
    assert_eq!(first["payload"]["ai"]["phase"], "ready");
    desktop.engine.apply(UiAction::StopSession {}).unwrap();
    let second = read(&mut browser).await;
    assert_eq!(second["payload"]["sessionActive"], false);
    assert!(second["payload"]["revision"].as_u64() > first["payload"]["revision"].as_u64());
}

#[tokio::test]
async fn answers_are_correlated_when_they_arrive_out_of_order() {
    let desktop = start().await;
    let mut browser = connect(&desktop).await;
    desktop.factory.set_delay(Duration::from_millis(80));
    send(&mut browser, "slow", "assess", assess("t1", "bad")).await;
    send(
        &mut browser,
        "fast",
        "preflight",
        json!({ "page": { "url": "https://youtube.com/", "pageKey": "0".repeat(64) } }),
    )
    .await;
    let mut order = Vec::new();
    while order.len() < 2 {
        let message = read(&mut browser).await;
        if let Some(id) = message["replyTo"].as_str() {
            order.push((id.to_string(), message));
        }
    }
    assert_eq!(order[0].0, "fast");
    assert_eq!(order[0].1["payload"]["decision"]["source"], "strict");
    assert_eq!(order[1].0, "slow");
    assert_eq!(order[1].1["payload"]["action"], "block");
}

#[tokio::test]
async fn dispute_over_the_channel() {
    let desktop = start().await;
    let mut browser = connect(&desktop).await;
    send(&mut browser, "1", "assess", assess("t", "bad")).await;
    let id = answer_to(&mut browser, "1").await["payload"]["assessmentId"].clone();
    send(&mut browser, "2", "dispute", json!({ "context": "t", "assessmentId": id, "explanation": "because" })).await;
    assert_eq!(answer_to(&mut browser, "2").await["payload"]["outcome"], "accepted");
    send(&mut browser, "3", "preflight", json!({ "page": page("bad"), "incognito": false })).await;
    assert_eq!(answer_to(&mut browser, "3").await["payload"]["decision"]["source"], "override");
}

#[tokio::test]
async fn invalid_messages_do_not_end_the_connection() {
    let desktop = start().await;
    let mut browser = connect(&desktop).await;
    write_frame(&mut browser, b"not json").await.unwrap();
    write_frame(&mut browser, br#"{"v":2,"id":"a","type":"get_policy"}"#).await.unwrap();
    let mut oversized = ((MAX_FRAME + 1) as u32).to_ne_bytes().to_vec();
    oversized.resize(MAX_FRAME + 5, b' ');
    tokio::io::AsyncWriteExt::write_all(&mut browser, &oversized).await.unwrap();
    let mut codes = Vec::new();
    while codes.len() < 3 {
        if let Some(code) = read(&mut browser).await["error"]["code"].as_str() {
            codes.push(code.to_string());
        }
    }
    assert_eq!(codes, ["malformed", "unsupported_version", "too_large"]);
    send(&mut browser, "ok", "get_policy", json!({})).await;
    assert_eq!(answer_to(&mut browser, "ok").await["ok"], true);
}

#[tokio::test]
async fn unknown_extensions_and_wrong_keys_are_refused() {
    let desktop = start().await;
    let directory = desktop.directory.path();
    assert!(ipc::connect(directory, &origin(&"b".repeat(32)), None).await.is_err());
    assert!(ipc::connect(directory, "https://example.org/", None).await.is_err());
    std::fs::write(directory.join("ipc.key"), "0".repeat(64)).unwrap();
    assert!(ipc::connect(directory, &origin(EXTENSION_ID), None).await.is_err());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(desktop.engine.snapshot().browser_connections, 0);
}

#[tokio::test]
async fn a_program_that_skips_the_handshake_gets_nothing() {
    let desktop = start().await;
    let mut stream = platform::connect(&platform::endpoint(desktop.directory.path())).await.unwrap();
    let request = json!({ "v": 1, "id": "1", "type": "get_policy" });
    write_frame(&mut stream, request.to_string().as_bytes()).await.unwrap();
    let result = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut stream)).await.unwrap();
    assert!(!matches!(result, Ok(Some(_))), "the connection must be closed without data");
}

#[tokio::test]
async fn several_browsers_share_one_model_and_one_backend() {
    let desktop = start().await;
    let (mut first, mut second) = (connect(&desktop).await, connect(&desktop).await);
    send(&mut first, "1", "assess", assess("same-tab-name", "good")).await;
    send(&mut second, "1", "assess", assess("same-tab-name", "bad")).await;
    assert_eq!(answer_to(&mut first, "1").await["payload"]["action"], "allow");
    assert_eq!(answer_to(&mut second, "1").await["payload"]["action"], "block");
    assert_eq!(desktop.engine.snapshot().browser_connections, 2);
    assert_eq!(desktop.factory.starts(), 1);
    let manager = Arc::new(InferenceManager::new(desktop.factory.clone(), Arc::new(MockMonitor::default())));
    let other = tempfile::tempdir().unwrap();
    let engine = Engine::open(other.path(), manager).unwrap();
    drop(engine);
    assert!(ipc::Server::bind(desktop.engine.clone(), Arc::new(|| {})).is_err(), "only one backend per user");
}

#[tokio::test]
async fn a_closed_browser_cancels_its_assessments() {
    let desktop = start().await;
    let mut browser = connect(&desktop).await;
    desktop.factory.script(Script::Hang);
    send(&mut browser, "1", "assess", assess("t", "bad")).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(browser);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut other = connect(&desktop).await;
    send(&mut other, "2", "assess", assess("t", "good")).await;
    assert_eq!(answer_to(&mut other, "2").await["payload"]["action"], "allow");
}

#[tokio::test]
async fn an_incognito_page_stays_one_on_the_whole_way() {
    let desktop = start().await;
    let mut browser = connect(&desktop).await;
    // Said explicitly, or not said at all.
    for (context, incognito) in [("said", Some(true)), ("unknown", None)] {
        let mut payload = assess(context, "bad");
        match incognito {
            Some(value) => payload["incognito"] = json!(value),
            None => drop(payload.as_object_mut().unwrap().remove("incognito")),
        }
        send(&mut browser, "1", "assess", payload).await;
        let id = answer_to(&mut browser, "1").await["payload"]["assessmentId"].clone();
        assert!(desktop.factory.last_input().unwrap().incognito);
        let snapshot = desktop.engine.snapshot();
        assert_eq!((snapshot.cached_decisions, snapshot.blocked.len(), desktop.engine.incognito_pages()), (0, 0, 1));
        let own = format!("{context}:d");
        let dispute = json!({ "context": own, "assessmentId": id, "explanation": "because" });
        send(&mut browser, "2", "dispute", dispute).await;
        assert_eq!(answer_to(&mut browser, "2").await["payload"]["outcome"], "accepted");
        assert!(desktop.engine.snapshot().overrides.is_empty());
    }
    // Leaving the page and losing the browser end the decision.
    let mut payload = assess("t", "bad");
    payload["incognito"] = json!(true);
    send(&mut browser, "3", "assess", payload.clone()).await;
    answer_to(&mut browser, "3").await;
    assert_eq!(desktop.engine.incognito_pages(), 1);
    send(&mut browser, "4", "cancel", json!({ "context": "t" })).await;
    answer_to(&mut browser, "4").await;
    assert_eq!(desktop.engine.incognito_pages(), 0);
    send(&mut browser, "5", "assess", payload).await;
    answer_to(&mut browser, "5").await;
    send(&mut browser, "6", "browser", json!({ "incognitoAccess": true })).await;
    answer_to(&mut browser, "6").await;
    assert_eq!(desktop.engine.snapshot().incognito_access, Some(true));
    drop(browser);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!((desktop.engine.incognito_pages(), desktop.engine.snapshot().incognito_access), (0, None));
}

#[tokio::test]
async fn hosts_can_reconnect_to_a_restarted_application() {
    let desktop = start().await;
    let mut browser = connect(&desktop).await;
    send(&mut browser, "o", "open_app", json!({})).await;
    answer_to(&mut browser, "o").await;
    assert_eq!(desktop.opened.load(Ordering::SeqCst), 1);
    desktop.task.abort();
    let _ = desktop.task.await;
    drop(browser);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let restarted = start_in(desktop.directory);
    let mut browser = connect(&restarted).await;
    assert_eq!(read(&mut browser).await["payload"]["sessionActive"], true);
}

#[tokio::test]
async fn identifiers_in_use_and_unknown_fields_are_refused() {
    let desktop = start().await;
    let mut browser = connect(&desktop).await;
    desktop.factory.set_delay(Duration::from_millis(80));
    send(&mut browser, "1", "assess", assess("a", "good")).await;
    send(&mut browser, "1", "assess", assess("b", "bad")).await;
    let request = json!({ "v": 1, "id": "2", "type": "get_policy", "token": "x" });
    write_frame(&mut browser, request.to_string().as_bytes()).await.unwrap();
    let mut answers = Vec::new();
    while answers.len() < 3 {
        let message = read(&mut browser).await;
        if message["event"].is_null() {
            answers.push(message);
        }
    }
    assert_eq!((&answers[0]["error"]["code"], &answers[0]["replyTo"]), (&json!("duplicate"), &Value::Null));
    assert_eq!((&answers[1]["error"]["code"], &answers[1]["replyTo"]), (&json!("invalid_request"), &json!("2")));
    assert_eq!((&answers[2]["payload"]["action"], &answers[2]["replyTo"]), (&json!("allow"), &json!("1")));
    // The identifier can be used again afterwards.
    send(&mut browser, "1", "get_policy", json!({})).await;
    assert_eq!(answer_to(&mut browser, "1").await["ok"], true);
}

/// The tab is not in use any more, so its page must not occupy the model.
#[tokio::test]
async fn a_cancelled_assessment_stops_at_once() {
    let desktop = start().await;
    let mut browser = connect(&desktop).await;
    desktop.factory.script(Script::Hang);
    send(&mut browser, "1", "assess", assess("t", "bad")).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    send(&mut browser, "2", "cancel", json!({ "context": "t" })).await;
    let first = answer_to(&mut browser, "1").await;
    assert_ne!(first["ok"], true, "{first}");
    assert!(desktop.engine.snapshot().blocked.is_empty());
}
