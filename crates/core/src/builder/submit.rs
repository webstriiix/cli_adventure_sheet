//! Builder submission: plan → execute against the real backend.
//!
//! The planning logic is pure and lives in [`crate::builder::submission`]. This
//! module resolves the app data the planner needs (item ids, subclass unlock
//! level, lineage) and runs the plan through an `ApiClient`-backed executor.

use serde_json::json;

use crate::Core;
use crate::builder::submission::{
    LineageSelection, Method, PlanError, PlanExecutor, PlanInputs, PlanStep, StepResult, map_error,
};

// ── Real executor (one HTTP call per step) ────────────────────────────────────

/// Executes planned steps through `ApiClient`'s authenticated helpers.
pub struct ApiPlanExecutor<'a> {
    pub rt: &'a tokio::runtime::Handle,
    pub client: &'a crate::client::ApiClient,
}

impl PlanExecutor for ApiPlanExecutor<'_> {
    fn execute(&mut self, step: &PlanStep, character_id: Option<&str>) -> StepResult {
        self.rt.block_on(send_step(self.client, step, character_id))
    }
}

/// Send one planned step and read its answer.
pub(crate) async fn send_step(
    client: &crate::client::ApiClient,
    step: &PlanStep,
    character_id: Option<&str>,
) -> StepResult {
    let path = step.resolved_path(character_id);
    let req = match step.method {
        Method::Post => client.raw_post(&path).json(&step.body),
        Method::Patch => client.raw_patch(&path).json(&step.body),
        Method::Put => client.raw_put(&path).json(&step.body),
        Method::Delete => client.raw_delete(&path),
    };
    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            return Err(PlanError {
                status: 0,
                message: format!("network error: {e}"),
            });
        }
    };
    let status = resp.status();
    let headers = resp.headers().clone();
    let body = resp.text().await.unwrap_or_default();
    if status.is_success() {
        Ok(serde_json::from_str(&body).unwrap_or_else(|_| json!({})))
    } else {
        Err(plan_error(client, status.as_u16(), &headers, &body))
    }
}

fn plan_error(
    client: &crate::client::ApiClient,
    status: u16,
    headers: &reqwest::header::HeaderMap,
    body: &str,
) -> PlanError {
    match client.note_failure(status, headers, body) {
        Some(trouble) => PlanError {
            status,
            message: trouble.to_string(),
        },
        None => map_error(status, body),
    }
}

// ── Plan resolution from app data ─────────────────────────────────────────────

/// Resolve everything the pure planner needs from the loaded app state.
pub(crate) fn resolve_inputs(core: &Core) -> PlanInputs {
    let b = &core.builder;

    // Subclass unlock level + id from the loaded class detail.
    let (unlock_level, subclass_id) = match (&core.class_detail, b.subclass_id) {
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

    let equipment = core.resolve_equipment();

    // Race lineage selection.
    let race_lineage = b.race_lineage_id.map(|id| LineageSelection {
        race_lineage_id: id,
        spellcasting_ability: b.lineage_spellcasting_ability.clone(),
        chosen_cantrip_name: b.lineage_chosen_cantrip.clone(),
    });

    // Fixed background skill proficiencies (e.g. Sage: arcana, history).
    let background_fixed_skills = b
        .bg_id
        .and_then(|id| core.backgrounds.iter().find(|x| x.id == id))
        .map(|bg| crate::builder::background::format_mechanic_list(&bg.skill_proficiencies))
        .unwrap_or_default();

    // Additional multiclass classes (entry 0 is the primary class above).
    let additional_classes = b
        .multiclass_entries
        .iter()
        .skip(1)
        .map(|e| crate::builder::submission::MulticlassPlanInput {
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
        origin_feat_bumps: core.origin_feat_bumps(),
        feat_proficiencies: core.feat_proficiencies(),
    }
}

// ── Entry point ───────────────────────────────────────────────────────────────

/// Details of a failed character submission, shown on the failure screen.
#[derive(Debug, Clone, PartialEq)]
pub struct SubmissionFailure {
    /// The partially-created character id (None if create never succeeded).
    pub character_id: Option<String>,
    /// Name of the step that failed.
    pub step_name: String,
    /// Rendered, human-readable error message.
    pub message: String,
}

/// What came of saving the builder's character. `Core::status_msg` has the
/// message for the player, except where the outcome carries it.
#[derive(Debug, Clone)]
pub enum Submission {
    /// Something is missing; nothing was sent.
    Refused,
    /// An edit without changes; nothing was sent.
    NoChanges,
    /// A character was created. `opened` is whether its sheet is now shown.
    Created {
        opened: bool,
    },
    /// An edit was saved. `opened` is whether its sheet is now shown.
    Edited {
        opened: bool,
        summary: String,
    },
    /// Creating stopped halfway. The draft is kept for a retry.
    Failed(SubmissionFailure),
    EditFailed,
}

impl Core {
    /// Delete the partially-created character after a failed submission. Returns
    /// whether nothing of it is left on the server.
    pub fn delete_partial_character(&mut self, failure: &SubmissionFailure) -> bool {
        let Some(id) = &failure.character_id else {
            // Nothing was created; just clear the failure and keep the draft.
            self.status_msg = "Nothing was created. You can fix and retry.".to_string();
            return true;
        };
        let rt = self.rt.clone();
        let req = self.client.raw_delete(&format!("/characters/{id}"));
        match rt.block_on(req.send()) {
            Ok(resp) if resp.status().is_success() => {
                self.status_msg = "Partial character deleted. Draft kept for retry.".to_string();
                true
            }
            Ok(resp) => {
                let status = resp.status().as_u16();
                let headers = resp.headers().clone();
                let text = rt.block_on(resp.text()).unwrap_or_default();
                self.status_msg = plan_error(&self.client, status, &headers, &text)
                    .display("delete partial character");
                false
            }
            Err(e) => {
                self.status_msg = format!("Delete failed: {e}");
                false
            }
        }
    }
}

/// Whether a step shrinks the character (`level-down` or a class DELETE). Its
/// answer tells the player what the server removed.
pub(crate) fn is_shrink_step(step: &PlanStep) -> bool {
    step.method == Method::Delete || step.path.ends_with("/level-down")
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

pub(crate) fn build_notes(b: &crate::builder::state::BuilderState) -> Option<String> {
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
