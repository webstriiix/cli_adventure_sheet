//! Builder submission: plan → execute against the real backend.
//!
//! The planning logic is pure and lives in [`crate::app::submission`]. This
//! module resolves the app data the planner needs (item ids, subclass unlock
//! level, lineage), runs the plan through an `ApiClient`-backed executor, and
//! drives the UI states (in-progress, failure with delete/retry).

use crate::app::App;
use crate::app::submission::{
    LineageSelection, Method, PlanError, PlanExecutor, PlanInputs, PlanStep, RunOutcome,
    StepResult, build_submission_plan, execute_plan, map_error,
};
use crate::models::app_state::CharacterCreationStep;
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

    // Option A items → (item_id, qty). Unknown names are dropped (the item is
    // simply not in the compendium); they do not block submission.
    let mut equipment_items: Vec<(i32, i32)> = Vec::new();
    if b.equipment_option == Some(0)
        && let Some(class) = b
            .class_id
            .and_then(|id| app.classes.iter().find(|c| c.id == id))
    {
        let mut names = App::parse_starting_equipment_items(&class.starting_equipment);
        if let Some(bg) = b
            .bg_id
            .and_then(|id| app.backgrounds.iter().find(|x| x.id == id))
            && let Some(eq) = &bg.starting_equipment
        {
            let wrapped = json!({ "defaultData": eq });
            names.extend(App::parse_starting_equipment_items(&wrapped));
        }
        for (name, qty) in names {
            if let Some(item) = app
                .all_items
                .iter()
                .find(|i| i.name.eq_ignore_ascii_case(&name))
            {
                equipment_items.push((item.id, qty));
            }
        }
    }

    // Option B gold from the class + background equipment blobs.
    let gold_gp = if b.equipment_option == Some(1) {
        let class_gold = b
            .class_id
            .and_then(|id| app.classes.iter().find(|c| c.id == id))
            .map(|c| App::extract_option_b_gold_pub(&c.starting_equipment))
            .unwrap_or(0);
        class_gold.max(b.starting_gold.unwrap_or(0))
    } else {
        0
    };

    // Race lineage selection.
    let race_lineage = b.race_lineage_id.map(|id| LineageSelection {
        race_lineage_id: id,
        spellcasting_ability: b.lineage_spellcasting_ability.clone(),
        chosen_cantrip_name: b.lineage_chosen_cantrip.clone(),
    });

    PlanInputs {
        subclass_unlock_level: unlock_level,
        subclass_id,
        equipment_items,
        gold_gp,
        race_lineage,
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

    let plan = {
        let inputs = resolve_inputs(app);
        build_submission_plan(&app.builder, &inputs)
    };

    // Report anything the backend cannot persist (never invented as a step).
    if !plan.skipped.is_empty() {
        tracing::warn!("submission skipped: {:?}", plan.skipped);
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

fn finalize_success(
    app: &mut App,
    character_id: String,
    plan: &crate::app::submission::SubmissionPlan,
) {
    tracing::info!("character created: {character_id}");
    // Persist the free-text lore into `notes` via a single PUT (the create
    // body has no notes field); this is allowed to be best-effort EXCEPT we
    // check it too so nothing is silently lost.
    let notes = build_notes(&app.builder);
    if let Some(notes_text) = notes {
        let rt = app.rt.clone();
        let client = app.client.clone();
        let body = json!({ "notes": notes_text });
        let req = client
            .raw_put(&format!("/characters/{character_id}"))
            .json(&body);
        match rt.block_on(req.send()) {
            Ok(resp) if resp.status().is_success() => {}
            Ok(resp) => {
                let status = resp.status().as_u16();
                let text = rt.block_on(resp.text()).unwrap_or_default();
                let err = map_error(status, &text);
                app.submission_failure = Some(crate::app::ui_state::SubmissionFailure {
                    character_id: Some(character_id.clone()),
                    step_name: "save notes".to_string(),
                    message: err.display("save notes"),
                });
                app.status_msg = err.display("save notes");
                return;
            }
            Err(e) => {
                app.submission_failure = Some(crate::app::ui_state::SubmissionFailure {
                    character_id: Some(character_id.clone()),
                    step_name: "save notes".to_string(),
                    message: format!("network error: {e}"),
                });
                app.status_msg = format!("network error saving notes: {e}");
                return;
            }
        }
    }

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

fn build_notes(b: &crate::models::app_state::BuilderState) -> Option<String> {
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
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

// ── Failure recovery actions ──────────────────────────────────────────────────

/// Delete the partially-created character after a failed submission.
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
