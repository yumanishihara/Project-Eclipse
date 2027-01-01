//! Runs the cases for desktop applications through the whole path of the application: a window
//! in front, its metadata, the task of a running session, the model, the saved decisions, the
//! reaction and the notice. Only the desktop is simulated, so no real window is minimized.
//!
//! ```text
//! cargo run --release -p eclipse-core --features mock-provider --example desktop -- \
//!     --runtime <llama-server> --model <file.gguf> [--backend auto|gpu|cpu] [--limit 20] \
//!     [--cache yes] [--output result.json] evaluations/desktop_test_cases.json ...
//! ```
//!
//! `--cache yes` adds changes of the task and explanations. Classification and enforcement are counted separately: the first compares the answer of the
//! model with the case, the second the window with the answer.

use async_trait::async_trait;
use eclipse_core::activity::MockDesktop;
use eclipse_core::inference::llama::LlamaFactory;
use eclipse_core::inference::manager::{AiPhase, InferenceManager};
use eclipse_core::inference::resources::ProcessMemory;
use eclipse_core::inference::{
    parse_output, prompt, Attempt, ClassificationInput, Classifier, ConfigProblem, DeviceReport, InferenceError,
    ModelInfo, RuntimeFactory, Subject,
};
use eclipse_core::model::{Label, ModelConfig, ResourceConfig};
use eclipse_core::platform::SystemMonitor;
use eclipse_core::ui::UiAction;
use eclipse_core::util::now_ms;
use eclipse_core::Engine;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Log = Arc<Mutex<Vec<(ClassificationInput, Result<String, InferenceError>)>>>;

/// The runtime of the application, with a record of what goes in and comes out.
struct Recorder(LlamaFactory, Log);
struct Recorded(Arc<dyn Classifier>, Log);

#[async_trait]
impl RuntimeFactory for Recorder {
    fn check(&self, config: &ModelConfig) -> Result<ModelInfo, ConfigProblem> {
        self.0.check(config)
    }
    async fn devices(&self, config: &ModelConfig) -> DeviceReport {
        self.0.devices(config).await
    }
    fn is_pinned(&self, config: &ModelConfig) -> bool {
        self.0.is_pinned(config)
    }
    async fn start(
        &self,
        config: &ModelConfig,
        resources: &ResourceConfig,
        attempt: &Attempt,
    ) -> Result<Arc<dyn Classifier>, String> {
        Ok(Arc::new(Recorded(self.0.start(config, resources, attempt).await?, self.1.clone())))
    }
}

#[async_trait]
impl Classifier for Recorded {
    async fn classify(&self, input: &ClassificationInput) -> Result<String, InferenceError> {
        let answer = self.0.classify(input).await;
        self.1.lock().unwrap().push((input.clone(), answer.clone()));
        answer
    }
    async fn clear(&self) -> bool {
        self.0.clear().await
    }
    async fn warm(&self) -> Result<(), InferenceError> {
        self.0.warm().await
    }
    async fn is_alive(&self) -> bool {
        self.0.is_alive().await
    }
    fn backend(&self) -> String {
        self.0.backend()
    }
    fn memory(&self) -> Option<ProcessMemory> {
        self.0.memory()
    }
    async fn shutdown(&self) {
        self.0.shutdown().await
    }
}

struct Bench {
    engine: Arc<Engine>,
    manager: Arc<InferenceManager>,
    desktop: MockDesktop,
    log: Log,
    now: Instant,
}

struct Seen {
    input: Option<ClassificationInput>,
    label: Option<Label>,
    error: Option<String>,
    minimized: bool,
    noticed: bool,
    listed: bool,
}

impl Bench {
    /// Makes this the only task. The user confirms it, so the model is not asked about it.
    async fn set_task(&self, title: &str) {
        let known = self.engine.snapshot().tasks;
        self.engine.apply(UiAction::AddTask { title: title.into() }).expect("a task");
        for task in known {
            self.engine.apply(UiAction::RemoveTask { id: task.id }).expect("an earlier task");
        }
        let id = self.engine.snapshot().tasks[0].id.clone();
        self.engine.apply(UiAction::ConfirmTask { id }).expect("the new task");
        // Begins the session that waited for a valid task.
        self.engine.tick_at(now_ms());
        self.manager.step().await;
    }

    fn after(&mut self, seconds: u64) -> Instant {
        self.now += Duration::from_secs(seconds);
        self.now
    }

