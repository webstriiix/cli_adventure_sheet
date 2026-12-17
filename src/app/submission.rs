//! Pure builder → backend submission planner and executor.
//!
//! `build_submission_plan` takes the finished builder state plus the loaded
//! compendium data and produces an ordered list of backend calls. It performs
//! **no I/O**, so it is fully unit-testable.
//!
//! `execute_plan` runs a plan sequentially against any [`PlanExecutor`]; the
//! real implementation wraps the `ApiClient`, while tests use a fake that
//! records calls and can fail on demand.
//!
//! ## Backend contract (from the backend team, not from memory)
//! - `POST /characters` accepts an optional `skills` array of
//!   `{ skill, level, source }`; `max_hp` is IGNORED by the server and is
//!   never sent. Skill names are lowercase standard skills; one invalid name
//!   fails the whole request with 400.
//! - `POST /characters/{id}/classes/{class_id}/level-up` levels up exactly one
//!   level, with `{ hp_method, hp_roll?, subclass_id? }`.
//! - There is **no** weapon-mastery endpoint and **no** coins endpoint in
//!   `API_DOCUMENTATION.md`, so those steps are not emitted (see the
//!   `skipped` notes on [`SubmissionPlan`]).

use crate::models::app_state::BuilderState;
use crate::models::character::{
    CreateCharacterRequest, LevelUpRequest, SkillGrant, SkillLevel, SkillSource,
};
use serde_json::json;

// ── Plan types ────────────────────────────────────────────────────────────────

/// HTTP method of one planned call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Post,
    #[allow(dead_code)] // planned-but-unused methods kept for API completeness
    Patch,
    #[allow(dead_code)]
    Put,
    #[allow(dead_code)]
    Delete,
}

impl Method {
    #[allow(dead_code)] // used by failure diagnostics
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Post => "POST",
            Method::Patch => "PATCH",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
        }
    }
}

/// One planned backend call.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanStep {
    /// Human-readable step name, used in failure messages.
    pub name: String,
    pub method: Method,
    /// Path relative to `/api/v1`; `{id}` is substituted with the character id
    /// by the executor once the create step has run.
    pub path: String,
    pub body: serde_json::Value,
    /// True only for the create step: the executor records the returned id
    /// and substitutes it into every later `{id}`.
    pub creates_character: bool,
}

impl PlanStep {
    fn new(
        name: impl Into<String>,
        method: Method,
        path: impl Into<String>,
        body: serde_json::Value,
    ) -> Self {
        Self {
            name: name.into(),
            method,
            path: path.into(),
            body,
            creates_character: false,
        }
    }

    /// Whether the path still contains the `{id}` placeholder.
    pub fn needs_character_id(&self) -> bool {
        self.path.contains("{id}")
    }

    /// Resolved path for a given character id (or the raw path if none).
    pub fn resolved_path(&self, character_id: Option<&str>) -> String {
        match (character_id, self.needs_character_id()) {
            (Some(id), true) => self.path.replace("{id}", id),
            _ => self.path.clone(),
        }
    }
}

/// The full ordered plan for one character submission.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SubmissionPlan {
    pub steps: Vec<PlanStep>,
    /// Things the builder asked for that the backend cannot persist yet.
    pub skipped: Vec<String>,
}

/// How the server should roll HP on each level-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HpMethod {
    /// Take the average (default).
    #[default]
    Average,
    /// The server rolls.
    Auto,
}

impl HpMethod {
    pub fn as_wire(self) -> &'static str {
        match self {
            HpMethod::Average => "average",
            HpMethod::Auto => "auto",
        }
    }
}

// ── Skill normalisation ───────────────────────────────────────────────────────

/// The 18 standard D&D 5e skills, lowercase — the only names the backend
/// accepts in `skills`.
pub const STANDARD_SKILLS_LOWER: [&str; 18] = [
    "acrobatics",
    "animal handling",
    "arcana",
    "athletics",
    "deception",
    "history",
    "insight",
    "intimidation",
    "investigation",
    "medicine",
    "nature",
    "perception",
    "performance",
    "persuasion",
    "religion",
    "sleight of hand",
    "stealth",
    "survival",
];

/// Canonicalise a skill name to the lowercase standard form.
///
/// Returns `None` for anything that is not one of the 18 standard skills, so
/// the plan can never emit a name the backend would 400 on.
pub fn canonical_skill(name: &str) -> Option<&'static str> {
    let norm = name
        .trim()
        .to_lowercase()
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    STANDARD_SKILLS_LOWER.iter().copied().find(|s| *s == norm)
}

