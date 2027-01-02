//! The contract between the user interface and the engine.

use crate::engine::Source;
use crate::inference::manager::AiStatus;
use crate::inference::resources::{MemorySample, ProcessMemory};
use crate::model::{Label, Lesson, Override, Schedule, Session, Settings, Setup, SetupStep, Task, UsageLimit};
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
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum UiAction {
    AddTask {
        title: String,
    },
    /// The one thing the user does from now on, as entered in the chatbar. Starts a session, or
    /// gives a running one another task as soon as that is accepted.
    DeclareTask {
        title: String,
        minutes: Option<u32>,
    },
    /// Ends the check of a declared task. Its answer has no effect any more.
    CancelTask {},
    /// Ends the check of an explanation from the chatbar.
    CancelDispute {},
    /// The user types a task, so they get more time before the screen is covered.
    Typing {},
    /// The task is finished before its time is over.
    FinishTask {},
    UpdateTask {
        id: String,
        title: Option<String>,
        active: Option<bool>,
        done: Option<bool>,
        summary: Option<String>,
    },
    RemoveTask {
        id: String,
    },
    /// The user keeps a task that AI found unclear, or does not want to wait for the check.
    ConfirmTask {
        id: String,
    },
    RemoveFinishedTasks {},
    /// Everything except what is in use now.
    RemoveAllTasks {},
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
        /// Blocked also without a session.
        #[serde(default)]
        always: bool,
    },
    SetAlways {
        list: SiteList,
        pattern: String,
        always: bool,
    },
    RemoveSite {
        list: SiteList,
        pattern: String,
    },
    /// A partial settings object. Website lists and program paths have their own actions.
    UpdateSettings {
        patch: Value,
    },
    ResetSettings {},
    ResetAdvanced {},
    AddExtensionId {
        id: String,
    },
    RemoveExtensionId {
        id: String,
    },
    RemoveOverride {
        id: String,
    },
    /// Keeps what is temporarily allowed for later sessions with one current task.
    KeepOverride {
        id: String,
        task: String,
    },
    RemoveException {
        id: String,
    },
    /// Opens a restricted browser for a while, to install or repair its extension.
    SetUpBrowser {
        id: String,
    },
    /// Looks for GPUs, to say which models suit this computer.
    CheckHardware {},
    /// Also continues an interrupted download. The model is used when it is complete.
    DownloadModel {
        key: String,
    },
    StopDownload {},
    /// A model that Eclipse downloaded earlier.
    UseModel {
        key: String,
    },
    DeleteModel {
        key: String,
    },
    ClearModel {},
    ClearRuntime {},
    RetryAi {},
    ClearCache {},
    /// Saved decisions, temporary permissions and exceptions of tasks.
    RemoveAllDecisions {},
    DismissNotice {},
    FinishOnboarding {
        consent: bool,
    },
    /// The step of the setup that the user looks at, to continue there after a restart.
    SetupAt {
        step: SetupStep,
    },
    /// The user practiced something in the tutorial. Nothing else happens.
    Learn {
        lesson: Lesson,
    },
    /// The setup does not open by itself any more, but it is not finished.
    PostponeSetup {},
    FinishSetup {},
    /// Loads the chosen model and asks it one question.
    TestModel {},
}

/// Whether the chosen model really works on this computer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ModelTest {
    Running,
    Passed,
    Failed { message: String },
}

/// A session that has not begun yet.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    pub state: GateState,
    pub minutes: Option<u32>,
    pub schedule_id: Option<String>,
    pub ends_at: Option<Millis>,
    /// No schedule: the user keeps AI active outside focus sessions.
    pub open: bool,
    /// The screen is covered until there is a task.
    pub covered: bool,
}

/// The answer to a task from the chatbar.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    /// Another number means another answer.
    pub number: u64,
    pub accepted: bool,
    pub message: String,
    /// The rejected task, which the user can still keep.
    pub task: Option<String>,
}

/// A message that is not essential. Exists only if the user wants them.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct News {
    pub number: u64,
    pub text: String,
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

