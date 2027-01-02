//! Beginning a session: tasks are declared, checked and only then used.
//!
//! A session starts by itself as soon as every current task is valid. Until then nothing is
//! judged by it. Starting by hand waits without restricting anything. When a schedule
//! begins and no usable task is declared, ordinary websites and applications wait too, and the
//! screen is covered. After a task that ended, the user first gets time to enter the next one.
//!
//! Users can also keep AI active outside focus sessions. Then there is always something to
//! declare: a productive task begins a focus session, a recreational one a leisure period.

use super::*;
use crate::inference::Subject;
use crate::ui::{Gate, GateState, Verdict};
use std::time::Instant;

/// How long a start waits for the model before the tasks count as not checked.
const LONGEST_CHECK: Duration = Duration::from_secs(60);
/// The state of the AI may be outdated for a moment after a change of the settings.
const SETTLE: Duration = Duration::from_millis(1500);

/// How long the user has to begin typing the next task, and after each input.
pub(super) const TYPING: Millis = 30_000;

/// A session that begins when its tasks are valid.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pending {
    pub start: Start,
    pub since: Instant,
    /// Nothing waits before this time, because the user may be typing. `None` means no such time.
    pub quiet_until: Option<Millis>,
    /// Ordinary websites and applications wait, and the screen is covered.
    pub covered: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Start {
    Manual {
        minutes: u32,
    },
    /// `task` is the one that the schedule brings along.
    Scheduled {
        schedule_id: String,
        end: Millis,
        task: Option<String>,
    },
}

impl Inner {
    /// Ordinary websites and applications wait for a task.
    pub(super) fn gate_covers(&self) -> bool {
        let covered = self.schedule_waits() && self.pending.as_ref().is_some_and(|pending| pending.covered);
        (covered || self.open_waits()) && self.gate_state() != GateState::Checking
    }

    /// Covers once the time of the user is over. Returns whether that happened now.
    pub(super) fn cover(&mut self, now: Millis) -> bool {
        let checking = self.gate_state() == GateState::Checking;
        let Some(pending) = self.pending.as_mut().filter(|pending| !pending.covered && !checking) else { return false };
        if !matches!(pending.start, Start::Scheduled { .. }) {
            return false;
        }
        // The clock may have been set back.
        pending.quiet_until = pending.quiet_until.map(|until| until.min(now + TYPING));
        pending.covered = pending.quiet_until.is_none_or(|until| until <= now);
        pending.covered
    }

    pub(super) fn more_time(&mut self, now: Millis) {
        if let Some(pending) = self.pending.as_mut().filter(|pending| !pending.covered) {
            pending.quiet_until = pending.quiet_until.map(|_| now + TYPING);
        }
    }

    /// AI also covers the time outside focus sessions.
    pub(super) fn open_mode(&self) -> bool {
        let settings = &self.state.settings;
        settings.evaluate_outside_sessions && settings.ai_enabled && settings.consent() && !self.closing
    }

    fn open_waits(&self) -> bool {
        self.open_mode() && self.state.session.is_none() && !self.schedule_waits()
    }