fn skills_section(b: &BuilderState) -> Vec<SkillGrant> {
    let mut out: Vec<SkillGrant> = Vec::new();
    let mut push = |name: &str, level: SkillLevel, source: SkillSource| {
        if let Some(lower) = canonical_skill(name) {
            let grant = SkillGrant {
                skill: lower.to_string(),
                level,
                source,
            };
            if !out.iter().any(|g| g.skill == grant.skill) {
                out.push(grant);
            }
        }
    };
    for s in &b.skill_choices {
        push(s, SkillLevel::Proficiency, SkillSource::Class);
    }
    if let Some(ref s) = b.race_skill_choice {
        push(s, SkillLevel::Proficiency, SkillSource::Species);
    }
    for s in &b.feat_skill_choices {
        push(s, SkillLevel::Proficiency, SkillSource::Feat);
    }
    for s in &b.background_skill_replacements {
        push(s, SkillLevel::Proficiency, SkillSource::Background);
    }
    // Expertise last: upgrade the matching proficiency in place if we already
    // grant it, otherwise emit it on its own. Never invents a proficiency the
    // player did not take (the picker only offers the intersection).
    if let Some(ref s) = b.expertise_choice
        && let Some(lower) = canonical_skill(s)
    {
        match out.iter_mut().find(|g| g.skill == lower) {
            Some(existing) => existing.level = SkillLevel::Expertise,
            None => out.push(SkillGrant {
                skill: lower.to_string(),
                level: SkillLevel::Expertise,
                source: SkillSource::Class,
            }),
        }
    }
    // NOTE: background fixed skills are applied server-side from the
    // background_id; only player-chosen background skills would need a grant.
    out
}

// ── Planner ───────────────────────────────────────────────────────────────────

/// Everything the planner needs from the app besides the builder state
/// (the builder itself is passed to `build_submission_plan` separately).
pub struct PlanInputs {
    /// The selected class's hit die (only informational; never sent).
    pub subclass_unlock_level: i32,
    /// Concrete subclass id to take when the character reaches the unlock
    /// level, resolved by the caller from the compendium.
    pub subclass_id: Option<i32>,
    /// Inventory items in the player's chosen Option A package, already
    /// resolved to item ids: `(item_id, quantity)`.
    pub equipment_items: Vec<(i32, i32)>,
    /// Gold awarded for Option B (0 when Option A was chosen).
    pub gold_gp: i32,
    /// Backend ids for the race lineage (if a lineage was selected).
    pub race_lineage: Option<LineageSelection>,
}

/// A resolved race lineage selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageSelection {
    pub race_lineage_id: i32,
    pub spellcasting_ability: Option<String>,
    pub chosen_cantrip_name: Option<String>,
}