/// Why the application that was used last stays open: it fits, that is unclear, or there was no
/// check. Never saved.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationCheck {
    pub name: String,
    pub text: String,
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
    /// The browser that has no connection.
    pub browser: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BrowserState {
    Connected,
    /// The extension worked before. Also while the browser is closed.
    Disconnected,
    /// The extension never answered from this browser.
    NotInstalled,
    /// Connected, but it may not work in private windows.
    Incomplete,
    Unsupported,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub firefox: bool,
    pub private_name: &'static str,
    pub extensions_page: &'static str,
    pub state: BrowserState,
    /// Whether the extension may work in private windows, if known.
    pub private_access: Option<bool>,
    /// The browser is restricted when it is used.
    pub restricted: bool,
    /// Left to set the extension up without being minimized.
    pub setup_seconds: Option<u64>,
    /// How often the browser can still be opened for a setup, and when that begins again.
    pub passes_left: u32,
    pub passes_again: Option<Millis>,
}

/// A blocked page or application. It is kept in memory only.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedPage {
    pub assessment_id: String,
    pub title: String,
    /// The website, or the name of the application.
    pub host: String,
    /// The address without its query, or the name again.
    pub address: String,
    pub application: bool,
    pub label: Label,
    pub blocked_at: Millis,
    /// Set after an accepted dispute.
    pub resolved: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    /// Completely on the GPU.
    Gpu,
    /// Shared between GPU and CPU.
    Shared,
    Cpu,
    No,
}

/// A model that Eclipse can download.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogModel {
    pub key: &'static str,
    pub name: &'static str,
    pub parameters: &'static str,
    pub quantization: &'static str,
    pub license: &'static str,
    pub megabytes: u64,
    /// Estimated for the processor alone, and for a dedicated GPU that holds everything.
    pub ram_mib: u64,
    pub vram_mib: u64,
    /// Correct decisions in the evaluation, of `decisions`.
    pub correct: u32,
    pub decisions: u32,
    /// Measured with the prompt of Eclipse, otherwise with another program.
    pub tested_in_eclipse: bool,
    pub caution: Option<&'static str>,
    pub recommended: bool,
    /// The recommended one does not run on this computer. This is the best one that does.
    pub alternative: bool,
    /// Unknown until the hardware was checked.
    pub fit: Option<Fit>,
    pub installed: bool,
    pub selected: bool,
    pub partial_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: &'static str,
    /// The beginning of the commit, in builds of GitHub Actions. Several builds have the same version.
    pub build: Option<&'static str>,
    /// "windows", "macos" or "linux", for words that differ.
    pub platform: &'static str,
    pub now: Millis,
    pub onboarded: bool,
    pub setup: Setup,
    pub model_test: Option<ModelTest>,
    pub notice: Option<String>,
    pub tasks: Vec<Task>,
    pub session: Option<Session>,
    pub gate: Option<Gate>,
    /// A task from the chatbar is being checked.
    pub checking_task: bool,
    /// No session is running, and none of a schedule waits for its task.
    pub can_quit: bool,
    pub verdict: Option<Verdict>,
    pub news: Option<News>,
    /// Settings that would weaken the running focus session cannot be changed.
    pub locked: bool,
    /// Why nothing is checked at the moment although it should be.
    pub problem: Option<String>,
    pub limits: Vec<LimitStatus>,
    /// Applications can be observed on this system.
    pub desktop_supported: bool,
    /// The system lets Eclipse read window titles. Always true on Windows.
    pub title_access: bool,
    pub restriction: Option<Restriction>,
    pub application_check: Option<ApplicationCheck>,
    pub schedules: Vec<Schedule>,
    pub next_schedule: Option<Millis>,
    pub overrides: Vec<Override>,
    pub blocked: Vec<BlockedPage>,
    pub settings: Settings,
    pub ai: AiStatus,
    pub memory: MemorySample,
    /// What the GPUs are and whose memory they use. Empty until the hardware was checked.
    pub gpus: Vec<String>,
    /// Measured RAM of the AI runtime while it is loaded.
    pub runtime_memory: Option<ProcessMemory>,
    pub models: Vec<CatalogModel>,
    pub download: Option<crate::library::Progress>,
    pub cached_decisions: usize,
    pub browser_connections: usize,
    /// Whether every connected browser allows the extension in Incognito windows, if known.
    pub incognito_access: Option<bool>,
    /// Installed or connected browsers.
    pub browsers: Vec<BrowserStatus>,
    pub extension_id: &'static str,
    pub runtime_release: &'static str,
}
