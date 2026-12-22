//! Builder submission: plan → execute against the real backend.
//!
//! The planning logic is pure and lives in [`crate::app::submission`]. This
//! module resolves the app data the planner needs (item ids, subclass unlock
//! level, lineage), runs the plan through an `ApiClient`-backed executor, and
//! drives the UI states (in-progress, failure with delete/retry).

use crate::app::App;
use crate::app::submission::{
    LineageSelection, Method, PlanError, PlanExecutor, PlanInputs, PlanStep, RunOutcome,
    StepResult, SubmissionPlan, execute_plan, execute_plan_for_character, map_error,
    plan_for_builder,
};
use crate::models::app_state::{BuilderMode, CharacterCreationStep};
use serde_json::json;

// ── Real executor (one HTTP call per step) ────────────────────────────────────

/// Executes planned steps through `ApiClient`'s authenticated helpers.
pub struct ApiPlanExecutor<'a> {
    pub rt: &'a tokio::runtime::Handle,
    pub client: &'a crate::client::ApiClient,
}

impl PlanExecutor for ApiPlanExecutor<'_> {
    fn execute(&mut self, step: &PlanStep, character_id: Option<&str>) -> StepResult {
        let path = step.resolved_path(character_id);
        let req = match step.method {
            Method::Post => self.client.raw_post(&path).json(&step.body),
            Method::Patch => self.client.raw_patch(&path).json(&step.body),
            Method::Put => self.client.raw_put(&path).json(&step.body),
            Method::Delete => self.client.raw_delete(&path),
        };
        let resp = match self.rt.block_on(req.send()) {
            Ok(r) => r,
            Err(e) => {
                return Err(PlanError {
                    status: 0,
                    message: format!("network error: {e}"),
                });
            }
        };
        let status = resp.status();
        let body = self.rt.block_on(resp.text()).unwrap_or_default();
        if status.is_success() {
            Ok(serde_json::from_str(&body).unwrap_or_else(|_| json!({})))
        } else {
            Err(map_error(status.as_u16(), &body))
        }
    }
}

// ── Plan resolution from app data ─────────────────────────────────────────────

/// Resolve everything the pure planner needs from the loaded app state.
fn resolve_inputs(app: &App) -> PlanInputs {
    let b = &app.builder;

    // Subclass unlock level + id from the loaded class detail.
    let (unlock_level, subclass_id) = match (&app.class_detail, b.subclass_id) {
        (Some(detail), Some(sc_id)) => {
            let unlock = detail
                .subclasses
                .iter()
                .find(|s| s.subclass.id == sc_id)
                .map(|s| s.subclass.unlock_level)
                .unwrap_or(3);
            (unlock, Some(sc_id))
        }
        _ => (3, b.subclass_id),
    };

    let equipment = app.resolve_equipment();

    // Race lineage selection.
    let race_lineage = b.race_lineage_id.map(|id| LineageSelection {
        race_lineage_id: id,
        spellcasting_ability: b.lineage_spellcasting_ability.clone(),
        chosen_cantrip_name: b.lineage_chosen_cantrip.clone(),
    });

    // Fixed background skill proficiencies (e.g. Sage: arcana, history).
    let background_fixed_skills = b
        .bg_id
        .and_then(|id| app.backgrounds.iter().find(|x| x.id == id))
        .map(|bg| {
            crate::ui::builder::step_background::format_mechanic_list(&bg.skill_proficiencies)
        })
        .unwrap_or_default();

    // Additional multiclass classes (entry 0 is the primary class above).
    let additional_classes = b
        .multiclass_entries
        .iter()
        .skip(1)
        .map(|e| crate::app::submission::MulticlassPlanInput {
            class_id: e.class_id,
            level: e.level,
            subclass_unlock_level: e.subclass_unlock_level,
            subclass_id: e.subclass_id,
        })
        .collect();

    PlanInputs {
        subclass_unlock_level: unlock_level,
        subclass_id,
        equipment_items: equipment.items,
        // The create call only takes whole gold pieces.
        gold_gp: equipment.copper / 100,
        race_lineage,
        background_fixed_skills,
        additional_classes,
    }
}

