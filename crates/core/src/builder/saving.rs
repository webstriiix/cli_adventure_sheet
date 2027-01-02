//! Saves the builder's character in the background.
//!
//! The steps, the reload of the character list and of the sheet all run in one
//! tokio task. The app asks [`Core::poll_saving`] from time to time, the same
//! way it polls the refreshes, so the screen stays responsive meanwhile.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use serde_json::Value;
use uuid::Uuid;

use crate::Core;
use crate::builder::state::{BuilderMode, CharacterCreationStep};
use crate::builder::submission::{
    PlanError, PlanRun, RunOutcome, SubmissionPlan, plan_for_builder,
};
use crate::builder::submit::{
    Submission, SubmissionFailure, is_shrink_step, resolve_inputs, send_step, shrink_summary,
};
use crate::client::{ApiClient, ApiError};
use crate::refresh::{
    Job, REFRESH_TIMEOUT, SLOW_SERVER, fetch_character_list, fetch_sheet, sheet_file,
};
use crate::utils::storage::{CharacterListCache, FullCharacterCache};

/// Progress of a save, for the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavingProgress<'a> {
    pub done: usize,
    pub total: usize,
    /// The step now running. `None` once every step is done and the character
    /// is being opened.
    pub step: Option<&'a str>,
    /// The last step took longer than the server usually needs.
    pub server_slow: bool,
}

/// Shared between the task and the app. Only the task writes to it.
struct Progress {
    done: usize,
    /// When `done` last changed.
    changed: Instant,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A save that is still running.
pub(crate) struct Saving {
    job: Job<Saved>,
    steps: Vec<String>,
    progress: Arc<Mutex<Progress>>,
    /// The character being edited; `None` when creating.
    edit: Option<Uuid>,
}

impl Saving {
    fn progress(&self) -> SavingProgress<'_> {
        let p = lock(&self.progress);
        SavingProgress {
            done: p.done,
            total: self.steps.len(),
            step: self.steps.get(p.done).map(String::as_str),
            server_slow: p.changed.elapsed() > SLOW_SERVER,
        }
    }
}

/// What the task found, for the app to take over.
struct Saved {
    outcome: RunOutcome,
    /// Answers of the shrink steps, in order.
    answers: Vec<Value>,
    list: Option<Result<CharacterListCache, ApiError>>,
    /// The character id, the fetched sheet, and the saved copy it falls back to.
    sheet: Option<(
        Uuid,
        Result<FullCharacterCache, ApiError>,
        Option<FullCharacterCache>,
    )>,
}

/// Wait at most [`REFRESH_TIMEOUT`] for one request.
async fn bounded<T>(work: impl Future<Output = Result<T, ApiError>>) -> Result<T, ApiError> {
    match tokio::time::timeout(REFRESH_TIMEOUT, work).await {
        Ok(done) => done,
        Err(_) => Err(ApiError::Api {
            status: 0,
            message: "the server did not answer".into(),
        }),
    }
}

fn advance(progress: &Mutex<Progress>, done: usize) {
    let mut p = lock(progress);
    if p.done != done {
        p.done = done;
        p.changed = Instant::now();
    }
}

/// The whole save, run in the background task.
async fn run(
    client: ApiClient,
    classes: Vec<(i32, String, String)>,
    plan: SubmissionPlan,
    edit: Option<Uuid>,
    saved: Option<FullCharacterCache>,
    progress: Arc<Mutex<Progress>>,
) -> Saved {
    let mut answers = Vec::new();
    let mut done = 0usize;
    let mut steps = PlanRun::new(&plan, edit.map(|id| id.to_string()));
    let outcome = loop {
        let Some(step) = steps.next_step() else {
            break steps.finish();
        };
        let sent = send_step(&client, step, steps.character_id());
        let answer = match tokio::time::timeout(REFRESH_TIMEOUT, sent).await {
            Ok(answer) => answer,
            Err(_) => Err(PlanError {
                status: 0,
                message: if step.creates_character {
                    "the server did not answer. Look for the character in the list before trying again".into()
                } else {
                    "the server did not answer".into()
                },
            }),
        };
        if let Ok(body) = &answer
            && is_shrink_step(step)
        {
            answers.push(body.clone());
        }
        if answer.is_ok() {
            done += 1;
        }
        if let Some(failed) = steps.answered(answer) {
            break failed;
        }
        advance(&progress, done);
    };

    let RunOutcome::Success { character_id } = &outcome else {
        return Saved {
            outcome,
            answers,
            list: None,
            sheet: None,
        };
    };
    let id = character_id.parse::<Uuid>().ok();

    let sheet_future = async {
        match id {
            Some(id) => {
                let fetched = bounded(fetch_sheet(&client, id, &classes, saved.clone())).await;
                Some((id, fetched, saved.clone()))
            }
            None => None,
        }
    };
    let (list, sheet) = tokio::join!(bounded(fetch_character_list(&client)), sheet_future);

    Saved {
        outcome,
        answers,
        list: Some(list),
        sheet,
    }
}

