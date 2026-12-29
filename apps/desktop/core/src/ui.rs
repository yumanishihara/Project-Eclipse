//! The contract between the user interface and the engine.

use crate::inference::manager::AiStatus;
use crate::inference::resources::{MemorySample, ProcessMemory};
use crate::model::{Label, Override, Schedule, Session, Settings, Task};
use crate::util::Millis;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SiteList {
    Strict,
    Whitelist,
    Privacy,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum UiAction {
    AddTask {
        title: String,
    },
    UpdateTask {
        id: String,
        title: Option<String>,
        active: Option<bool>,
        done: Option<bool>,
    },
    RemoveTask {
        id: String,
    },
    /// Without `minutes` the session is open-ended.
    StartSession {
        minutes: Option<u32>,
    },
    ExtendSession {
        minutes: u32,
    },
    StopSession {},
    /// An empty `id` creates a schedule.
    SaveSchedule {
        schedule: Schedule,
    },
    RemoveSchedule {
        id: String,
    },
    AddSite {
        list: SiteList,
        pattern: String,
    },
    RemoveSite {
        list: SiteList,
        pattern: String,
    },
    /// A partial settings object. Website lists and program paths have their own actions.
    UpdateSettings {
        patch: Value,
    },
    AddExtensionId {
        id: String,
    },
    RemoveExtensionId {
        id: String,
    },
    RemoveOverride {
        id: String,
    },
    ClearModel {},
    ClearRuntime {},
    RetryAi {},
    ClearCache {},
    DismissNotice {},
    FinishOnboarding {
        consent: bool,
    },
}

/// A blocked page. It is kept in memory only.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedPage {
    pub assessment_id: String,
    pub title: String,
    pub host: String,
    pub label: Label,
    pub blocked_at: Millis,
    /// Set after an accepted dispute.
    pub resolved: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: &'static str,
    pub now: Millis,
    pub onboarded: bool,
    pub notice: Option<String>,
    pub tasks: Vec<Task>,
    pub session: Option<Session>,
    pub schedules: Vec<Schedule>,
    pub next_schedule: Option<Millis>,
    pub overrides: Vec<Override>,
    pub blocked: Vec<BlockedPage>,
    pub settings: Settings,
    pub ai: AiStatus,
    pub memory: MemorySample,
    /// Measured RAM of the AI runtime while it is loaded.
    pub runtime_memory: Option<ProcessMemory>,
    pub cached_decisions: usize,
    pub browser_connections: usize,
    pub extension_id: &'static str,
    pub runtime_release: &'static str,
}
