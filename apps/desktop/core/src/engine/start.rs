//! Beginning a session: tasks are declared, checked and only then used.
//!
//! A session starts by itself as soon as every current task is valid. Until then nothing is
//! judged by it. Starting by hand waits without restricting anything. When a schedule
//! begins and no usable task is declared, ordinary websites and applications wait too.

use super::*;
use crate::inference::Subject;
use crate::ui::{Gate, GateState};
use std::time::Instant;

/// How long a start waits for the model before the tasks count as not checked.
const LONGEST_CHECK: Duration = Duration::from_secs(60);
/// The state of the AI may be outdated for a moment after a change of the settings.
const SETTLE: Duration = Duration::from_millis(1500);

/// A session that begins when its tasks are valid.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pending {
    pub start: Start,
    pub since: Instant,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Start {
    Manual { minutes: u32 },
    Scheduled { schedule_id: String, end: Millis },
}

impl Inner {
    /// Waits for the user because of a schedule.
    pub(super) fn gate_covers(&self) -> bool {
        self.schedule_waits() && self.gate_state() != GateState::Checking
    }

    pub(super) fn schedule_waits(&self) -> bool {
        !self.closing && matches!(&self.pending, Some(Pending { start: Start::Scheduled { .. }, .. }))
    }

    /// A session is running or a schedule waits for one, so the blocklist applies.
    pub(super) fn focused(&self) -> bool {
        !self.closing && (self.state.session.is_some() || self.schedule_waits())
    }

    fn gate_state(&self) -> GateState {
        let mut current = self.state.tasks.iter().filter(|task| task.is_current()).peekable();
        if current.peek().is_none() {
            GateState::NeedsTask
        } else if current.any(|task| task.check == TaskCheck::Unclear) {
            GateState::Unclear
        } else {
            GateState::Checking
        }
    }

    pub(super) fn gate(&self) -> Option<Gate> {
        let pending = self.pending.as_ref()?;
        let (minutes, schedule_id, ends_at) = match &pending.start {
            Start::Manual { minutes } => (Some(*minutes), None, None),
            Start::Scheduled { schedule_id, end } => (None, Some(schedule_id.clone()), Some(*end)),
        };
        Some(Gate { state: self.gate_state(), minutes, schedule_id, ends_at })
    }

    /// AI is only asked about tasks while a session starts or runs.
    pub(super) fn task_to_check(&self) -> Option<&Task> {
        if self.closing || (self.pending.is_none() && self.state.session.is_none()) {
            return None;
        }
        self.state.tasks.iter().find(|task| task.is_current() && task.check == TaskCheck::Unchecked)
    }

    pub(super) fn wait_for(&mut self, start: Start) {
        // AI may be available this time.
        for task in &mut self.state.tasks {
            if task.check == TaskCheck::NotChecked {
                task.check = TaskCheck::Unchecked;
            }
        }
        self.pending = Some(Pending { start, since: Instant::now() });
    }

    /// Goes as far as possible without AI. Returns whether decisions may have changed.
    pub(super) fn advance(&mut self, now: Millis) -> bool {
        if self.pending.is_none() && self.state.session.is_none() {
            return false;
        }
        let mut changed = false;
        let settings = &self.state.settings;
        if !settings.ai_enabled || settings.model.model_path.is_none() {
            for task in self.state.tasks.iter_mut().filter(|task| task.is_current()) {
                if task.check == TaskCheck::Unchecked {
                    task.check = TaskCheck::NotChecked;
                    changed = true;
                }
            }
        }
        if self.pending.is_none() {
            return changed;
        }
        let mut current = self.state.tasks.iter().filter(|task| task.is_current()).peekable();
        if current.peek().is_none() || !current.all(Task::is_valid) {
            return changed;
        }
        let Some(pending) = self.pending.take() else { return changed };
        let (ends_at, schedule_id) = match pending.start {
            Start::Manual { minutes } => (now + Millis::from(minutes) * MINUTE, None),
            Start::Scheduled { schedule_id, end } => (end, Some(schedule_id)),
        };
        for task in self.state.tasks.iter_mut().filter(|task| task.is_current()) {
            (task.sessions, task.last_used) = (task.sessions.saturating_add(1), Some(now));
        }
        self.state.session = Some(Session { id: new_id(), started_at: now, ends_at: Some(ends_at), schedule_id });
        true
    }
}

impl Engine {
    /// Checks tasks whenever a session needs it. Never returns.
    pub(super) async fn check_tasks_forever(self: Arc<Self>) {
        let mut changes = self.changes();
        loop {
            changes.borrow_and_update();
            self.check_tasks().await;
            let _ = changes.changed().await;
        }
    }

    /// Checks every task that a starting or running session needs, one after the other.
    pub async fn check_tasks(&self) {
        loop {
            let (id, title, since, timeout) = {
                let inner = self.lock();
                let Some(task) = inner.task_to_check() else { return };
                let timeout = Duration::from_secs(inner.state.settings.assessment_timeout_seconds.into());
                let since = inner.pending.as_ref().map_or_else(Instant::now, |pending| pending.since);
                (task.id.clone(), task.title.clone(), since, timeout)
            };
            let check = if self.model_is_ready(since).await {
                let input =
                    ClassificationInput { subject: Subject::Task, tasks: vec![title.clone()], ..Default::default() };
                match self.manager.classify("task", &input, timeout).await {
                    // Something changed. Look again whether the task still has to be checked.
                    Err(InferenceError::Cancelled) => continue,
                    Ok(Label::Productive) => TaskCheck::Accepted,
                    Ok(_) => TaskCheck::Unclear,
                    Err(_) => TaskCheck::NotChecked,
                }
            } else {
                TaskCheck::NotChecked
            };
            let mut inner = self.lock();
            // The user may have changed or confirmed it meanwhile.
            let task = inner.state.tasks.iter_mut().find(|task| task.id == id && task.title == title);
            if let Some(task) = task.filter(|task| task.check == TaskCheck::Unchecked) {
                task.check = check;
                inner.advance(now_ms());
                self.commit(&mut inner, true);
            }
        }
    }

    /// Waits for the model as long as it can still become ready in time.
    async fn model_is_ready(&self, since: Instant) -> bool {
        let limit = LONGEST_CHECK.saturating_sub(since.elapsed());
        let mut status = self.manager.subscribe();
        let wait = async {
            loop {
                let phase = status.borrow_and_update().phase;
                match phase {
                    AiPhase::Ready => return true,
                    AiPhase::Idle | AiPhase::Loading => {}
                    _ => match tokio::time::timeout(SETTLE, status.changed()).await {
                        Ok(Ok(())) => continue,
                        _ => return false,
                    },
                }
                if status.changed().await.is_err() {
                    return false;
                }
            }
        };
        tokio::time::timeout(limit, wait).await.unwrap_or(false)
    }
}

/// Refuses what cannot be a task. Whether it is a useful one is a question for AI.
pub(super) fn task_title(raw: &str) -> Result<String, String> {
    let title = clean_text(raw, MAX_TASK_CHARS);
    if title.is_empty() {
        return Err("Describe the task first.".into());
    }
    let letters: std::collections::HashSet<char> = title.to_lowercase().chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() < 2 {
        return Err("Describe the task with a few words, for example: Biology chapter 4.".into());
    }
    Ok(title)
}