impl Core {
    /// Progress of the save that is running, if any.
    pub fn saving(&self) -> Option<SavingProgress<'_>> {
        self.saving.as_ref().map(Saving::progress)
    }

    /// Save the builder's character in the background: create it, or change it
    /// in Edit mode. Returns `Some` when nothing was started (the checks failed,
    /// or there are no changes), and `None` when the save is now running, or
    /// when one was already running. Then [`Core::poll_saving`] gives the result.
    pub fn start_saving(&mut self) -> Option<Submission> {
        if self.saving.is_some() {
            return None;
        }
        if self.builder.class_id.is_none() {
            self.status_msg = "No class selected!".to_string();
            return Some(Submission::Refused);
        }
        if self.builder.name.value().trim().is_empty() {
            self.status_msg = "Character name is required!".to_string();
            self.builder.step = CharacterCreationStep::Summary;
            return Some(Submission::Refused);
        }

        if let Some(skill) = super::class::expertise_proficiency_gap(self) {
            self.status_msg = format!(
                "Expertise in {skill} requires proficiency — pick it as a skill or change the expertise."
            );
            return Some(Submission::Refused);
        }

        let mut plan = {
            let inputs = resolve_inputs(self);
            if !self.builder.is_edit_mode() {
                self.builder.equipment_notes = self.resolve_equipment().notes;
                self.set_magic_initiate_abilities();
            }
            plan_for_builder(&self.builder, &inputs)
        };
        self.add_class_option_steps(&mut plan);

        // Report anything the backend cannot persist (never invented as a step).
        if !plan.skipped.is_empty() {
            tracing::warn!("submission skipped: {:?}", plan.skipped);
        }

        let edit = match self.builder.mode {
            BuilderMode::Edit { character_id, .. } => Some(character_id),
            BuilderMode::Create => None,
        };
        if edit.is_some() && plan.steps.is_empty() {
            return Some(Submission::NoChanges);
        }

        // The reloads below must not be answered by a request from before the save.
        self.cancel_list_refresh();
        self.cancel_sheet_refresh();

        let saved = edit.and_then(|id| {
            self.storage
                .load_cache::<FullCharacterCache>(&sheet_file(id))
        });
        let classes = self.class_refs();
        let steps = plan.steps.iter().map(|s| s.name.clone()).collect();
        let progress = Arc::new(Mutex::new(Progress {
            done: 0,
            changed: Instant::now(),
        }));
        let job = Job::start_unlimited(&self.rt, {
            let client = self.client.clone();
            let progress = progress.clone();
            async move { Ok(run(client, classes, plan, edit, saved, progress).await) }
        });
        self.saving = Some(Saving {
            job,
            steps,
            progress,
            edit,
        });
        None
    }

    /// Take the result of the running save, once it is done. `None` while it
    /// still runs, or when nothing runs.
    pub fn poll_saving(&mut self) -> Option<Submission> {
        let saving = self.saving.as_ref()?;
        let done = saving.job.poll()?;
        let edit = saving.edit;
        self.saving = None;
        Some(match done {
            Ok(saved) => self.finish_saving(saved, edit),
            Err(e) => {
                let message = format!("Saving stopped: {e}");
                tracing::error!("{message}");
                self.status_msg = message.clone();
                match edit {
                    Some(_) => Submission::EditFailed,
                    None => Submission::Failed(SubmissionFailure {
                        character_id: None,
                        step_name: "save character".to_string(),
                        message,
                    }),
                }
            }
        })
    }

    fn finish_saving(&mut self, saved: Saved, edit: Option<Uuid>) -> Submission {
        let Saved {
            outcome,
            answers,
            list,
            sheet,
        } = saved;
        if let Some(list) = list {
            self.take_character_list(list);
        }
        let opened = match sheet {
            Some((id, fetched, saved)) => self.take_sheet(id, fetched, saved),
            None => false,
        };

        match outcome {
            RunOutcome::Success { character_id } => match edit {
                None => {
                    tracing::info!("character created: {character_id}");
                    // Every step succeeded → the local draft is no longer needed.
                    self.discard_draft();
                    Submission::Created { opened }
                }
                Some(id) => {
                    tracing::info!("character edited: {id}");
                    for r in &answers {
                        tracing::info!("shrink step response: {r}");
                    }
                    Submission::Edited {
                        opened,
                        summary: shrink_summary(&answers),
                    }
                }
            },
            RunOutcome::Failed {
                character_id,
                step_name,
                error,
                completed,
            } => {
                let message = error.display(&step_name);
                self.status_msg = message.clone();
                match edit {
                    None => {
                        tracing::error!(
                            "submission failed at step '{step_name}' (completed {completed}): {message}"
                        );
                        Submission::Failed(SubmissionFailure {
                            character_id,
                            step_name,
                            message,
                        })
                    }
                    // Not a `SubmissionFailure`: its delete action would remove the
                    // existing character, which an edit must never do.
                    Some(_) => {
                        tracing::error!("edit failed at step '{step_name}': {message}");
                        Submission::EditFailed
                    }
                }
            }
        }
    }
}
