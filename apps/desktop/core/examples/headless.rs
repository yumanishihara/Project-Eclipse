//! The desktop backend without a window, for browser tests and development.
//!
//! Reads one JSON object per line from standard input and answers with one line:
//!
//! - `{"action": <UiAction>}`
//! - `{"snapshot": true}`
//! - `{"dispute": {"id": "...", "explanation": "..."}}`
//! - `{"ai": "crash" | "hang" | "invalid" | "stuck" | "broken" | "well"}` (simulated classifier only)
//! - `{"delay": <milliseconds>}` (simulated classifier only)
//! - `{"indicator": true}`: what is shown next to the application in use
//! - `{"close": true}`
//!
//! Without arguments a **simulated** keyword classifier is used. With
//! `--runtime <llama-server> --model <file.gguf>` the real llama.cpp integration runs.

use eclipse_core::activity::MockDesktop;
use eclipse_core::inference::llama::LlamaFactory;
use eclipse_core::inference::manager::InferenceManager;
use eclipse_core::inference::mock::{MockFactory, MockMonitor, Script};
use eclipse_core::{ipc, platform, Engine};
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncBufReadExt;

fn option(name: &str) -> Option<PathBuf> {
    let mut arguments = std::env::args().skip_while(|argument| argument != name);
    arguments.next()?;
    arguments.next().map(PathBuf::from)
}

fn print(value: Value) {
    println!("{value}");
    let _ = std::io::stdout().flush();
}

#[tokio::main]
async fn main() {
    let directory = platform::data_dir().expect("a data folder");
    let mock = Arc::new(MockFactory::default());
    let runtime = option("--runtime");
    let manager = Arc::new(match &runtime {
        Some(path) => InferenceManager::new(
            Arc::new(LlamaFactory::new(Some(path.clone()))),
            Arc::new(platform::SystemMonitor::default()),
        ),
        None => InferenceManager::new(mock.clone(), Arc::new(MockMonitor::default())),
    });
    let engine = Engine::open(&directory, manager).expect("a writable data folder");
    match option("--model") {
        // After a restart during a session, the model is already chosen and cannot be changed.
        _ if engine.snapshot().settings.model.model_path.is_some() => {}
        // As on a computer where Eclipse was just installed.
        _ if std::env::args().any(|argument| argument == "--no-model") => {}
        Some(model) => engine.set_model_path(&model).expect("a valid model"),
        None => {
            // The simulated runtime accepts any path, but the engine checks files.
            let file = directory.join("simulated.gguf");
            std::fs::write(&file, simulated_header()).expect("a writable data folder");
            engine.set_model_path(&file).expect("a valid header");
        }
    }
    let server = ipc::Server::bind(engine.clone(), Arc::new(|| print(json!({ "event": "open_window" }))))
        .expect("no other instance");
    tokio::spawn(server.run());
    tokio::spawn(engine.clone().run());
    let desktop = Arc::new(MockDesktop::default());
    tokio::spawn(engine.clone().monitor(desktop.clone()));
    print(json!({ "event": "ready", "provider": if runtime.is_some() { "llama.cpp" } else { "simulated" } }));

    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let request: Value = serde_json::from_str(&line).unwrap_or_default();
        if request.get("close").is_some() {
            break;
        }
        let result = if let Some(action) = request.get("action") {
            serde_json::from_value(action.clone())
                .map_err(|error| error.to_string())
                .and_then(|action| engine.apply(action))
                .map(|_| Value::Null)
        } else if let Some(dispute) = request.get("dispute") {
            let text = |key: &str| dispute[key].as_str().unwrap_or_default().to_string();
            engine
                .dispute("ui", &text("id"), &text("explanation"))
                .await
                .map(|result| json!(result))
                .map_err(|error| format!("{error:?}"))
        } else if let Some(command) = request.get("ai").and_then(Value::as_str) {
            match command {
                "crash" => mock.crash(),
                "hang" => mock.script(Script::Hang),
                "stuck" => mock.set_stuck(true),
                "well" => {
                    mock.set_stuck(false);
                    mock.clear_failures();
                }
                "broken" => mock.fail_backend(eclipse_core::model::BackendMode::Cpu),
                _ => mock.script(Script::Raw("invalid".into())),
            }
            Ok(Value::Null)
        } else if let Some(delay) = request.get("delay").and_then(Value::as_u64) {
            mock.set_delay(std::time::Duration::from_millis(delay));
            Ok(Value::Null)
        } else if let Some(delay) = request.get("taskDelay").and_then(Value::as_u64) {
            mock.set_task_delay(std::time::Duration::from_millis(delay));
            Ok(Value::Null)
        } else if request.get("indicator").is_some() {
            Ok(json!(*engine.indicator().borrow()))
        } else if let Some(window) = request.get("window") {
            // {"window":{"program":"game.exe","title":"..."}}
            let text = |key: &str| window[key].as_str().unwrap_or_default().to_string();
            desktop.show(&text("program"), &text("title"));
            Ok(json!(desktop.minimized()))
        } else if let Some(installed) = request.get("browsers").and_then(Value::as_array) {
            // {"browsers":["chrome","firefox"]}
            let ids = installed.iter().filter_map(|id| eclipse_core::browsers::by_id(id.as_str()?));
            engine.set_installed_browsers(ids.map(|browser| browser.id).collect());
            Ok(Value::Null)
        } else if let Some(extension) = request.get("extension") {
            // {"extension":{"browser":"chrome","incognito":true}}, as if it connected.
            engine.browser_connected("test", extension["browser"].as_str());
            engine.set_incognito_access("test", extension["incognito"] == true);
            Ok(Value::Null)
        } else if request.get("incognito").is_some() {
            // How many Incognito pages have a decision now, and what the model still holds.
            Ok(json!({ "pages": engine.incognito_pages(), "held": mock.held() }))
        } else if request.get("requests").is_some() {
            Ok(json!(mock.requests()))
        } else {
            Ok(json!(engine.snapshot()))
        };
        print(match result {
            Ok(value) => json!({ "ok": true, "value": value }),
            Err(message) => json!({ "ok": false, "error": message }),
        });
    }
    engine.close().await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
}

/// The smallest file with a valid GGUF header.
fn simulated_header() -> Vec<u8> {
    let mut data = b"GGUF".to_vec();
    data.extend(3u32.to_le_bytes());
    data.extend(0u64.to_le_bytes());
    data.extend(1u64.to_le_bytes());
    for (prefix, text) in [(None, "general.architecture"), (Some(8u32), "simulated")] {
        if let Some(kind) = prefix {
            data.extend(kind.to_le_bytes());
        }
        data.extend((text.len() as u64).to_le_bytes());
        data.extend(text.as_bytes());
    }
    data
}
