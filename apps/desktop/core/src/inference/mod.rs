//! Model-independent classification.
//!
//! [`Classifier`] is the only interface the rest of the application knows. A later
//! specialized or distilled model needs a new implementation of it (or only another
//! GGUF file) and no change to the engine.

pub mod diagnostics;
pub mod gguf;
pub mod llama;
pub mod manager;
#[cfg(any(test, feature = "mock-provider"))]
pub mod mock;
pub mod prompt;
pub mod resources;

use crate::model::{Label, ModelConfig, ResourceConfig};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What the extension read from a page. All of it is untrusted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageContent {
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub headings: Vec<String>,
    #[serde(default)]
    pub search_query: Option<String>,
    #[serde(default)]
    pub excerpt: String,
}

/// What a classifier is asked about. The labels mean the same for all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Subject {
    #[default]
    Page,
    /// A registered private website. `url` is its host name, or its address if it has none. The
    /// page is empty, because it is never read.
    PrivateSite,
    /// `host` is the name, `program` the file name, and `page.title` the title of the window, if
    /// it may be read.
    Application,
    /// Is `tasks[0]` a clear and productive task? The page is empty.
    Task,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClassificationInput {
    pub subject: Subject,
    pub tasks: Vec<String>,
    pub url: String,
    pub host: String,
    /// The file name of an application.
    pub program: String,
    pub page: PageContent,
    /// The user's explanation when a decision is disputed.
    pub explanation: Option<String>,
    /// The runtime must not keep or reuse anything it computed for this request.
    pub incognito: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InferenceError {
    /// No model is ready. The caller falls back to traditional blocking.
    Unavailable,
    /// A newer request for the same tab replaced this one.
    Cancelled,
    Busy,
    Timeout,
    /// The model answered with something that is not a valid classification.
    InvalidOutput,
    Runtime(String),
}

#[async_trait]
pub trait Classifier: Send + Sync {
    /// Returns the raw answer. The manager validates it with [`parse_output`].
    async fn classify(&self, input: &ClassificationInput) -> Result<String, InferenceError>;
    /// Replaces what the runtime still holds of the last request, so that nothing can be reused.
    /// False if that is not certain.
    async fn clear(&self) -> bool;
    /// Reads the instructions for pages again, so that the next page needs less time. Fails if the
    /// runtime does not answer.
    async fn warm(&self) -> Result<(), InferenceError>;
    /// Tokens the last request took over from an earlier one, if the runtime reports it.
    fn reused_tokens(&self) -> Option<u64> {
        None
    }
    async fn is_alive(&self) -> bool;
    /// Human-readable description, for example "GPU: NVIDIA GeForce RTX 5050 (CUDA)".
    fn backend(&self) -> String;
    /// Technical facts for the diagnostic log. Must not contain anything about pages.
    fn details(&self) -> String {
        String::new()
    }
    /// Measured memory of the runtime.
    fn memory(&self) -> Option<resources::ProcessMemory> {
        None
    }
    async fn shutdown(&self);
}

/// Why a configuration cannot be started at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigProblem {
    NoModel,
    BadModel(String),
    NoRuntime(String),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub name: String,
    pub architecture: String,
    pub size_mib: u64,
    /// Changes when the file changes; part of the decision cache key.
    #[serde(skip)]
    pub fingerprint: String,
    #[serde(skip)]
    pub layout: Layout,
}

/// Facts from the file that decide how much memory the model needs, and where.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Layout {
    /// The token embeddings. llama.cpp keeps them in RAM unless it is told otherwise.
    pub embedding_mib: u64,
    /// Weights that always stay in RAM.
    pub ram_only_mib: u64,
    /// The output layer uses the token embeddings, which can need a second copy of them.
    pub tied: bool,
    /// Layers without the output layer, or 0 if unknown.
    pub layers: u32,
    /// Memory of the context for each token, or 0 if unknown.
    pub kv_bytes_per_token: u64,
    /// One copy of the state that layers without ordinary attention keep, or 0 if unknown.
    pub state_mib: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub total_mib: u64,
    pub free_mib: u64,
}

/// Where the memory of a GPU is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuMemory {
    /// Its own, besides the RAM.
    Dedicated,
    /// Ordinary RAM, which an integrated GPU uses.
    Shared,
    /// The RAM of a Mac. The GPU uses the weights where they are.
    Unified,
}

