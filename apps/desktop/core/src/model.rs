//! Persisted application state and the vocabulary shared by all components.

use crate::util::Millis;
use serde::{Deserialize, Serialize};

/// Including the finished ones, which are the history.
pub const MAX_TASKS: usize = 200;
pub const MAX_SUMMARY_CHARS: usize = 300;
pub const MAX_EXCEPTIONS: usize = 50;
pub const MAX_TASK_CHARS: usize = 200;
pub const MAX_LIST_ENTRIES: usize = 1000;
pub const MAX_SCHEDULES: usize = 50;
pub const MAX_EXPLANATION_CHARS: usize = 500;
pub const MAX_LIMITS: usize = 100;

/// The label a classifier assigns. This is an observation, not an enforcement decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Label {
    Productive,
    Neutral,
    Unproductive,
}

/// Whether a declared task may guide a session. A task that is unchecked or unclear does not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskCheck {
    /// New or changed. It is checked when a session starts, or at once during a session.
    #[default]
    Unchecked,
    /// AI found it clear and productive.
    Accepted,
    /// AI did not, so the user has to change or confirm it.
    Unclear,
    /// The user confirmed it.
    Confirmed,
    /// AI was not available. It is valid for this session and checked again for the next one.
    NotChecked,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    /// The user is working on this now. Only active tasks reach the classifier.
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub check: TaskCheck,
    #[serde(default)]
    pub created_at: Millis,
    /// Written by the user, to recognize the task later. AI does not see it.
    #[serde(default)]
    pub summary: String,
    /// In how many sessions it was a current task.
    #[serde(default)]
    pub sessions: u32,
    #[serde(default)]
    pub last_used: Option<Millis>,
    #[serde(default)]
    pub exceptions: Vec<Exception>,
}

/// A page or application that AI accepted after an explanation and that the user then kept for
/// this one task. Never created by itself, and never for a page in a private window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exception {
    pub id: String,
    /// As in [`Override`]: a keyed digest instead of the address.
    #[serde(default)]
    pub page_key: String,
    pub host: String,
    pub created_at: Millis,
}

impl Task {
    pub fn is_current(&self) -> bool {
        self.active && !self.done
    }
    pub fn is_valid(&self) -> bool {
        matches!(self.check, TaskCheck::Accepted | TaskCheck::Confirmed | TaskCheck::NotChecked)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LimitKind {
    Website,
    Application,
}

/// A daily time limit for something the user picked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLimit {
    pub id: String,
    pub kind: LimitKind,
    /// An entry as in the blocklist, or the name of a program.
    pub target: String,
    pub minutes_per_day: u32,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub started_at: Millis,
    /// `None` only in files of earlier versions, which had open-ended sessions.
    pub ends_at: Option<Millis>,
    /// Set when a schedule started the session.
    #[serde(default)]
    pub schedule_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: String,
    pub name: String,
    /// 0 is Monday and 6 is Sunday.
    pub days: Vec<u8>,
    /// Minutes after local midnight. An end at or before the start is on the next day.
    pub start_minute: u16,
    pub end_minute: u16,
    pub enabled: bool,
}

/// A scheduled session the user ended early. It must not start again in the same window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dismissed {
    pub schedule_id: String,
    pub until: Millis,
}