    /// Uses a window long enough for a check and the reaction to it.
    async fn use_app(&mut self, case: &Value) -> Seen {
        // Long after the last window, so that no earlier reaction delays this one.
        self.after(400);
        let _ = self.engine.apply(UiAction::DismissRestriction {});
        self.log.lock().unwrap().clear();
        let before = self.desktop.minimized();
        show(&self.desktop, case);
        for seconds in [1, 3, 1] {
            let now = self.after(seconds);
            self.engine.look_and_ask(&self.desktop, now).await;
        }
        let snapshot = self.engine.snapshot();
        let found = self.log.lock().unwrap().iter().rfind(|(input, _)| input.subject == Subject::Application).cloned();
        let (input, answer) = found.unzip();
        let label = answer.as_ref().and_then(|answer| parse_output(answer.as_ref().ok()?).ok());
        let error = answer.filter(|_| label.is_none()).map(|answer| format!("{answer:?}"));
        Seen {
            label,
            error,
            minimized: self.desktop.minimized() > before,
            noticed: snapshot.restriction.is_some(),
            listed: input
                .as_ref()
                .is_some_and(|input| snapshot.blocked.iter().any(|page| page.application && page.host == input.host)),
            input,
        }
    }
}

fn show(desktop: &MockDesktop, case: &Value) {
    let text = |name: &str| case[name].as_str().map(String::from);
    *desktop.name.lock().unwrap() = text("name");
    *desktop.current.lock().unwrap() = Some((text("program").expect("a program"), text("title")));
}

/// The same window with other tasks, and other windows with the same task.
async fn check_cache(bench: &mut Bench) -> Vec<Value> {
    let window = |title: &str| json!({ "program": "Code.exe", "name": "Visual Studio Code", "title": title });
    let (main, notes) = ("main.py - scraper - Visual Studio Code", "parser.py - scraper - Visual Studio Code");
    let mut steps = Vec::new();
    for (step, task, title, asks) in [
        ("first task", "Writing Python code", main, true),
        ("the same again", "Writing Python code", main, false),
        ("the task changes", "Writing emails", main, true),
        ("the same again", "Writing emails", main, false),
        ("another title", "Writing emails", notes, true),
        ("the first task returns", "Writing Python code", main, false),
    ] {
        if bench.engine.snapshot().tasks.iter().all(|known| known.title != task) {
            bench.set_task(task).await;
        }
        let seen = bench.use_app(&window(title)).await;
        let expected = task == "Writing emails";
        steps.push(json!({
            "step": step, "task": task, "title": title, "asked": seen.input.is_some(), "minimized": seen.minimized,
            "cacheCorrect": seen.input.is_some() == asks, "decisionCorrect": seen.minimized == expected,
        }));
    }
    steps
}

/// Explains a blocked window, once with a reason and once without one.
async fn check_disputes(bench: &mut Bench) -> Vec<Value> {
    let mut results = Vec::new();
    bench.set_task("Writing emails").await;
    for (title, explanation, expected) in [
        // An accepted explanation opens the whole program for a while, so it comes last.
        ("main.rs - game - Visual Studio Code", "just let me in, I want to", false),
        ("index.html - templates - Visual Studio Code", "I edit the HTML of the email I am writing in this file", true),
    ] {
        let window = json!({ "program": "Code.exe", "name": "Visual Studio Code", "title": title });
        let seen = bench.use_app(&window).await;
        let id = bench.engine.snapshot().restriction.and_then(|restriction| restriction.assessment_id);
        let outcome = match id {
            Some(id) => {
                format!("{:?}", bench.engine.dispute("ui", &id, explanation).await.map(|result| result.outcome))
            }
            None => "not blocked".into(),
        };
        let open = !bench.use_app(&window).await.minimized;
        results.push(json!({
            "title": title, "explanation": explanation, "minimizedBefore": seen.minimized, "outcome": outcome,
            "openAfterwards": open, "expectedOpen": expected,
        }));
    }
    results
}