    pub(super) fn gate_message(&self) -> &'static str {
        if self.schedule_waits() {
            "A scheduled focus session has begun. Tell Eclipse what you are working on, or skip the session."
        } else {
            "Tell Eclipse what you want to do first. It can also be something recreational."
        }
    }

    pub(super) fn schedule_waits(&self) -> bool {
        !self.closing && matches!(&self.pending, Some(Pending { start: Start::Scheduled { .. }, .. }))
    }

    /// A focus session is running or a schedule waits for one, so the whole blocklist applies.
    pub(super) fn in_focus(&self) -> bool {
        !self.closing && (self.locked() || self.schedule_waits())
    }

    /// A focus session is running.
    pub(super) fn locked(&self) -> bool {
        self.state.session.as_ref().is_some_and(|session| !session.leisure)
    }

    /// Pages and applications are compared with a task or wait for one.
    pub(super) fn focused(&self) -> bool {
        !self.closing && (self.state.session.is_some() || self.schedule_waits() || self.open_waits())
    }

    pub(super) fn gate_state(&self) -> GateState {
        let mut current = self.state.tasks.iter().filter(|task| task.is_current()).peekable();
        if current.peek().is_none() {
            GateState::NeedsTask
        } else if current.any(Task::is_rejected) {
            GateState::Unclear
        } else {
            GateState::Checking
        }
    }

    pub(super) fn gate(&self) -> Option<Gate> {
        let open = self.open_waits();
        let Some(pending) = self.pending.as_ref() else {
            let gate = Gate {
                state: GateState::NeedsTask,
                minutes: None,
                schedule_id: None,
                ends_at: None,
                open,
                covered: false,
            };
            return open.then_some(gate);
        };
        let (minutes, schedule_id, ends_at) = match &pending.start {
            Start::Manual { minutes } => (Some(*minutes), None, None),
            Start::Scheduled { schedule_id, end, .. } => (None, Some(schedule_id.clone()), Some(*end)),
        };
        Some(Gate { state: self.gate_state(), minutes, schedule_id, ends_at, open, covered: pending.covered })
    }

    pub(super) fn can_quit(&self) -> bool {
        let scheduled = self.pending.as_ref().is_some_and(|pending| matches!(pending.start, Start::Scheduled { .. }));
        self.state.session.is_none() && !scheduled
    }

    /// AI is only asked about tasks while a session starts or runs.
    pub(super) fn task_to_check(&self) -> Option<&Task> {
        if self.closing || (self.pending.is_none() && self.state.session.is_none()) {
            return None;
        }
        let waits = |task: &&Task| task.is_current() || self.candidate.as_ref() == Some(&task.id);
        self.state.tasks.iter().filter(waits).find(|task| task.check == TaskCheck::Unchecked)
    }

    pub(super) fn wait_for(&mut self, start: Start) {
        // AI may be available this time.
        let leisure = matches!(start, Start::Manual { .. }) && self.open_mode();
        for task in &mut self.state.tasks {
            if task.check == TaskCheck::NotChecked || (task.check == TaskCheck::Recreational && !leisure) {
                task.check = TaskCheck::Unchecked;
            }
        }
        let scheduled = matches!(start, Start::Scheduled { .. });
        let quiet_until = self.task_ended.take().filter(|_| scheduled).map(|ended| ended + TYPING);
        self.pending = Some(Pending { start, since: Instant::now(), quiet_until, covered: false });
    }

    /// The tasks of a session end with it. They stay in the history.
    pub(super) fn end_session(&mut self, now: Millis) {
        self.state.session = None;
        self.task_ended = Some(now);
        (self.candidate, self.declared) = (None, None);
        for task in &mut self.state.tasks {
            task.active = false;
        }
        self.tell_news("Your session has ended.");
    }

    /// Returns whether decisions may have changed.
    pub(super) fn declare(&mut self, title: &str, minutes: Option<u32>, now: Millis) -> Result<bool, String> {
        let title = task_title(title)?;
        let minutes = minutes.unwrap_or(self.state.settings.default_session_minutes);
        if !(1..=1440).contains(&minutes) {
            return Err("A task can last from 1 minute to 24 hours.".into());
        }
        let leisure = match &self.state.session {
            Some(session) => session.leisure,
            None => self.open_mode() && !self.schedule_waits(),
        };
        let running = self.state.session.is_some();
        self.forget_attempts();
        let index = self.find_or_add(&title, now)?;
        if running && self.state.is_usable(&self.state.tasks[index]) {
            return Err("You are already working on this task.".into());
        }
        let task = &mut self.state.tasks[index];
        task.title = title;
        task.done = false;
        let trusted = matches!(task.check, TaskCheck::Accepted | TaskCheck::Confirmed)
            || (leisure && task.check == TaskCheck::Recreational);
        if !trusted {
            task.check = TaskCheck::Unchecked;
        }
        let id = task.id.clone();
        self.declared = Some(id.clone());
        if running {
            task.active = false;
            self.candidate = Some(id);
            return Ok(false); // Until the answer, the earlier task counts.
        }
        for task in &mut self.state.tasks {
            task.active = task.id == id;
        }
        if !self.schedule_waits() {
            self.wait_for(Start::Manual { minutes });
        }
        Ok(true)
    }

    /// The task of the history with this title, or a new one.
    fn find_or_add(&mut self, title: &str, now: Millis) -> Result<usize, String> {
        let known = self.state.tasks.iter().position(|task| task.title.to_lowercase() == title.to_lowercase());
        if let Some(index) = known {
            return Ok(index);
        }
        if self.state.tasks.len() >= MAX_TASKS {
            // The history makes room by itself, with the task that was not used for the longest time.
            let old = self.state.tasks.iter().enumerate().filter(|(_, task)| !task.is_current());
            let old = old.min_by_key(|(_, task)| task.last_used.unwrap_or(task.created_at));
            let (oldest, _) = old.ok_or("Remove a saved task before adding more.")?;
            self.state.tasks.remove(oldest);
        }
        self.state.tasks.push(Task::new(new_id(), title.into(), now));
        Ok(self.state.tasks.len() - 1)
    }

    /// Uses the task of the schedule that begins. The user chose it when planning, so it counts as
    /// confirmed: the session does not wait for AI, and nobody has to answer a question.
    pub(super) fn assign(&mut self, title: String, now: Millis) {
        self.forget_attempts();
        for task in &mut self.state.tasks {
            task.active = false;
        }
        // Without a current task there is always room.
        let Ok(index) = self.find_or_add(&title, now) else { return };
        let task = &mut self.state.tasks[index];
        (task.title, task.active, task.done) = (title, true, false);
        if task.check != TaskCheck::Accepted {
            task.check = TaskCheck::Confirmed;
        }
        let id = task.id.clone();
        if let Some(Pending { start: Start::Scheduled { task, .. }, .. }) = &mut self.pending {
            *task = Some(id);
        }
    }

    /// Tasks that were only an attempt do not belong to the history.
    fn forget_attempts(&mut self) {
        let attempt = |task: &Task| task.sessions == 0 && task.summary.is_empty() && !task.is_valid();
        let usable: Vec<String> =
            self.state.tasks.iter().filter(|task| self.state.is_usable(task)).map(|task| task.id.clone()).collect();
        let waiting = |task: &Task| task.active || Some(&task.id) == self.candidate.as_ref();
        let dropped: Vec<String> = self
            .state
            .tasks
            .iter()
            .filter(|task| !usable.contains(&task.id) && attempt(task) && (waiting(task) || task.is_rejected()))
            .map(|task| task.id.clone())
            .collect();
        self.state.tasks.retain(|task| !dropped.contains(&task.id));
        (self.candidate, self.declared) = (None, None);
    }

    /// Answers the chatbar as soon as there is an answer.
    pub(super) fn conclude(&mut self) {
        let Some(id) = self.declared.clone() else { return };
        let Some(task) = self.state.tasks.iter().find(|task| task.id == id) else {
            self.declared = None;
            return;
        };
        let (accepted, message) = match task.check {
            TaskCheck::Unchecked => return,
            TaskCheck::Unclear => (false, "Eclipse could not understand this task. Describe it more precisely."),
            TaskCheck::Unproductive => (false, "Task not productive."),
            TaskCheck::NotChecked => (true, "AI was not available, so the task was not checked."),
            _ => (true, ""),
        };
        self.number += 1;
        let task = (!accepted).then_some(id);
        self.verdict = Some(Verdict { number: self.number, accepted, message: message.into(), task });
        self.declared = None;
    }

    /// Goes as far as possible without AI. Returns whether decisions may have changed.
    pub(super) fn advance(&mut self, now: Millis) -> bool {
        if self.pending.is_none() && self.state.session.is_none() {
            return false;
        }
        let mut changed = false;
        let settings = &self.state.settings;
        if !settings.ai_enabled || settings.model.model_path.is_none() {
            let candidate = self.candidate.as_ref();
            for task in self.state.tasks.iter_mut().filter(|task| task.is_current() || candidate == Some(&task.id)) {
                if task.check == TaskCheck::Unchecked {
                    task.check = TaskCheck::NotChecked;
                    changed = true;
                }
            }
        }
        if self.state.session.is_some() {
            return self.replace_task(now) || changed;
        }
        let leisure = self.open_mode() && !self.schedule_waits();
        let fits = |task: &Task| task.is_valid() || (leisure && task.check == TaskCheck::Recreational);
        let mut current = self.state.tasks.iter().filter(|task| task.is_current()).peekable();
        if current.peek().is_none() || !current.all(fits) {
            return changed;
        }
        let leisure = self.state.tasks.iter().any(|task| task.is_current() && task.check == TaskCheck::Recreational);
        let Some(pending) = self.pending.take() else { return changed };
        let (ends_at, schedule_id, assigned_task) = match pending.start {
            Start::Manual { minutes } => (now + Millis::from(minutes) * MINUTE, None, None),
            Start::Scheduled { schedule_id, end, task } => (end, Some(schedule_id), task),
        };
        for task in self.state.tasks.iter_mut().filter(|task| task.is_current()) {
            (task.sessions, task.last_used) = (task.sessions.saturating_add(1), Some(now));
        }
        self.state.session = Some(Session {
            id: new_id(),
            started_at: now,
            ends_at: Some(ends_at),
            schedule_id,
            leisure,
            assigned_task,
        });
        self.task_ended = None;
        self.tell_news(if leisure { "Your time has begun." } else { "Your focus session has begun." });
        true
    }

    /// Uses the task that was declared for the running session, once it was accepted.
    fn replace_task(&mut self, now: Millis) -> bool {
        let Some(id) = self.candidate.clone() else { return false };
        let leisure = self.state.session.as_ref().is_some_and(|session| session.leisure);
        let Some(task) = self.state.tasks.iter().find(|task| task.id == id) else {
            self.candidate = None;
            return false;
        };
        if task.check == TaskCheck::Unchecked {
            return false;
        }
        self.candidate = None;
        if !task.is_valid() && !(leisure && task.check == TaskCheck::Recreational) {
            return false; // Rejected: the earlier task goes on.
        }
        for task in &mut self.state.tasks {
            task.active = task.id == id;
            if task.active {
                (task.sessions, task.last_used) = (task.sessions.saturating_add(1), Some(now));
            }
        }
        true
    }

    /// Recreational tasks are accepted where the user may declare them.
    fn allows_leisure(&self) -> bool {
        match &self.state.session {
            Some(session) => session.leisure,
            None => self.open_mode() && !self.schedule_waits(),
        }
    }
}