/// A temporary permission created by a dispute. It covers one page, for one set of
/// tasks, in one session, until it expires.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    pub id: String,
    /// Keyed digest of the page address. The address itself is not stored.
    pub page_key: String,
    pub host: String,
    pub tasks_key: String,
    pub session_id: String,
    pub created_at: Millis,
    pub expires_at: Millis,
    /// True if AI was unavailable, so the explanation was never assessed.
    #[serde(default)]
    pub provisional: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssessingDisplay {
    /// A small label in the corner; the page stays usable.
    #[default]
    Indicator,
    /// The page is covered until the decision arrives.
    Overlay,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendMode {
    /// GPU, split between GPU and CPU, or CPU, whichever fits.
    #[default]
    Auto,
    /// Only a GPU, or a split if the model does not fit. Never the CPU alone.
    Gpu,
    /// Never the GPU.
    Cpu,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelConfig {
    /// A GGUF file chosen by the user.
    pub model_path: Option<String>,
    /// A `llama-server` chosen by the user. `None` uses the one shipped with Eclipse.
    pub runtime_path: Option<String>,
    pub backend: BackendMode,
    /// Fixed number of GPU layers. `None` lets llama.cpp fit the model to free memory.
    pub gpu_layers: Option<u32>,
    /// `None` uses half of the logical processors, at most 8.
    pub threads: Option<u32>,
    pub context_tokens: u32,
    pub max_output_tokens: u32,
    pub load_timeout_seconds: u32,
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            model_path: None,
            runtime_path: None,
            backend: BackendMode::Auto,
            gpu_layers: None,
            threads: None,
            context_tokens: 2048,
            max_output_tokens: 24,
            load_timeout_seconds: 180,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResourceConfig {
    /// Suspend AI if less RAM than this stays available, and leave it free when the model is
    /// loaded. Not used if a dedicated GPU holds the whole model.
    pub ram_floor_mib: u64,
    /// Suspend AI if less dedicated GPU memory than this stays free.
    pub vram_floor_mib: u64,
    /// GPU memory left free when the model is loaded.
    pub vram_margin_mib: u64,
    /// RAM for llama.cpp and the GPU driver when a part of the model stays in RAM. An earlier
    /// version stored an estimate that was too high as `gpuRamOverheadMib`.
    pub gpu_host_ram_mib: u64,
    /// How long a limit must be exceeded before AI is suspended.
    pub sustained_seconds: u32,
    /// How long AI stays suspended before memory is checked again.
    pub cooldown_seconds: u32,
    /// How long the model stays loaded after the last session ended.
    pub release_delay_seconds: u32,
    /// The name of the setting above in earlier versions, where the default was 60.
    #[serde(skip_serializing)]
    pub idle_unload_seconds: Option<u32>,
}

impl Default for ResourceConfig {
    fn default() -> Self {
        // The floors follow the limits measured in evaluations/models.json.
        Self {
            ram_floor_mib: 768,
            vram_floor_mib: 256,
            vram_margin_mib: 768,
            // Ollama on an RTX 5050 with Qwen3.5-4B Q4_K_M took 907 to 1011 MiB, of which 515 MiB
            // were token embeddings, which Eclipse puts on the GPU (evaluations/results).
            gpu_host_ram_mib: 640,
            sustained_seconds: 6,
            cooldown_seconds: 120,
            release_delay_seconds: 0,
            idle_unload_seconds: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub strict_list: Vec<String>,
    pub whitelist: Vec<String>,
    pub privacy_list: Vec<String>,
    /// Also protect well-known sensitive sites and private network addresses.
    pub builtin_privacy: bool,
    pub strict_outside_sessions: bool,
    /// The user agreed that page text may be read during focus sessions.
    pub page_reading_consent: bool,
    /// The user agreed that Eclipse may see which application is in the foreground, for
    /// sessions and for limits. Independent of both browser permissions.
    pub application_monitoring: bool,
    /// The user also agreed that window titles are read during sessions.
    pub window_titles: bool,
    /// Applications that are always blocked during sessions, and ones that never are.
    pub strict_apps: Vec<String>,
    pub allowed_apps: Vec<String>,
    pub ai_enabled: bool,
    pub block_neutral: bool,
    pub assessing_display: AssessingDisplay,
    pub excerpt_chars: u32,
    pub assessment_timeout_seconds: u32,
    pub cache_hours: u32,
    pub override_minutes: u32,
    pub default_session_minutes: u32,
    pub model: ModelConfig,
    pub resources: ResourceConfig,
    /// Chrome extension IDs allowed besides the official one.
    pub extra_extension_ids: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            // The five sites the extension has always offered to block.
            strict_list: ["facebook.com", "instagram.com", "tiktok.com", "x.com", "youtube.com"]
                .map(String::from)
                .to_vec(),
            whitelist: Vec::new(),
            privacy_list: Vec::new(),
            builtin_privacy: true,
            strict_outside_sessions: false,
            page_reading_consent: false,
            application_monitoring: false,
            window_titles: false,
            strict_apps: Vec::new(),
            allowed_apps: Vec::new(),
            ai_enabled: true,
            block_neutral: false,
            assessing_display: AssessingDisplay::Indicator,
            excerpt_chars: 1000,
            assessment_timeout_seconds: 20,
            cache_hours: 12,
            override_minutes: 60,
            default_session_minutes: 50,
            model: ModelConfig::default(),
            resources: ResourceConfig::default(),
            extra_extension_ids: Vec::new(),
        }
    }
}

impl Settings {
    /// Forces every number into a range the application can work with.
    pub fn clamp(&mut self) {
        self.excerpt_chars = self.excerpt_chars.clamp(0, 4000);
        self.assessment_timeout_seconds = self.assessment_timeout_seconds.clamp(3, 120);
        self.cache_hours = self.cache_hours.clamp(0, 168);
        self.override_minutes = self.override_minutes.clamp(5, 480);
        self.default_session_minutes = self.default_session_minutes.clamp(1, 720);
        let model = &mut self.model;
        model.context_tokens = model.context_tokens.clamp(1024, 32768);
        model.max_output_tokens = model.max_output_tokens.clamp(8, 256);
        model.load_timeout_seconds = model.load_timeout_seconds.clamp(10, 900);
        model.threads = model.threads.map(|threads| threads.clamp(1, 128));
        model.gpu_layers = model.gpu_layers.map(|layers| layers.min(999));
        let resources = &mut self.resources;
        resources.ram_floor_mib = resources.ram_floor_mib.clamp(256, 65536);
        resources.vram_floor_mib = resources.vram_floor_mib.clamp(0, 65536);
        resources.vram_margin_mib = resources.vram_margin_mib.clamp(128, 65536);
        resources.gpu_host_ram_mib = resources.gpu_host_ram_mib.clamp(256, 65536);
        resources.sustained_seconds = resources.sustained_seconds.clamp(1, 120);
        resources.cooldown_seconds = resources.cooldown_seconds.clamp(10, 3600);
        // A value the user chose stays. The earlier default is replaced by the new one.
        if let Some(seconds) = resources.idle_unload_seconds.take().filter(|seconds| *seconds != 60) {
            resources.release_delay_seconds = seconds;
        }
        resources.release_delay_seconds = resources.release_delay_seconds.min(3600);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Persisted {
    pub schema_version: u32,
    /// Random key for the digests in the cache and in overrides.
    pub install_key: String,
    pub onboarded: bool,
    pub settings: Settings,
    pub tasks: Vec<Task>,
    pub session: Option<Session>,
    pub schedules: Vec<Schedule>,
    pub limits: Vec<UsageLimit>,
    pub dismissed: Vec<Dismissed>,
    pub overrides: Vec<Override>,
}

pub const SCHEMA_VERSION: u32 = 1;

impl Default for Persisted {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            install_key: crate::util::random_hex(32),
            onboarded: false,
            settings: Settings::default(),
            tasks: Vec::new(),
            session: None,
            schedules: Vec::new(),
            limits: Vec::new(),
            dismissed: Vec::new(),
            overrides: Vec::new(),
        }
    }
}

impl Persisted {
    pub fn active_tasks(&self) -> Vec<String> {
        self.tasks.iter().filter(|task| task.is_current()).map(|task| task.title.clone()).collect()
    }

    /// The tasks decisions are based on.
    pub fn valid_tasks(&self) -> Vec<String> {
        self.tasks.iter().filter(|task| task.is_current() && task.is_valid()).map(|task| task.title.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_memory_estimate_is_not_used_any_more() {
        let old = r#"{"ramFloorMib":900,"gpuRamOverheadMib":1536}"#;
        let resources: ResourceConfig = serde_json::from_str(old).unwrap();
        assert_eq!((resources.ram_floor_mib, resources.gpu_host_ram_mib), (900, 640));
    }
}