// ── Entry point ───────────────────────────────────────────────────────────────

/// Build the plan from the current builder, execute it, and drive the UI.
pub fn submit_character_from_builder(app: &mut App) {
    if app.builder.class_id.is_none() {
        app.status_msg = "No class selected!".to_string();
        return;
    }
    if app.builder.name.value().trim().is_empty() {
        app.status_msg = "Character name is required!".to_string();
        app.builder.step = CharacterCreationStep::Summary;
        return;
    }

    if let Some(skill) = crate::ui::builder::step_class::expertise_proficiency_gap(app) {
        app.status_msg = format!(
            "Expertise in {skill} requires proficiency — pick it as a skill or change the expertise."
        );
        return;
    }

    let mut plan = {
        let inputs = resolve_inputs(app);
        if !app.builder.is_edit_mode() {
            app.builder.equipment_notes = app.resolve_equipment().notes;
            app.set_magic_initiate_abilities();
        }
        plan_for_builder(&app.builder, &inputs)
    };
    app.add_class_option_steps(&mut plan);

    // Report anything the backend cannot persist (never invented as a step).
    if !plan.skipped.is_empty() {
        tracing::warn!("submission skipped: {:?}", plan.skipped);
    }

    if let BuilderMode::Edit { character_id, .. } = app.builder.mode {
        submit_edit(app, character_id, &plan);
        return;
    }

    let rt = app.rt.clone();
    let client = app.client.clone();
    let outcome = {
        let mut exec = ApiPlanExecutor {
            rt: &rt,
            client: &client,
        };
        execute_plan(&plan, &mut exec)
    };

    match outcome {
        RunOutcome::Success { character_id } => finalize_success(app, character_id, &plan),
        RunOutcome::Failed {
            character_id,
            step_name,
            error,
            completed,
        } => {
            tracing::error!(
                "submission failed at step '{step_name}' (completed {completed}): {}",
                error.display(&step_name)
            );
            // Keep the draft file so the user can retry.
            app.submission_failure = Some(crate::app::ui_state::SubmissionFailure {
                character_id: character_id.clone(),
                step_name: step_name.clone(),
                message: error.display(&step_name),
            });
            app.status_msg = error.display(&step_name);
        }
    }
}

/// Save an edit to an existing character. Never creates a character and never
/// touches the local create draft: the draft belongs to Create mode only.
fn submit_edit(app: &mut App, character_id: uuid::Uuid, plan: &SubmissionPlan) {
    if plan.steps.is_empty() {
        leave_edit_builder(app);
        app.status_msg = "No changes to save.".to_string();
        return;
    }

    let rt = app.rt.clone();
    let client = app.client.clone();
    let mut recorder = ShrinkRecorder {
        inner: ApiPlanExecutor {
            rt: &rt,
            client: &client,
        },
        responses: Vec::new(),
    };
    let outcome = execute_plan_for_character(plan, Some(character_id.to_string()), &mut recorder);

    match outcome {
        RunOutcome::Success { .. } => {
            tracing::info!("character edited: {character_id}");
            for r in &recorder.responses {
                tracing::info!("shrink step response: {r}");
            }
            let summary = shrink_summary(&recorder.responses);
            app.submission_failure = None;
            app.fetch_characters();
            app.load_character_sheet(character_id);
            leave_edit_builder(app);
            app.status_msg = summary;
        }
        RunOutcome::Failed {
            step_name, error, ..
        } => {
            // No `submission_failure` here: its delete action would remove the
            // existing character, which an edit must never do.
            tracing::error!(
                "edit failed at step '{step_name}': {}",
                error.display(&step_name)
            );
            app.status_msg = error.display(&step_name);
        }
    }
}

/// Keeps the JSON answers of the shrink steps (`level-down` and class DELETE)
/// so a successful save can report what the server removed.
struct ShrinkRecorder<E> {
    inner: E,
    responses: Vec<serde_json::Value>,
}

impl<E: PlanExecutor> PlanExecutor for ShrinkRecorder<E> {
    fn execute(&mut self, step: &PlanStep, character_id: Option<&str>) -> StepResult {
        let result = self.inner.execute(step, character_id);
        if let Ok(body) = &result
            && (step.method == Method::Delete || step.path.ends_with("/level-down"))
        {
            self.responses.push(body.clone());
        }
        result
    }
}