impl Device {
    /// What the numbers of llama.cpp mean. Only for a dedicated GPU are they memory of its own.
    /// Metal reports the amount that Apple recommends for one program, less what llama.cpp itself
    /// has taken, however full the RAM is.
    pub fn describe_memory(&self) -> String {
        let Self { free_mib, total_mib, .. } = self;
        match self.memory() {
            GpuMemory::Dedicated => format!("{free_mib} of {total_mib} MB of its own memory are free"),
            GpuMemory::Shared => format!("it uses system RAM, at most {free_mib} MB of it"),
            GpuMemory::Unified => {
                format!("it uses system RAM, and Metal recommends at most {free_mib} MB for one program")
            }
        }
    }

    pub fn describe(&self) -> String {
        format!("{}: {}", self.label(), self.describe_memory())
    }

    /// For example "NVIDIA GeForce RTX 5050 (CUDA)".
    pub fn label(&self) -> String {
        format!("{} ({})", self.name, self.id.trim_end_matches(|c: char| c.is_ascii_digit()))
    }
}

/// The GPUs a runtime can use at the moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceReport {
    pub devices: Vec<Device>,
    /// Why a GPU is missing, if more is known than that there is none.
    pub problem: Option<String>,
}

/// One way to start the model, with an estimate of the free memory it takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Attempt {
    /// `None` stands for the CPU alone.
    pub device: Option<Device>,
    /// Everything on the GPU. Otherwise llama.cpp shares the layers between GPU and CPU.
    pub whole: bool,
    /// Weights of the model are in RAM, so it needs more of it.
    pub host_weights: bool,
    /// On the CPU: without a faster but larger arrangement of the weights.
    pub compact: bool,
    /// On the CPU: keeps the instructions for pages while the model answers other questions.
    pub separate: bool,
    pub ram_mib: u64,
    pub vram_mib: u64,
}

impl Attempt {
    /// All weights are in the memory of a dedicated GPU, and only the program itself is in RAM.
    pub fn only_on_gpu(&self) -> bool {
        self.whole && !self.host_weights
    }

    /// The expected need, for the log and the settings.
    pub fn estimate(&self) -> String {
        match &self.device {
            None => format!("about {} MB of RAM", self.ram_mib),
            Some(device) if device.is_integrated() => {
                format!("about {} MB of RAM, which this GPU shares with the CPU", self.ram_mib)
            }
            Some(_) => format!("about {} MB of RAM and {} MB of GPU memory", self.ram_mib, self.vram_mib),
        }
    }

    pub fn label(&self) -> String {
        match &self.device {
            None if self.compact => "CPU, saving memory".into(),
            None => "CPU".into(),
            Some(device) if self.whole => format!("{}, whole model", device.label()),
            Some(device) => format!("{}, shared with the CPU", device.label()),
        }
    }
}

#[async_trait]
pub trait RuntimeFactory: Send + Sync {
    fn check(&self, config: &ModelConfig) -> Result<ModelInfo, ConfigProblem>;
    async fn devices(&self, config: &ModelConfig) -> DeviceReport;
    /// Whether the runtime is the release Eclipse was developed with. Only then all options
    /// are known, for example for a model that is completely on the GPU.
    fn is_pinned(&self, config: &ModelConfig) -> bool;
    async fn start(
        &self,
        config: &ModelConfig,
        resources: &ResourceConfig,
        attempt: &Attempt,
    ) -> Result<Arc<dyn Classifier>, String>;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    classification: Label,
}

/// Accepts exactly `{"classification": "<LABEL>"}` and nothing else.
pub fn parse_output(raw: &str) -> Result<Label, InferenceError> {
    if raw.len() > 1024 {
        return Err(InferenceError::InvalidOutput);
    }
    serde_json::from_str::<Output>(raw.trim())
        .map(|output| output.classification)
        .map_err(|_| InferenceError::InvalidOutput)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_structured_output_is_accepted() {
        assert_eq!(parse_output(r#"{"classification":"PRODUCTIVE"}"#), Ok(Label::Productive));
        assert_eq!(parse_output(" {\"classification\": \"NEUTRAL\"}\n"), Ok(Label::Neutral));
        assert_eq!(parse_output(r#"{"classification":"UNPRODUCTIVE"}"#), Ok(Label::Unproductive));
        for raw in [
            "",
            "PRODUCTIVE",
            "{}",
            r#"{"classification":"productive"}"#,
            r#"{"classification":"BLOCK"}"#,
            r#"{"classification":["PRODUCTIVE"]}"#,
            r#"{"classification":"PRODUCTIVE","note":"x"}"#,
            r#"{"classification":"PRODUCTIVE"} extra"#,
            r#"{"classification":"PRODUC"#,
        ] {
            assert_eq!(parse_output(raw), Err(InferenceError::InvalidOutput), "{raw}");
        }
        assert_eq!(parse_output(&" ".repeat(5000)), Err(InferenceError::InvalidOutput));
    }
}