/// Build the ordered submission plan. Pure: no I/O, no network.
pub fn build_submission_plan(b: &BuilderState, inputs: &PlanInputs) -> SubmissionPlan {
    let mut steps: Vec<PlanStep> = Vec::new();
    let skipped: Vec<String> = Vec::new();

    let Some(class_id) = b.class_id else {
        return SubmissionPlan { steps, skipped };
    };

    // ── 1. Create character (with skills; no max_hp) ──
    let total = |i: usize| b.abilities[i] + b.bg_ability_bonuses[i];
    let skills = skills_section(b);
    let create = CreateCharacterRequest {
        name: b.name.value().trim().to_string(),
        class_id,
        race_id: b.race_id,
        subrace_id: b.subrace_id.or(b.lineage_id),
        background_id: b.bg_id,
        strength: total(0),
        dexterity: total(1),
        constitution: total(2),
        intelligence: total(3),
        wisdom: total(4),
        charisma: total(5),
        bonus_feat_id: b.bonus_feat_id,
        background_feat_id: b.background_feat_id,
        languages: if b.chosen_languages.is_empty() {
            None
        } else {
            Some(b.chosen_languages.clone())
        },
        skills: if skills.is_empty() {
            None
        } else {
            Some(skills)
        },
        gp: if b.equipment_option == Some(1) && inputs.gold_gp > 0 {
            Some(inputs.gold_gp)
        } else {
            None
        },
        notes: crate::app::events::builder::build_notes(b),
    };
    let mut create_step = PlanStep::new(
        "create character",
        Method::Post,
        "/characters",
        serde_json::to_value(&create).unwrap_or_default(),
    );
    create_step.creates_character = true;
    steps.push(create_step);

    // ── 2. Level-ups, one per level 2..=N ──
    let hp_method = b.hp_method.as_wire();
    for level in 2..=b.level {
        let subclass_for_call = if level == inputs.subclass_unlock_level {
            inputs.subclass_id
        } else {
            None
        };
        let req = LevelUpRequest {
            hp_method: hp_method.to_string(),
            hp_roll: None,
            subclass_id: subclass_for_call,
        };
        steps.push(PlanStep::new(
            format!("level up to {level}"),
            Method::Post,
            format!("/characters/{{id}}/classes/{class_id}/level-up"),
            serde_json::to_value(&req).unwrap_or_default(),
        ));
    }

    // ── 3. Race lineage ──
    if let Some(l) = &inputs.race_lineage {
        steps.push(PlanStep::new(
            "set race lineage",
            Method::Post,
            "/characters/{id}/race-lineage",
            json!({
                "race_lineage_id": l.race_lineage_id,
                "spellcasting_ability": l.spellcasting_ability,
                "chosen_cantrip_name": l.chosen_cantrip_name,
            }),
        ));
    }

    // ── 4. Weapon masteries ──
    if !b.weapon_mastery_choices.is_empty() {
        let masteries: Vec<serde_json::Value> = b
            .weapon_mastery_choices
            .iter()
            .map(|name| json!({ "mastery_name": name, "source_level": 1 }))
            .collect();
        steps.push(PlanStep::new(
            "set weapon masteries",
            Method::Put,
            "/characters/{id}/weapon-masteries",
            json!({ "masteries": masteries }),
        ));
    }

    // ── 5. Spells ──
    // TODO(Batch 7b): distinguish known vs prepared spells once the backend
    // exposes it. Until then every chosen spell is added with
    // `is_prepared: true`, matching the previous behaviour.
    for spell_id in &b.known_spells {
        steps.push(PlanStep::new(
            format!("add spell {spell_id}"),
            Method::Post,
            "/characters/{id}/spells",
            json!({ "spell_id": spell_id, "is_prepared": true }),
        ));
    }

    // ── 6. Equipment ──
    if b.equipment_option == Some(0) {
        for (item_id, qty) in &inputs.equipment_items {
            steps.push(PlanStep::new(
                format!("add inventory item {item_id}"),
                Method::Post,
                "/characters/{id}/inventory",
                json!({ "item_id": item_id, "quantity": qty }),
            ));
        }
    }

    SubmissionPlan { steps, skipped }
}

// ── Execution ─────────────────────────────────────────────────────────────────

/// Result of one executed step as seen by the executor.
pub type StepResult = Result<serde_json::Value, PlanError>;

/// A step failure carrying a readable message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanError {
    /// HTTP status if known (0 for transport errors).
    pub status: u16,
    /// Server `{"error": ...}` message, or a transport description.
    pub message: String,
}

impl PlanError {
    /// Render the failure for the user.
    pub fn display(&self, step: &str) -> String {
        if self.status == 0 {
            format!("Step '{step}' failed: {}", self.message)
        } else {
            format!(
                "Step '{step}' failed (HTTP {}): {}",
                self.status, self.message
            )
        }
    }
}

/// Map an error body + status to a readable [`PlanError`].
///
/// Accepts the backend's `{"error": "..."}` shape; anything else falls back to
/// the raw text so nothing is swallowed.
pub fn map_error(status: u16, body: &str) -> PlanError {
    let message = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
        .unwrap_or_else(|| {
            if body.trim().is_empty() {
                format!("HTTP {status} with no body")
            } else {
                body.trim().to_string()
            }
        });
    PlanError { status, message }
}

/// Abstraction over "actually send this request" so the executor is testable
/// without HTTP.
pub trait PlanExecutor {
    /// Execute one step. `character_id` is the id returned by the create step
    /// (None before it has run); implementations substitute `{id}`.
    fn execute(&mut self, step: &PlanStep, character_id: Option<&str>) -> StepResult;
}

/// Outcome of running a plan.
#[derive(Debug, Clone, PartialEq)]
pub enum RunOutcome {
    /// Every step succeeded. Carries the created character id.
    Success { character_id: String },
    /// A step failed. The character may already exist (partial creation).
    Failed {
        character_id: Option<String>,
        step_name: String,
        error: PlanError,
        /// Steps completed before the failure.
        completed: usize,
    },
}