const SUMMARY_MAX_CHARS: usize = 200;

/// Status line after an edit save, built from the shrink responses:
/// `Saved. Removed: a, b. Warnings: x`, cut to 200 characters.
pub(crate) fn shrink_summary(responses: &[serde_json::Value]) -> String {
    let strings = |v: &serde_json::Value| -> Vec<String> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut removed: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    for r in responses {
        removed.extend(strings(&r["removed"]));
        warnings.extend(strings(&r["warnings"]));
    }
    let mut msg = String::from("Saved.");
    if !removed.is_empty() {
        msg.push_str(&format!(" Removed: {}.", removed.join(", ")));
    }
    if !warnings.is_empty() {
        msg.push_str(&format!(" Warnings: {}", warnings.join("; ")));
    }
    if msg.chars().count() > SUMMARY_MAX_CHARS {
        let cut: String = msg.chars().take(SUMMARY_MAX_CHARS - 1).collect();
        msg = format!("{cut}…");
    }
    msg
}

fn finalize_success(
    app: &mut App,
    character_id: String,
    plan: &crate::app::submission::SubmissionPlan,
) {
    tracing::info!("character created: {character_id}");

    // Every step succeeded → the local draft is no longer needed.
    app.discard_draft();
    app.submission_failure = None;
    app.builder = crate::models::app_state::BuilderState::default();
    app.screen = crate::models::app_state::Screen::CharacterList;
    match character_id.parse::<uuid::Uuid>() {
        Ok(id) => {
            app.fetch_characters();
            app.load_character_sheet(id);
        }
        Err(_) => {
            app.fetch_characters();
        }
    }
    let _ = plan; // plan retained for future telemetry; no per-step data needed here
}

