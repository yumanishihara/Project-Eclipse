//! Runs the evaluation cases through the pipeline of the application: the same prompt, context
//! window, runtime options, grammar, output check, timeout and block decision.
//!
//! ```text
//! cargo run --release -p eclipse-core --example pipeline -- \
//!     --runtime <llama-server> --model <file.gguf> [--context 2048] [--backend auto|gpu|cpu] \
//!     [--reserve 768] [--limit 20] [--output result.json] evaluations/test_cases.json ...
//! ```
//!
//! With `--prompts <file>` instead of a model it only writes the prompts, one JSON object per
//! line, so that the tokenizer of a model can count them. Results of a model with random
//! weights say nothing about quality; the program cannot tell and does not claim anything.

use eclipse_core::inference::llama::LlamaFactory;
use eclipse_core::inference::manager::{AiPhase, InferenceManager};
use eclipse_core::inference::{prompt, ClassificationInput, InferenceError, PageContent, Subject};
use eclipse_core::model::{BackendMode, Label, ModelConfig, Settings};
use eclipse_core::platform::SystemMonitor;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Case {
    id: String,
    expected: Label,
    input: ClassificationInput,
}

fn read_cases(file: &Path) -> Vec<Case> {
    let cases: Vec<Value> = serde_json::from_slice(&std::fs::read(file).expect("a readable file")).expect("JSON");
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    cases
        .iter()
        .map(|case| {
            let page = &case["metadata"];
            let url = text(&page["url"]);
            Case {
                id: text(&case["id"]),
                expected: match case["expected"].as_str() {
                    Some("related") => Label::Productive,
                    Some("uncertain") => Label::Neutral,
                    Some("unrelated") => Label::Unproductive,
                    other => panic!("unknown label {other:?}"),
                },
                input: ClassificationInput {
                    subject: match case["subject"].as_str() {
                        None => Subject::Page,
                        Some("application") => Subject::Application,
                        Some("private") => Subject::PrivateSite,
                        Some("task") => Subject::Task,
                        other => panic!("unknown subject {other:?}"),
                    },
                    tasks: vec![text(&case["assignment"])],
                    host: match case["application"].as_str() {
                        Some(name) => name.to_string(),
                        None => url.split('/').nth(2).unwrap_or_default().to_string(),
                    },
                    program: text(&case["program"]),
                    url,
                    page: PageContent {
                        title: text(&page["title"]),
                        description: page["metaDescription"].as_str().map(String::from),
                        headings: page["headings"].as_array().into_iter().flatten().map(text).collect(),
                        search_query: page["searchQuery"].as_str().map(String::from),
                        // Only the cases for production contain page text, with the default limit of the application.
                        excerpt: text(&page["text"]).chars().take(Settings::default().excerpt_chars as usize).collect(),
                    },
                    explanation: None,
                    incognito: false,
                },
            }
        })
        .collect()
}

#[tokio::main]
async fn main() {
    let mut files = Vec::new();
    let mut options = std::collections::HashMap::new();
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
    let number = |name: &str| option(name).map(|value| value.parse::<u32>().expect("a number"));
    let mut cases: Vec<Case> = files.iter().flat_map(|file| read_cases(file)).collect();
    cases.truncate(number("limit").map_or(usize::MAX, |limit| limit as usize));
    assert!(!cases.is_empty(), "name at least one file with cases");

    let mut config = ModelConfig { model_path: option("model").map(String::from), ..Default::default() };
    config.context_tokens = number("context").unwrap_or(config.context_tokens);
    config.backend = match option("backend") {
        Some("gpu") => BackendMode::Gpu,
        Some("cpu") => BackendMode::Cpu,
        _ => BackendMode::Auto,
    };
    if let Some(file) = option("prompts") {
        let lines: Vec<String> = cases
            .iter()
            .map(|case| {
                let prompt = prompt::build(&case.input, config.context_tokens, config.max_output_tokens);
                json!({ "id": case.id, "system": prompt.system, "user": prompt.user }).to_string()
            })
            .collect();
        std::fs::write(file, lines.join("\n") + "\n").expect("a writable file");
        return;
    }

    let settings = Settings::default();
    let runtime = PathBuf::from(option("runtime").expect("--runtime"));
    let manager = InferenceManager::new(Arc::new(LlamaFactory::new(Some(runtime))), Arc::new(SystemMonitor::default()));
    manager.set_demand(|demand| {
        demand.enabled = true;
        demand.wanted = true;
        demand.model = config.clone();
        if let Some(reserve) = number("reserve") {
            demand.resources.ram_floor_mib = reserve.into();
        }
    });
    manager.step().await;
    let status = manager.status();
    assert_eq!(status.phase, AiPhase::Ready, "{:?}", status.message);
    eprintln!("{} on {}", status.model.as_ref().unwrap().name, status.backend.as_deref().unwrap_or("?"));
    let loaded = manager.runtime_memory();

    let limit = Duration::from_secs(settings.assessment_timeout_seconds.into());
    let blocks = |label: Label| label == Label::Unproductive || (label == Label::Neutral && settings.block_neutral);
    let (mut rows, mut times) = (Vec::new(), Vec::new());
    let (mut exact, mut binary, mut wrong_blocks, mut missed_blocks, mut failures) = (0, 0, 0, 0, 0);
    for case in &cases {
        let begin = Instant::now();
        let answer = manager.classify("pipeline", &case.input, limit).await;
        let seconds = begin.elapsed().as_secs_f64();
        times.push(seconds);
        // A page without an answer stays open, as in the application.
        let (blocked, wanted) = (answer.clone().is_ok_and(blocks), blocks(case.expected));
        exact += usize::from(answer == Ok(case.expected));
        binary += usize::from(blocked == wanted);
        wrong_blocks += usize::from(blocked && !wanted);
        missed_blocks += usize::from(!blocked && wanted);
        failures += usize::from(answer.is_err());
        rows.push(json!({
            "id": case.id, "expected": format!("{:?}", case.expected), "answer": format!("{answer:?}"),
            "blocked": blocked, "seconds": seconds,
        }));
        if answer == Err(InferenceError::Unavailable) {
            panic!("The model is not available any more.");
        }
    }
    times.sort_by(f64::total_cmp);
    let result = json!({
        "cases": cases.len(),
        "threeClassCorrect": exact,
        "decisionCorrect": binary,
        "productiveOrUnclearPagesBlocked": wrong_blocks,
        "unproductivePagesAllowed": missed_blocks,
        "failures": failures,
        "secondsMedian": times[times.len() / 2],
        "secondsMaximum": times.last(),
        "contextTokens": config.context_tokens,
        "promptVersion": prompt::PROMPT_VERSION,
        "status": status,
        "memoryAfterLoading": loaded,
        "memoryAtTheEnd": manager.runtime_memory(),
        "results": rows,
    });
    manager.shutdown().await;
    let mut summary = result.clone();
    summary.as_object_mut().unwrap().remove("results");
    println!("{summary:#}");
    if let Some(file) = option("output") {
        std::fs::write(file, format!("{result:#}\n")).expect("a writable file");
    }
}