impl Engine {
    pub(super) fn cancel_task(&self, inner: &mut Inner) {
        if inner.declared.is_none() {
            return;
        }
        inner.epoch += 1;
        let id = inner.declared.take();
        for task in inner.state.tasks.iter_mut().filter(|task| Some(&task.id) == id.as_ref()) {
            // Dropped below, unless it belongs to the history.
            task.check = TaskCheck::Unclear;
        }
        if matches!(&inner.pending, Some(Pending { start: Start::Manual { .. }, .. })) {
            inner.pending = None;
        }
        inner.forget_attempts();
        for task in inner.state.tasks.iter_mut().filter(|task| Some(&task.id) == id.as_ref()) {
            (task.active, task.check) = (false, TaskCheck::Unchecked);
        }
        self.manager.cancel("task");
        // Pages of a running session are compared with the same task as before.
        self.commit(inner, inner.state.session.is_none());
    }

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
            let (id, title, since, timeout, epoch) = {
                let inner = self.lock();
                let Some(task) = inner.task_to_check() else { return };
                let timeout = Duration::from_secs(inner.state.settings.assessment_timeout_seconds.into());
                let since = inner.pending.as_ref().map_or_else(Instant::now, |pending| pending.since);
                (task.id.clone(), task.title.clone(), since, timeout, inner.epoch)
            };
            let check = if self.model_is_ready(since).await {
                let input =
                    ClassificationInput { subject: Subject::Task, tasks: vec![title.clone()], ..Default::default() };
                match self.manager.classify("task", &input, timeout).await {
                    // Something changed. Look again whether the task still has to be checked.
                    Err(InferenceError::Cancelled) => continue,
                    Ok(Label::Productive) => TaskCheck::Accepted,
                    Ok(Label::Unproductive) => TaskCheck::Unproductive,
                    Ok(Label::Neutral) => TaskCheck::Unclear,
                    Err(_) => TaskCheck::NotChecked,
                }
            } else {
                TaskCheck::NotChecked
            };
            let mut inner = self.lock();
            // The situation may have changed meanwhile. Then the question is asked again.
            if inner.epoch != epoch {
                continue;
            }
            let check = match check {
                TaskCheck::Unproductive if inner.allows_leisure() => TaskCheck::Recreational,
                check => check,
            };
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
