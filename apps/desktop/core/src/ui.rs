//! The contract between the user interface and the engine.

use crate::engine::Source;
use crate::inference::manager::AiStatus;
use crate::inference::resources::{MemorySample, ProcessMemory};
use crate::model::{Label, Override, Schedule, Session, Settings, Task, UsageLimit};
use crate::util::Millis;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SiteList {
    Strict,
    Whitelist,
    Privacy,
    BlockedApps,
    AllowedApps,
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
    /// The user keeps a task that AI found unclear, or does not want to wait for the check.
    ConfirmTask {
        id: String,
    },
    RemoveFinishedTasks {},
    /// The session begins when the current tasks are checked.
    StartSession {
        minutes: u32,
    },
    ExtendSession {
        minutes: u32,
    },
    /// Also cancels a session that has not begun, and skips a scheduled one.
    StopSession {},
    /// An empty `id` creates a schedule.
    SaveSchedule {
        schedule: Schedule,
    },
    RemoveSchedule {
        id: String,
    },
    /// An empty `id` creates a limit.
    SaveLimit {
        limit: UsageLimit,
    },
    RemoveLimit {
        id: String,
    },
    DismissRestriction {},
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

/// A session that has not begun yet.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    pub state: GateState,
    pub minutes: Option<u32>,
    pub schedule_id: Option<String>,
    pub ends_at: Option<Millis>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GateState {
    /// AI checks the tasks.
    Checking,
    NeedsTask,
    /// A task has to be changed or confirmed.
    Unclear,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitStatus {
    #[serde(flatten)]
    pub limit: UsageLimit,
    /// Observed today. Time without tracking is missing here.
    pub used_seconds: u64,
    pub used_up: bool,
    /// Why the limit cannot be tracked right now.
    pub problem: Option<&'static str>,
}

/// Why an application was minimized.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Restriction {
    pub name: String,
    pub source: Source,
    pub message: String,
    /// The blocked entry that can be disputed.
    pub assessment_id: Option<String>,
}

/// A blocked page or application. It is kept in memory only.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedPage {
    pub assessment_id: String,
    pub title: String,
    /// The website, or the name of the application.
    pub host: String,
    pub application: bool,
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
    pub gate: Option<Gate>,
    pub limits: Vec<LimitStatus>,
    /// Applications can be observed on this system.
    pub desktop_supported: bool,
    pub restriction: Option<Restriction>,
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
    /// Whether every connected browser allows the extension in Incognito windows, if known.
    pub incognito_access: Option<bool>,
    pub extension_id: &'static str,
    pub runtime_release: &'static str,
}
