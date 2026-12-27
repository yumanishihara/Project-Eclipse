//! Model-independent classification.
//!
//! [`Classifier`] is the only interface the rest of the application knows. A later
//! specialized or distilled model needs a new implementation of it (or only another
//! GGUF file) and no change to the engine.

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

#[derive(Clone, Debug, PartialEq)]
pub struct ClassificationInput {
    pub tasks: Vec<String>,
    pub url: String,
    pub host: String,
    pub page: PageContent,
    /// The user's explanation when a decision is disputed.
    pub explanation: Option<String>,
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
    async fn is_alive(&self) -> bool;
    /// Human-readable description, for example "GPU: NVIDIA GeForce RTX 5050 (CUDA)".
    fn backend(&self) -> String;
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
    pub fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub total_mib: u64,
    pub free_mib: u64,
}

impl Device {
    /// For example "NVIDIA GeForce RTX 5050 (CUDA)".
    pub fn label(&self) -> String {
        format!("{} ({})", self.name, self.id.trim_end_matches(|c: char| c.is_ascii_digit()))
    }
}

/// The GPUs a runtime can use at the moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceReport {
    pub devices: Vec<Device>,
    /// Why the list is empty, if more is known than that there is no GPU.
    pub problem: Option<String>,
}

#[async_trait]
pub trait RuntimeFactory: Send + Sync {
    fn check(&self, config: &ModelConfig) -> Result<ModelInfo, ConfigProblem>;
    async fn devices(&self, config: &ModelConfig) -> DeviceReport;
    /// Starts the model on one GPU, or on the CPU alone without a device.
    async fn start(
        &self,
        config: &ModelConfig,
        resources: &ResourceConfig,
        device: Option<&Device>,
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