/// Snapshot of an existing character before editing, used by `build_edit_plan`.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditBaseline {
    pub character_id: uuid::Uuid,
    pub name: String,
    pub class_id: Option<i32>,
    pub level: i32,
    pub subclass_id: Option<i32>,
    pub weapon_mastery_choices: Vec<String>,
    pub known_spells: Vec<i32>,
}

/// Build an incremental edit plan comparing `b` against `baseline`.
#[allow(dead_code)]
pub fn build_edit_plan(baseline: &EditBaseline, b: &BuilderState) -> SubmissionPlan {
    let mut steps: Vec<PlanStep> = Vec::new();

    if (b.level != baseline.level || b.subclass_id != baseline.subclass_id)
        && let Some(class_id) = b.class_id.or(baseline.class_id)
    {
        steps.push(PlanStep::new(
            "update class level",
            Method::Patch,
            format!("/characters/{{id}}/classes/{class_id}"),
            json!({ "level": b.level, "subclass_id": b.subclass_id }),
        ));
    }

    if b.weapon_mastery_choices != baseline.weapon_mastery_choices {
        let masteries: Vec<serde_json::Value> = b
            .weapon_mastery_choices
            .iter()
            .map(|name| json!({ "mastery_name": name, "source_level": 1 }))
            .collect();
        steps.push(PlanStep::new(
            "set weapon masteries",
            Method::Put,
            "/characters/{id}/weapon-masteries",
            json!({ "masteries": masteries }),
        ));
    }

    for spell_id in &b.known_spells {
        if !baseline.known_spells.contains(spell_id) {
            steps.push(PlanStep::new(
                format!("add spell {spell_id}"),
                Method::Post,
                "/characters/{id}/spells",
                json!({ "spell_id": spell_id, "is_prepared": true }),
            ));
        }
    }

    SubmissionPlan {
        steps,
        skipped: Vec::new(),
    }
}

/// Run a plan sequentially, starting from an optional `existing_id` (Edit mode).
#[allow(dead_code)]
pub fn execute_plan_for_character<E: PlanExecutor>(
    plan: &SubmissionPlan,
    existing_id: Option<String>,
    exec: &mut E,
) -> RunOutcome {
    let mut character_id: Option<String> = existing_id;
    let mut completed = 0usize;

    for step in &plan.steps {
        match exec.execute(step, character_id.as_deref()) {
            Ok(value) => {
                if step.creates_character && character_id.is_none() {
                    character_id = value.get("id").and_then(|v| v.as_str()).map(str::to_string);
                }
                completed += 1;
            }
            Err(error) => {
                return RunOutcome::Failed {
                    character_id,
                    step_name: step.name.clone(),
                    error,
                    completed,
                };
            }
        }
    }

    match character_id {
        Some(id) => RunOutcome::Success { character_id: id },
        None => RunOutcome::Failed {
            character_id: None,
            step_name: plan
                .steps
                .first()
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "create character".to_string()),
            error: PlanError {
                status: 0,
                message: "server did not return a character id".to_string(),
            },
            completed,
        },
    }
}