pub(crate) fn build_notes(b: &crate::models::app_state::BuilderState) -> Option<String> {
    let mut parts = Vec::new();
    for (label, v) in [
        ("Age", &b.age),
        ("Height", &b.height),
        ("Weight", &b.weight),
        ("Appearance", &b.appearance),
        ("Ideal", &b.ideal),
        ("Bond", &b.bond),
        ("Flaw", &b.flaw),
    ] {
        if !v.is_empty() {
            parts.push(format!("{label}: {}", v.value()));
        }
    }
    if !b.alignment.is_empty() {
        parts.push(format!("Alignment: {}", b.alignment));
    }
    if !b.trait_text.is_empty() {
        parts.push(format!("Personality: {}", b.trait_text.value()));
    }
    if !b.equipment_notes.is_empty() {
        parts.push(format!("Equipment: {}", b.equipment_notes.join(", ")));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

// ── Failure recovery actions ──────────────────────────────────────────────────

/// Delete the partially-created character after a failed submission.
/// Leave the builder from Edit mode: back to the character sheet when the edit
/// was opened from it, else to the character list. Never touches local drafts.
pub fn leave_edit_builder(app: &mut App) {
    app.screen = if app.edit_return_to_sheet {
        crate::models::app_state::Screen::CharacterSheet
    } else {
        crate::models::app_state::Screen::CharacterList
    };
    app.builder = crate::models::app_state::BuilderState::default();
    app.status_msg.clear();
}

pub fn delete_partial_character(app: &mut App) {
    let Some(failure) = app.submission_failure.clone() else {
        return;
    };
    let Some(id) = failure.character_id.clone() else {
        // Nothing was created; just clear the failure and keep the draft.
        app.submission_failure = None;
        app.status_msg = "Nothing was created. You can fix and retry.".to_string();
        return;
    };
    let rt = app.rt.clone();
    let client = app.client.clone();
    let req = client.raw_delete(&format!("/characters/{id}"));
    match rt.block_on(req.send()) {
        Ok(resp) if resp.status().is_success() => {
            app.submission_failure = None;
            app.status_msg = "Partial character deleted. Draft kept for retry.".to_string();
        }
        Ok(resp) => {
            let status = resp.status().as_u16();
            let text = rt.block_on(resp.text()).unwrap_or_default();
            app.status_msg = map_error(status, &text).display("delete partial character");
        }
        Err(e) => {
            app.status_msg = format!("Delete failed: {e}");
        }
    }
}

/// Go back to the Summary step to fix something and try again.
pub fn retry_from_summary(app: &mut App) {
    app.submission_failure = None;
    app.builder.step = CharacterCreationStep::Summary;
    app.builder.focus_index = 0;
    app.status_msg.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::submission::EditBaseline;
    use crate::models::app_state::BuilderClassEntry;
    use crate::models::character::Character;

    fn wizard(level: i32) -> BuilderClassEntry {
        BuilderClassEntry {
            class_id: 28,
            class_name: "Wizard".into(),
            source_slug: "XPHB".into(),
            level,
            subclass_id: Some(133),
            subclass_short_name: None,
            subclass_unlock_level: 3,
        }
    }

    /// An Edit-mode builder whose baseline equals its live state (no changes).
    fn unchanged_edit_builder() -> crate::models::app_state::BuilderState {
        let mut b = crate::models::app_state::BuilderState {
            multiclass_entries: vec![wizard(3)],
            ..Default::default()
        };
        b.name.set_value("Biru E2E");
        b.sync_primary_fields_from_entries();
        let character = Character {
            name: "Biru E2E".into(),
            ..Character::default()
        };
        b.mode = BuilderMode::Edit {
            character_id: uuid::Uuid::nil(),
            baseline: Box::new(EditBaseline {
                character_id: uuid::Uuid::nil(),
                character,
                name: "Biru E2E".into(),
                class_id: b.class_id,
                level: b.level,
                subclass_id: b.subclass_id,
                classes: b.multiclass_entries.clone(),
                proficiencies: Vec::new(),
                completed_points: Vec::new(),
                weapon_mastery_choices: Vec::new(),
                known_spells: Vec::new(),
            }),
        };
        b
    }

    #[test]
    fn edit_submit_without_changes_keeps_create_draft_and_sends_nothing() {
        crate::test_env::ensure();
        let _lock = crate::test_env::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // Storage is already redirected to a temp root by `test_env::ensure()`.
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        let mut app = App::new(crate::client::ApiClient::new(), rt.handle().clone());

        // A pending create draft that must survive an Edit save.
        app.builder = crate::models::app_state::BuilderState::default();
        app.builder.class_id = Some(28);
        app.builder.name.set_value("Create Draft");
        assert!(app.save_draft());
        let path = crate::app::draft::draft_path();
        let before = std::fs::read_to_string(&path).expect("draft written");

        app.builder = unchanged_edit_builder();
        submit_character_from_builder(&mut app);

        assert_eq!(
            std::fs::read_to_string(&path).ok().as_deref(),
            Some(before.as_str()),
            "edit save must not touch the create draft"
        );
        assert!(
            !app.builder.is_edit_mode(),
            "builder left after a no-op save"
        );
        assert_eq!(app.status_msg, "No changes to save.");
    }
}

#[cfg(test)]
mod shrink_summary_tests {
    use super::shrink_summary;
    use serde_json::json;

    #[test]
    fn summary_without_shrinks_is_plain_saved() {
        assert_eq!(shrink_summary(&[]), "Saved.");
    }

    #[test]
    fn summary_lists_removed_and_warnings() {
        let responses = vec![
            json!({"removed": ["Tactician 2"], "warnings": []}),
            json!({"removed": ["ASI L4", "Feat L5"], "warnings": ["HP lowered by 7"]}),
        ];
        assert_eq!(
            shrink_summary(&responses),
            "Saved. Removed: Tactician 2, ASI L4, Feat L5. Warnings: HP lowered by 7"
        );
    }

    #[test]
    fn summary_is_truncated_to_200_chars() {
        let long: Vec<String> = (0..60).map(|i| format!("item{i:02}")).collect();
        let responses = vec![json!({ "removed": long, "warnings": [] })];
        let msg = shrink_summary(&responses);
        assert_eq!(msg.chars().count(), 200);
        assert!(msg.ends_with('…'));
        assert!(msg.starts_with("Saved. Removed: item00, item01"));
    }
}