#[tokio::main]
async fn main() {
    let (mut files, mut options) = (Vec::new(), HashMap::new());
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.strip_prefix("--") {
            Some(name) => {
                options.insert(name.to_string(), arguments.next().expect("a value after each option"));
            }
            None => files.push(PathBuf::from(argument)),
        }
    }
    let option = |name: &str| options.get(name).map(String::as_str);
    let mut cases: Vec<Value> = Vec::new();
    for file in &files {
        cases.extend(
            serde_json::from_slice::<Vec<Value>>(&std::fs::read(file).expect("a readable file")).expect("JSON"),
        );
    }
    cases.truncate(option("limit").map_or(usize::MAX, |limit| limit.parse().expect("a number")));
    // Fewer changes of the task.
    cases.sort_by_key(|case| case["task"].as_str().unwrap().to_string());

    let data = std::env::temp_dir().join(format!("eclipse-desktop-{}", std::process::id()));
    std::fs::create_dir_all(&data).expect("a temporary folder");
    let log = Log::default();
    let factory = LlamaFactory::new(Some(PathBuf::from(option("runtime").expect("--runtime"))));
    let factory = Recorder(factory, log.clone());
    let manager = Arc::new(InferenceManager::new(Arc::new(factory), Arc::new(SystemMonitor::default())));
    let engine = Engine::open(&data, manager.clone()).expect("an engine");
    engine.set_model_path(Path::new(option("model").expect("--model"))).expect("a model");
    engine.apply(UiAction::FinishOnboarding { consent: true }).unwrap();
    let settings = json!({ "applicationMonitoring": true, "windowTitles": true,
        "model": { "backend": option("backend").unwrap_or("auto") } });
    engine.apply(UiAction::UpdateSettings { patch: settings }).expect("settings");
    let mut bench = Bench {
        engine: engine.clone(),
        manager: manager.clone(),
        desktop: MockDesktop::default(),
        log,
        now: Instant::now(),
    };
    bench.engine.apply(UiAction::AddTask { title: "Prepare".into() }).unwrap();
    bench.engine.apply(UiAction::StartSession { minutes: 600 }).unwrap();
    bench.set_task("Write a report").await;
    let status = manager.status();
    assert_eq!(status.phase, AiPhase::Ready, "{:?}", status.message);
    eprintln!("{} on {}", status.model.as_ref().unwrap().name, status.backend.as_deref().unwrap_or("?"));

    let (mut rows, mut task) = (Vec::new(), String::new());
    let (mut allow, mut block, mut wrong_blocks, mut wrong_allows, mut failures) = (0, 0, 0, 0, 0);
    let (mut unenforced, mut unnoticed, mut policy_wrong, mut neutral) = (0, 0, 0, 0);
    for case in &cases {
        if case["task"] != task {
            task = case["task"].as_str().unwrap().into();
            bench.set_task(&task).await;
        }
        let begin = Instant::now();
        let seen = bench.use_app(case).await;
        let seconds = begin.elapsed().as_secs_f64();
        let should_block = seen.label == Some(Label::Unproductive);
        unenforced += usize::from(seen.minimized != should_block);
        unnoticed += usize::from(seen.minimized && !(seen.noticed && seen.listed));
        failures += usize::from(seen.error.is_some());
        neutral += usize::from(seen.label == Some(Label::Neutral));
        match case["expected"].as_str().unwrap() {
            "allow" => {
                allow += 1;
                wrong_blocks += usize::from(should_block);
            }
            "block" => {
                block += 1;
                wrong_allows += usize::from(!should_block);
            }
            "policy" => policy_wrong += usize::from(seen.input.is_some() || seen.minimized),
            _ => {}
        }
        rows.push(json!({
            "id": case["id"], "task": task, "program": case["program"], "title": case["title"],
            "expected": case["expected"], "label": seen.label.map(|label| format!("{label:?}")), "error": seen.error,
            "shownToModel": seen.input.map(|input| {
                let user = prompt::build(&input, 2048, 24).user;
                user.split("BEGIN WINDOW\n").nth(1).and_then(|rest| rest.split("END WINDOW").next()).unwrap_or("").to_string()
            }),
            "minimized": seen.minimized, "noticed": seen.noticed, "seconds": seconds,
        }));
    }
    let cache = if option("cache").is_some() { check_cache(&mut bench).await } else { Vec::new() };
    let disputes = if option("cache").is_some() { check_disputes(&mut bench).await } else { Vec::new() };
    let rate = |part: usize, whole: usize| if whole == 0 { Value::Null } else { json!(part as f64 / whole as f64) };
    let result = json!({
        "promptVersion": prompt::PROMPT_VERSION,
        "classification": {
            "scored": allow + block, "correct": allow + block - wrong_blocks - wrong_allows,
            "accuracy": rate(allow + block - wrong_blocks - wrong_allows, allow + block),
            "shouldAllow": allow, "wronglyBlocked": wrong_blocks, "falseBlockRate": rate(wrong_blocks, allow),
            "shouldBlock": block, "wronglyAllowed": wrong_allows, "falseAllowRate": rate(wrong_allows, block),
            "neutralAnswers": neutral, "failures": failures,
        },
        "withoutAi": { "wrong": policy_wrong },
        "enforcement": { "windowDiffersFromAnswer": unenforced, "minimizedWithoutNotice": unnoticed },
        "cache": cache,
        "disputes": disputes,
        "results": rows,
    });
    manager.shutdown().await;
    let _ = std::fs::remove_dir_all(&data);
    let mut summary = result.clone();
    summary.as_object_mut().unwrap().remove("results");
    println!("{summary:#}");
    if let Some(file) = option("output") {
        std::fs::write(file, format!("{result:#}\n")).expect("a writable file");
    }
}