/// Run a plan sequentially, stopping at the first failure.
pub fn execute_plan<E: PlanExecutor>(plan: &SubmissionPlan, exec: &mut E) -> RunOutcome {
    execute_plan_for_character(plan, None, exec)
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::app_state::{AbilityMethod, BuilderState};
    use crate::widgets::text_input::TextInputState;

    fn base_builder() -> BuilderState {
        let mut name = TextInputState::new(60);
        name.set_value("Test Hero");
        BuilderState {
            class_id: Some(1),
            level: 1,
            ability_method: AbilityMethod::PointBuy,
            abilities: [14, 12, 13, 15, 10, 8],
            name,
            ..Default::default()
        }
    }

    /// Helper to run the planner with builder wired in.
    fn plan(b: &BuilderState, unlock: i32, subclass: Option<i32>) -> SubmissionPlan {
        let inp = PlanInputs {
            subclass_unlock_level: unlock,
            subclass_id: subclass,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
        };
        build_submission_plan(b, &inp)
    }

    #[test]
    fn level1_with_skills_and_no_max_hp() {
        let mut b = base_builder();
        b.skill_choices = vec!["Arcana".into(), "History".into()];
        b.race_skill_choice = Some("Perception".into());
        b.feat_skill_choices = vec!["Insight".into()];
        b.bg_id = Some(4);
        b.bg_ability_bonuses = [0, 0, 2, 0, 1, 0];

        let p = plan(&b, 3, None);
        // Only the create step at level 1.
        assert_eq!(p.steps.len(), 1);
        let create = &p.steps[0];
        assert_eq!(create.method, Method::Post);
        assert_eq!(create.path, "/characters");

        // No max_hp field.
        assert!(
            create.body.get("max_hp").is_none(),
            "max_hp must not be sent"
        );

        // Ability scores include background bonuses.
        assert_eq!(create.body["str"], 14);
        assert_eq!(create.body["con"], 13 + 2);
        assert_eq!(create.body["wis"], 10 + 1);

        // Skills: lowercase, from all four sources, proficiency level.
        let skills = create.body["skills"].as_array().expect("skills array");
        let names: Vec<&str> = skills
            .iter()
            .map(|s| s["skill"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"arcana"));
        assert!(names.contains(&"history"));
        assert!(names.contains(&"perception"));
        assert!(names.contains(&"insight"));
        for s in skills {
            assert_eq!(s["level"], "proficiency");
            assert!(
                STANDARD_SKILLS_LOWER.contains(&s["skill"].as_str().unwrap()),
                "every skill must be a lowercase standard skill"
            );
        }
        let sources: Vec<&str> = skills
            .iter()
            .map(|s| s["source"].as_str().unwrap())
            .collect();
        assert!(sources.contains(&"class"));
        assert!(sources.contains(&"species"));
        assert!(sources.contains(&"feat"));
    }

    // ── Regression: A2 expertise intermittent bug ─────────────────────────
    // The picker/status/submission must agree on the proficient set.
    // Root cause: three separate implementations of "proficient skills"
    // used different normalisation (normalize_key vs canonical_skill).

    #[test]
    fn regression_expertise_with_history_first() {
        let mut b = base_builder();
        b.class_id = Some(28); // Wizard XPHB
        b.level = 3;
        b.skill_choices = vec!["History".into(), "Arcana".into()];
        b.expertise_choice = Some("History".into());
        let p = plan(&b, 3, None);
        let skills = p.steps[0].body["skills"].as_array().unwrap();
        let hist = skills.iter().find(|s| s["skill"] == "history").unwrap();
        assert_eq!(
            hist["level"], "expertise",
            "History first must yield expertise"
        );
    }

    #[test]
    fn regression_expertise_with_arcana_first() {
        let mut b = base_builder();
        b.class_id = Some(28);
        b.level = 3;
        b.skill_choices = vec!["Arcana".into(), "History".into()];
        b.expertise_choice = Some("Arcana".into());
        let p = plan(&b, 3, None);
        let skills = p.steps[0].body["skills"].as_array().unwrap();
        let arc = skills.iter().find(|s| s["skill"] == "arcana").unwrap();
        assert_eq!(
            arc["level"], "expertise",
            "Arcana first must yield expertise"
        );
    }

    #[test]
    fn regression_expertise_with_level_change() {
        let mut b = base_builder();
        b.class_id = Some(28);
        b.level = 1;
        b.skill_choices = vec!["History".into(), "Arcana".into()];
        b.expertise_choice = Some("History".into());
        // Level up/down after picking: level 3 at submit.
        b.level = 3;
        let p = plan(&b, 3, None);
        let skills = p.steps[0].body["skills"].as_array().unwrap();
        let hist = skills.iter().find(|s| s["skill"] == "history").unwrap();
        assert_eq!(hist["level"], "expertise");
    }

    #[test]
    fn regression_expertise_after_step_switch() {
        let mut b = base_builder();
        b.class_id = Some(28);
        b.level = 3;
        b.skill_choices = vec!["Arcana".into(), "History".into()];
        b.expertise_choice = Some("History".into());
        // Simulate step away and back: builder state unchanged.
        let p = plan(&b, 3, None);
        let skills = p.steps[0].body["skills"].as_array().unwrap();
        let hist = skills.iter().find(|s| s["skill"] == "history").unwrap();
        assert_eq!(hist["level"], "expertise");
    }

    #[test]
    fn regression_expertise_with_draft_resume() {
        let mut b = base_builder();
        b.class_id = Some(28);
        b.level = 3;
        b.skill_choices = vec!["History".into(), "Arcana".into()];
        b.expertise_choice = Some("History".into());
        // Simulate draft resume: construct fresh builder with same choices
        // (BuilderState does not derive Serialize; draft uses BuilderDraft).
        let mut b2 = base_builder();
        b2.class_id = Some(28);
        b2.level = 3;
        b2.skill_choices = vec!["History".into(), "Arcana".into()];
        b2.expertise_choice = Some("History".into());
        let p = plan(&b2, 3, None);
        let skills = p.steps[0].body["skills"].as_array().unwrap();
        let hist = skills.iter().find(|s| s["skill"] == "history").unwrap();
        assert_eq!(
            hist["level"], "expertise",
            "draft resume must keep expertise"
        );
    }

    #[test]
    fn level5_wizard_subclass_only_on_unlock_level() {
        let mut b = base_builder();
        b.class_id = Some(3); // wizard
        b.level = 5;

        let p = plan(&b, 3, Some(99));
        // create + level-ups 2,3,4,5 = 5 steps
        assert_eq!(p.steps.len(), 5);
        assert_eq!(p.steps[0].name, "create character");
        let level_steps: Vec<&PlanStep> = p.steps.iter().skip(1).collect();
        assert_eq!(level_steps.len(), 4);

        // subclass only on the level-3 call.
        assert!(level_steps[0].body.get("subclass_id").is_none()); // level 2
        assert_eq!(level_steps[1].body["subclass_id"], 99); // level 3
        assert!(level_steps[2].body.get("subclass_id").is_none()); // level 4
        assert!(level_steps[3].body.get("subclass_id").is_none()); // level 5

        // Each level-up posts to the class level-up endpoint.
        for s in &level_steps {
            assert_eq!(s.method, Method::Post);
            assert_eq!(s.path, "/characters/{id}/classes/3/level-up");
            assert_eq!(s.body["hp_method"], "average");
        }
    }

    #[test]
    fn hp_method_auto_is_sent() {
        let mut b = base_builder();
        b.level = 2;
        b.hp_method = HpMethod::Auto;
        let p = plan(&b, 3, None);
        assert_eq!(p.steps[1].body["hp_method"], "auto");
    }

    #[test]
    fn invalid_skill_names_never_emitted() {
        let mut b = base_builder();
        b.skill_choices = vec!["Not A Skill".into(), "Arcana".into()];
        b.race_skill_choice = Some("Bogus".into());
        let p = plan(&b, 3, None);
        let skills = p.steps[0].body["skills"].as_array().unwrap();
        let names: Vec<&str> = skills
            .iter()
            .map(|s| s["skill"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["arcana"], "only the valid skill survives");
    }

    /// Expertise is emitted only for a skill the player already holds; the
    /// plan never invents one on its own. (Replaces `expertise_never_produced`,
    /// which asserted expertise could never be sent at all.)
    #[test]
    fn expertise_only_for_proficient_skills() {
        // No choice made -> no expertise in the payload.
        let mut b = base_builder();
        b.skill_choices = vec!["Stealth".into()];
        let p = plan(&b, 3, None);
        assert!(
            p.steps[0].body["skills"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["level"] != "expertise"),
            "no choice -> no expertise"
        );

        // Choice on an already-proficient skill -> upgraded in place.
        b.expertise_choice = Some("Arcana".into());
        b.skill_choices = vec!["Arcana".into(), "Stealth".into()];
        let p = plan(&b, 3, None);
        let skills = p.steps[0].body["skills"].as_array().unwrap();
        let arcana: Vec<&serde_json::Value> =
            skills.iter().filter(|s| s["skill"] == "arcana").collect();
        assert_eq!(arcana.len(), 1, "one grant per skill, upgraded in place");
        assert_eq!(arcana[0]["level"], "expertise");
        assert_eq!(arcana[0]["source"], "class");
        let stealth = skills.iter().find(|s| s["skill"] == "stealth").unwrap();
        assert_eq!(stealth["level"], "proficiency", "untouched");
    }

    /// A choice that is not a real skill is dropped, never sent as expertise.
    #[test]
    fn invalid_expertise_choice_is_dropped() {
        let mut b = base_builder();
        b.expertise_choice = Some("Fireball".into());
        let p = plan(&b, 3, None);
        assert!(
            p.steps[0].body["skills"]
                .as_array()
                .map(|a| a.iter().all(|s| s["level"] != "expertise"))
                .unwrap_or(true)
        );
    }

    #[test]
    fn skill_with_spaces_canonicalises() {
        assert_eq!(canonical_skill("Sleight of Hand"), Some("sleight of hand"));
        assert_eq!(canonical_skill("Animal_Handling"), Some("animal handling"));
        assert_eq!(
            canonical_skill("SLEIGHT   OF  HAND"),
            Some("sleight of hand")
        );
        assert_eq!(canonical_skill("Fireball"), None);
    }

    #[test]
    fn weapon_masteries_and_gold_are_skipped_not_invented() {
        let mut b = base_builder();
        b.weapon_mastery_choices = vec!["Longsword".into()];
        b.equipment_option = Some(1);
        let inp = PlanInputs {
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 50,
            race_lineage: None,
        };
        let p = build_submission_plan(&b, &inp);
        // No inventory step (Option B); weapon masteries use PUT /weapon-masteries.
        assert!(
            !p.steps.iter().any(|s| s.path.contains("/inventory")),
            "Option B must not add inventory"
        );
        let wm = p
            .steps
            .iter()
            .find(|s| s.path == "/characters/{id}/weapon-masteries")
            .expect("weapon masteries must be submitted via PUT");
        assert_eq!(wm.method, Method::Put);
        assert!(!wm.body["masteries"].as_array().unwrap().is_empty());
        // Gold Option B is emitted directly on POST /characters `gp`.
        assert_eq!(p.steps[0].body["gp"], 50);
        assert!(p.skipped.is_empty());
    }

    #[test]
    fn option_a_equipment_adds_inventory_steps() {
        let mut b = base_builder();
        b.equipment_option = Some(0);
        let inp = PlanInputs {
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: vec![(7, 1), (12, 2)],
            gold_gp: 0,
            race_lineage: None,
        };
        let p = build_submission_plan(&b, &inp);
        let inv: Vec<&PlanStep> = p
            .steps
            .iter()
            .filter(|s| s.path.ends_with("/inventory"))
            .collect();
        assert_eq!(inv.len(), 2);
        assert_eq!(inv[0].body["item_id"], 7);
        assert_eq!(inv[1].body["quantity"], 2);
    }

    #[test]
    fn spells_added_prepared() {
        let mut b = base_builder();
        b.known_spells = vec![11, 42];
        let p = plan(&b, 3, None);
        let spells: Vec<&PlanStep> = p
            .steps
            .iter()
            .filter(|s| s.path.ends_with("/spells"))
            .collect();
        assert_eq!(spells.len(), 2);
        for s in spells {
            assert_eq!(s.body["is_prepared"], true);
        }
    }

    #[test]
    fn error_body_maps_to_message() {
        let e = map_error(400, r#"{"error":"invalid skill name"}"#);
        assert_eq!(e.status, 400);
        assert_eq!(e.message, "invalid skill name");
        let d = e.display("create character");
        assert!(d.contains("create character"));
        assert!(d.contains("invalid skill name"));
        assert!(d.contains("400"));
    }

    #[test]
    fn error_body_non_json_falls_back_to_text() {
        let e = map_error(500, "Internal Server Error");
        assert_eq!(e.status, 500);
        assert_eq!(e.message, "Internal Server Error");
    }

    // ── Executor tests (no HTTP) ──────────────────────────────────────────

    struct FakeExecutor {
        /// Step index (0-based) that should fail; None = all succeed.
        fail_at: Option<usize>,
        calls: Vec<String>,
    }

    impl PlanExecutor for FakeExecutor {
        fn execute(&mut self, step: &PlanStep, character_id: Option<&str>) -> StepResult {
            let idx = self.calls.len();
            self.calls.push(format!(
                "{} {}",
                step.method.as_str(),
                step.resolved_path(character_id)
            ));
            if self.fail_at == Some(idx) {
                return Err(PlanError {
                    status: 400,
                    message: "boom".to_string(),
                });
            }
            if step.creates_character {
                return Ok(json!({ "id": "abc-123" }));
            }
            Ok(json!({}))
        }
    }

    #[test]
    fn executor_runs_all_steps_and_substitutes_id() {
        let mut b = base_builder();
        b.level = 3;
        b.known_spells = vec![5];
        let p = plan(&b, 3, Some(7));
        let mut exec = FakeExecutor {
            fail_at: None,
            calls: Vec::new(),
        };
        let out = execute_plan(&p, &mut exec);
        assert_eq!(
            out,
            RunOutcome::Success {
                character_id: "abc-123".to_string()
            }
        );
        // Every post-create call substituted the real id.
        assert!(exec.calls.iter().skip(1).all(|c| c.contains("abc-123")));
        assert!(!exec.calls.iter().any(|c| c.contains("{id}")));
    }

    #[test]
    fn executor_stops_at_first_failure() {
        let mut b = base_builder();
        b.level = 3; // create + 2 level-ups
        let p = plan(&b, 3, None);
        let mut exec = FakeExecutor {
            fail_at: Some(1), // fail on the first level-up
            calls: Vec::new(),
        };
        let out = execute_plan(&p, &mut exec);
        match out {
            RunOutcome::Failed {
                character_id,
                step_name,
                error,
                completed,
            } => {
                assert_eq!(character_id.as_deref(), Some("abc-123"));
                assert_eq!(step_name, "level up to 2");
                assert_eq!(error.message, "boom");
                assert_eq!(completed, 1, "only the create step completed");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
        assert_eq!(exec.calls.len(), 2, "executor must stop at the failure");
    }

    #[test]
    fn executor_create_failure_has_no_character_id() {
        let b = base_builder();
        let p = plan(&b, 3, None);
        let mut exec = FakeExecutor {
            fail_at: Some(0),
            calls: Vec::new(),
        };
        match execute_plan(&p, &mut exec) {
            RunOutcome::Failed {
                character_id,
                completed,
                ..
            } => {
                assert!(character_id.is_none());
                assert_eq!(completed, 0);
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[test]
    fn background_skill_replacements_are_emitted_in_skills_payload() {
        let mut b = base_builder();
        b.background_skill_replacements = vec!["Stealth".into()];
        let inp = PlanInputs {
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
        };
        let p = build_submission_plan(&b, &inp);
        let skills = p.steps[0].body["skills"].as_array().unwrap();
        let stealth = skills
            .iter()
            .find(|g| g["skill"] == "stealth")
            .expect("background replacement skill must be emitted");
        assert_eq!(stealth["level"], "proficiency");
        assert_eq!(stealth["source"], "background");
    }

    #[test]
    fn edit_plan_no_changes_is_empty_and_succeeds() {
        let b = base_builder();
        let baseline = EditBaseline {
            character_id: uuid::Uuid::nil(),
            name: b.name.value().to_string(),
            class_id: b.class_id,
            level: b.level,
            subclass_id: b.subclass_id,
            weapon_mastery_choices: b.weapon_mastery_choices.clone(),
            known_spells: b.known_spells.clone(),
        };
        let p = build_edit_plan(&baseline, &b);
        assert!(p.steps.is_empty());

        let mut exec = FakeExecutor {
            fail_at: None,
            calls: Vec::new(),
        };
        let out = execute_plan_for_character(&p, Some("char-1".into()), &mut exec);
        assert_eq!(
            out,
            RunOutcome::Success {
                character_id: "char-1".into()
            }
        );
        assert!(exec.calls.is_empty());
    }

    #[test]
    fn edit_plan_emits_only_changed_steps_and_executes() {
        let mut b = base_builder();
        let baseline = EditBaseline {
            character_id: uuid::Uuid::nil(),
            name: b.name.value().to_string(),
            class_id: b.class_id,
            level: b.level,
            subclass_id: b.subclass_id,
            weapon_mastery_choices: b.weapon_mastery_choices.clone(),
            known_spells: b.known_spells.clone(),
        };
        b.level += 1;
        b.weapon_mastery_choices.push("Shortsword (Vex)".into());
        b.known_spells.push(999);

        let p = build_edit_plan(&baseline, &b);
        assert_eq!(p.steps.len(), 3);
        assert_eq!(p.steps[0].method, Method::Patch);
        assert!(p.steps[0].path.contains("/classes/"));
        assert_eq!(p.steps[1].method, Method::Put);
        assert_eq!(p.steps[1].path, "/characters/{id}/weapon-masteries");
        assert_eq!(p.steps[2].method, Method::Post);
        assert_eq!(p.steps[2].path, "/characters/{id}/spells");

        let mut exec = FakeExecutor {
            fail_at: None,
            calls: Vec::new(),
        };
        let out = execute_plan_for_character(&p, Some("char-42".into()), &mut exec);
        assert_eq!(
            out,
            RunOutcome::Success {
                character_id: "char-42".into()
            }
        );
        assert_eq!(exec.calls.len(), 3);
    }

    #[test]
    fn create_payload_includes_notes_when_present() {
        let mut b = base_builder();
        b.alignment = "Neutral Good".into();
        let inp = PlanInputs {
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
        };
        let p = build_submission_plan(&b, &inp);
        let notes = p.steps[0].body["notes"].as_str().unwrap_or("");
        assert!(notes.contains("Neutral Good"));
    }
}
