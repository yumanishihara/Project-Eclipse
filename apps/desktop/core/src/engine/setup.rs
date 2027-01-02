//! The first start: how far it is, and the test of the chosen model.

use super::*;
use crate::model::Lesson;
use crate::ui::ModelTest;

/// A processor without a GPU needs this long for its first answer.
const LONGEST_ANSWER: Duration = Duration::from_secs(120);
/// Besides the time that one start of the model may take. A failed start on the GPU is followed by
/// another one on the CPU.
const MARGIN: Duration = Duration::from_secs(60);

pub(super) struct Trial {
    /// The file. A result says nothing about another one.
    model: String,
    /// `None` while it runs.
    problem: Option<String>,
}

impl Inner {
    pub(super) fn trial_runs(&self) -> bool {
        self.trial.as_ref().is_some_and(|trial| trial.problem.is_none())
    }

    pub(super) fn model_test(&self) -> Option<ModelTest> {
        let model = self.state.settings.model.model_path.as_ref()?;
        match &self.trial {
            Some(trial) if trial.model == *model => Some(match &trial.problem {
                None => ModelTest::Running,
                Some(message) => ModelTest::Failed { message: message.clone() },
            }),
            _ => (self.state.setup.tested_model.as_ref() == Some(model)).then_some(ModelTest::Passed),
        }
    }
}

impl Engine {
    pub(super) fn change_setup(&self, inner: &mut Inner, action: UiAction) -> Result<(), String> {
        let setup = &mut inner.state.setup;
        match action {
            UiAction::SetupAt { step } => {
                if !inner.state.onboarded && step != SetupStep::Welcome {
                    return Err("Eclipse needs your agreement first.".into());
                }
                (setup.step, setup.postponed) = (step, false);
            }
            UiAction::Learn { lesson } => learn(&mut setup.learned, lesson),
            UiAction::PostponeSetup {} => setup.postponed = true,
            UiAction::FinishSetup {} => {
                if !inner.state.onboarded {
                    return Err("Eclipse needs your agreement first.".into());
                }
                (setup.finished, setup.postponed) = (true, false);
            }
            UiAction::TestModel {} => {
                let model = inner.state.settings.model.model_path.clone().ok_or("Choose a model first.")?;
                if inner.trial_runs() {
                    return Ok(());
                }
                // An earlier failure would otherwise be the answer.
                if matches!(self.manager.status().phase, AiPhase::Failed | AiPhase::Suspended) {
                    inner.retry += 1;
                }
                inner.trial = Some(Trial { model, problem: None });
                self.try_model.notify_one();
            }
            _ => unreachable!("only actions of the setup"),
        }
        Ok(())
    }

    /// What downloads of models left behind. Safe at any time.
    pub fn tidy_downloads(&self) {
        self.library.tidy();
    }

    pub(super) async fn try_models_when_asked(self: Arc<Self>) {
        loop {
            self.try_model.notified().await;
            self.try_model().await;
        }
    }

    /// Loads the model as a session would and asks about an invented task. It leaves the memory
    /// again after the usual delay, because nothing needs it any more.
    pub async fn try_model(&self) {
        let (model, limit) = {
            let inner = self.lock();
            let Some(trial) = inner.trial.as_ref().filter(|trial| trial.problem.is_none()) else { return };
            let start = Duration::from_secs(inner.state.settings.model.load_timeout_seconds.into());
            (trial.model.clone(), start * 2 + MARGIN)
        };
        let answer = match tokio::time::timeout(limit, self.ask_model(limit)).await {
            Ok(answer) => answer,
            Err(_) => Err("The model did not answer in time. A smaller one may work.".into()),
        };
        let mut inner = self.lock();
        // Another model was chosen meanwhile. It needs a test of its own.
        let still = inner.state.settings.model.model_path.as_ref() == Some(&model);
        match answer {
            Ok(()) => {
                inner.trial = None;
                if still {
                    inner.state.setup.tested_model = Some(model);
                }
            }
            Err(_) if !still => inner.trial = None,
            Err(problem) => {
                inner.state.setup.tested_model = None;
                inner.trial = Some(Trial { model, problem: Some(problem) });
            }
        }
        self.commit(&mut inner, false);
    }

    async fn ask_model(&self, limit: Duration) -> Result<(), String> {
        let input = ClassificationInput {
            subject: Subject::Task,
            tasks: vec!["Write a report about volcanoes".into()],
            ..Default::default()
        };
        loop {
            if !self.model_is_ready(limit).await {
                let status = self.manager.status();
                return Err(status.message.unwrap_or_else(|| "The model could not be started.".into()));
            }
            return match self.manager.classify("setup", &input, LONGEST_ANSWER).await {
                // Which answer does not matter.
                Ok(_) => Ok(()),
                Err(InferenceError::Cancelled) => continue,
                Err(InferenceError::InvalidOutput) => Err("The model gave no usable answer.".into()),
                Err(InferenceError::Timeout) => Err("The model is too slow on this computer.".into()),
                Err(_) => Err("The model stopped before it answered.".into()),
            };
        }
    }
}

fn learn(learned: &mut Vec<Lesson>, lesson: Lesson) {
    if !learned.contains(&lesson) {
        learned.push(lesson);
    }
}
