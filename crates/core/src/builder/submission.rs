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

use crate::builder::feat_choices::{FeatProficiencies, FeatSource};
use crate::builder::state::{
    BuilderAsiChoice, BuilderClassEntry, BuilderMode, BuilderSpellPick, BuilderState,
};
use crate::models::character::{
    AsiChoiceRequest, CreateCharacterRequest, LevelUpRequest, SkillGrant, SkillLevel, SkillSource,
    UpdateCharacterRequest,
};
use serde_json::json;

// ── Plan types ────────────────────────────────────────────────────────────────

/// HTTP method of one planned call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Post,
    Patch,
    Put,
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
    pub fn new(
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

/// Display name ("Sleight of Hand") for a canonical lowercase skill name, taken
/// from the builder's standard skill list. Unknown names pass through unchanged.
pub fn skill_display_name(canonical: &'static str) -> &'static str {
    crate::builder::class::ALL_STANDARD_SKILLS
        .iter()
        .copied()
        .find(|display| display.to_lowercase() == canonical)
        .unwrap_or(canonical)
}

fn skills_section(b: &BuilderState, background_fixed: &[String]) -> Vec<SkillGrant> {
    let mut out: Vec<SkillGrant> = Vec::new();
    let mut push = |name: &str, level: SkillLevel, source: SkillSource, grant_key: Option<&str>| {
        if let Some(lower) = canonical_skill(name) {
            let grant = SkillGrant {
                skill: lower.to_string(),
                level,
                source,
                grant_key: grant_key.map(str::to_string),
            };
            if !out.iter().any(|g| g.skill == grant.skill) {
                out.push(grant);
            }
        }
    };
    for s in &b.skill_choices {
        push(s, SkillLevel::Proficiency, SkillSource::Class, None);
    }
    if let Some(ref s) = b.race_skill_choice {
        push(s, SkillLevel::Proficiency, SkillSource::Species, None);
    }
    if let Some(ref s) = b.keen_senses_choice {
        push(s, SkillLevel::Proficiency, SkillSource::Species, None);
    }
    for s in b
        .grant_choices
        .get(crate::builder::species_options::SKILL_KEY)
        .into_iter()
        .flatten()
    {
        push(s, SkillLevel::Proficiency, SkillSource::Species, None);
    }
    for s in &b.feat_skill_choices {
        push(s, SkillLevel::Proficiency, SkillSource::Feat, None);
    }
    // Class/subclass grants that pick skills (e.g. Tactician Scholar bonus
    // proficiencies) are class-sourced proficiencies, keyed by their grant.
    for (gk, picks) in &b.grant_choices {
        // Feat skills are sent with their feat's proficiencies.
        if gk.ends_with(":skill") && !gk.starts_with("feat:") {
            for s in picks {
                push(s, SkillLevel::Proficiency, SkillSource::Class, Some(gk));
            }
        }
    }
    // Fixed background proficiencies. A duplicate of a skill granted earlier
    // (class, species, feat) is dropped by `push`, so the replacement pick
    // below is the only extra proficiency the background adds in that case.
    for s in background_fixed {
        push(s, SkillLevel::Proficiency, SkillSource::Background, None);
    }
    for s in &b.background_skill_replacements {
        push(s, SkillLevel::Proficiency, SkillSource::Background, None);
    }
    // Expertise last: upgrade the matching proficiency in place if we already
    // grant it, otherwise emit it on its own. Never invents a proficiency the
    // player did not take (the picker only offers the intersection).
    // Each pick keeps the key of the grant that produced it (`None` for the
    // standalone expertise choice).
    let expertise: Vec<(String, Option<String>)> = b
        .grant_choices
        .iter()
        .filter(|(gk, _)| gk.ends_with(":expertise") && !gk.starts_with("feat:"))
        .flat_map(|(gk, picks)| picks.iter().map(move |p| (p.clone(), Some(gk.clone()))))
        .chain(b.expertise_choice.iter().map(|p| (p.clone(), None)))
        .collect();
    for (s, gk) in &expertise {
        if let Some(lower) = canonical_skill(s) {
            match out.iter_mut().find(|g| g.skill == lower) {
                Some(existing) => {
                    existing.level = SkillLevel::Expertise;
                    if gk.is_some() {
                        existing.grant_key = gk.clone();
                    }
                }
                None => out.push(SkillGrant {
                    skill: lower.to_string(),
                    level: SkillLevel::Expertise,
                    source: SkillSource::Class,
                    grant_key: gk.clone(),
                }),
            }
        }
    }
    out
}

/// Languages for `CreateCharacterRequest.languages`: the picked standard
/// languages first, then any `:language` grant picks, deduplicated in order.
fn merged_languages(b: &BuilderState) -> Vec<String> {
    let mut langs = b.chosen_languages.clone();
    for (gk, picks) in &b.grant_choices {
        if gk.ends_with(":language") {
            for l in picks {
                if !langs.contains(l) {
                    langs.push(l.clone());
                }
            }
        }
    }
    langs
}

/// The source level encoded in a grant key
/// (`class:<src>:<class>:<feature>:<level>:<type>`).
fn grant_key_level(gk: &str) -> Option<i32> {
    gk.split(':').nth(4)?.parse().ok()
}

/// `masteries` payload items. Grant-driven picks carry their `grant_key` and
/// source level; without any `:weapon_mastery` grant the legacy flat list is
/// sent unchanged (source level 1, no grant key).
fn weapon_mastery_items(b: &BuilderState) -> Vec<serde_json::Value> {
    let mut items: Vec<serde_json::Value> = Vec::new();
    for (gk, picks) in &b.grant_choices {
        if gk.ends_with(":weapon_mastery") {
            let level = grant_key_level(gk).unwrap_or(1);
            for name in picks {
                items.push(json!({ "mastery_name": name, "source_level": level, "grant_key": gk }));
            }
        }
    }
    if items.is_empty() {
        items = b
            .weapon_mastery_choices
            .iter()
            .map(|name| json!({ "mastery_name": name, "source_level": 1 }))
            .collect();
    }
    items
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
    /// Starting items: `(item_id, quantity)`.
    pub equipment_items: Vec<(i32, i32)>,
    /// Starting gold of the chosen class and background packages.
    pub gold_gp: i32,
    /// Backend ids for the race lineage (if a lineage was selected).
    pub race_lineage: Option<LineageSelection>,
    /// Fixed skill proficiencies granted by the selected background
    /// (mechanic keys such as `"arcana"`), sent as Background-sourced skills.
    pub background_fixed_skills: Vec<String>,
    /// Multiclass classes after the primary one, in the order they were added.
    pub additional_classes: Vec<MulticlassPlanInput>,
    /// Ability increases of the background's and the species' feats, added to
    /// the scores sent on create.
    pub origin_feat_bumps: [i32; 6],
    /// Proficiencies of the feats taken now (origin and ASI feats).
    pub feat_proficiencies: Vec<FeatProficiencies>,
}

/// One additional class (multiclass entry after the primary) to add to the character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MulticlassPlanInput {
    pub class_id: i32,
    /// Final level of this class.
    pub level: i32,
    /// Level at which this class takes its subclass.
    pub subclass_unlock_level: i32,
    pub subclass_id: Option<i32>,
}

/// A resolved race lineage selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageSelection {
    pub race_lineage_id: i32,
    pub spellcasting_ability: Option<String>,
    pub chosen_cantrip_name: Option<String>,
}

/// One `POST /characters/{id}/asi-choice` step for a structured choice.
fn asi_choice_step(c: &BuilderAsiChoice) -> PlanStep {
    // A feat may also carry the +1 its ability part asks for: the server
    // ignores the bump when it is older, so it is always sent.
    let bump = |i: usize| (c.bumps[i] > 0).then_some(c.bumps[i]);
    let req = AsiChoiceRequest {
        bump_str: bump(0),
        bump_dex: bump(1),
        bump_con: bump(2),
        bump_int: bump(3),
        bump_wis: bump(4),
        bump_cha: bump(5),
        feat_id: c.feat_id,
        source_type: Some(if c.feat_id.is_some() { "asi" } else { "level" }.to_string()),
        gained_at_level: Some(c.level),
        class_id: Some(c.class_id),
    };
    PlanStep::new(
        format!("asi choice at level {}", c.level),
        Method::Post,
        "/characters/{id}/asi-choice",
        serde_json::to_value(&req).unwrap_or_default(),
    )
}

/// `POST /characters/{id}/proficiencies/batch` with the rows of one feat.
fn feat_batch_step(fp: &FeatProficiencies) -> PlanStep {
    PlanStep::new(
        format!("add {} proficiencies", fp.feat_name),
        Method::Post,
        "/characters/{id}/proficiencies/batch",
        serde_json::Value::Array(fp.rows.clone()),
    )
}

/// The steps of one ASI choice. A feat taken there sends its proficiencies
/// right after it; when the choice is skipped, so is this.
fn asi_steps(c: &BuilderAsiChoice, feats: &[FeatProficiencies]) -> Vec<PlanStep> {
    let mut out = vec![asi_choice_step(c)];
    if c.feat_id.is_some()
        && let Some(fp) = feats.iter().find(|f| {
            f.source
                == FeatSource::Asi {
                    class_id: c.class_id,
                    level: c.level,
                }
        })
    {
        out.push(feat_batch_step(fp));
    }
    out
}

/// `POST /characters/{id}/spells` for one pick of the Spells step.
fn spell_pick_step(pick: &BuilderSpellPick) -> Option<PlanStep> {
    let (kind, id) = pick.source.split_once(':')?;
    let id: i32 = id.parse().ok()?;
    let mut body = json!({
        "spell_id": pick.spell_id,
        "is_prepared": pick.prepared,
        "source_type": kind,
        "in_spellbook": pick.in_spellbook,
        // Feat spells do not count against a class's prepared spells.
        "always_prepared": kind == "feat",
    });
    let source_field = if kind == "feat" {
        "source_feat_id"
    } else {
        "source_class_id"
    };
    body[source_field] = json!(id);
    Some(PlanStep::new(
        format!("add spell {}", pick.spell_id),
        Method::Post,
        "/characters/{id}/spells",
        body,
    ))
}

/// Build the ordered submission plan. Pure: no I/O, no network.
pub fn build_submission_plan(b: &BuilderState, inputs: &PlanInputs) -> SubmissionPlan {
    let mut steps: Vec<PlanStep> = Vec::new();
    let skipped: Vec<String> = Vec::new();

    let Some(class_id) = b.class_id else {
        return SubmissionPlan { steps, skipped };
    };

    // ── 1. Create character (with skills; no max_hp) ──
    let origin = inputs.origin_feat_bumps;
    let total = |i: usize| b.abilities[i] + b.bg_ability_bonuses[i] + origin[i];
    let skills = skills_section(b, &inputs.background_fixed_skills);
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
        languages: {
            let langs = merged_languages(b);
            if langs.is_empty() { None } else { Some(langs) }
        },
        skills: if skills.is_empty() {
            None
        } else {
            Some(skills)
        },
        gp: if inputs.gold_gp > 0 {
            Some(inputs.gold_gp)
        } else {
            None
        },
        notes: crate::builder::submit::build_notes(b),
        size: b
            .grant_choices
            .get(crate::builder::species_options::SIZE_KEY)
            .and_then(|picks| picks.first().cloned()),
    };
    let mut create_step = PlanStep::new(
        "create character",
        Method::Post,
        "/characters",
        serde_json::to_value(&create).unwrap_or_default(),
    );
    create_step.creates_character = true;
    steps.push(create_step);

    // ── 1b. Ability of an origin Magic Initiate ──
    // Creating the character adds the feat without one, and no endpoint edits
    // a feat, so it is replaced before anything else depends on it.
    for (feat, ability, source) in [
        (
            b.background_feat_id,
            &b.background_feat_ability,
            "background",
        ),
        (b.bonus_feat_id, &b.bonus_feat_ability, "race"),
    ] {
        let (Some(feat_id), Some(ability)) = (feat, ability) else {
            continue;
        };
        steps.push(PlanStep::new(
            format!("replace {source} feat"),
            Method::Delete,
            format!("/characters/{{id}}/feats/{feat_id}"),
            json!({}),
        ));
        steps.push(PlanStep::new(
            format!("set {source} feat ability"),
            Method::Post,
            "/characters/{id}/feats",
            json!({
                "feat_id": feat_id,
                "chosen_ability": ability,
                "source_type": source,
            }),
        ));
    }

    // ── 1c. Tool the background lets the player choose ──
    for tool in b
        .grant_choices
        .get(crate::builder::equipment::BG_TOOL_KEY)
        .into_iter()
        .flatten()
    {
        steps.push(PlanStep::new(
            format!("add tool proficiency {tool}"),
            Method::Post,
            "/characters/{id}/proficiencies",
            json!({ "category": "tool", "name": tool, "source": "background" }),
        ));
    }
    // The background's and the species' feats give their picks here, after
    // the character exists. ASI feats follow their own choice below.
    for fp in inputs
        .feat_proficiencies
        .iter()
        .filter(|fp| !matches!(fp.source, FeatSource::Asi { .. }))
    {
        steps.push(feat_batch_step(fp));
    }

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

    // ── 2b. Structured ASI / feat choices for the primary class ──
    // Sent AFTER the level-ups: the backend increments stats in SQL, so the
    // create request never carries these bumps.
    let mut asi_choices: Vec<&BuilderAsiChoice> = b
        .structured_asi_choices
        .iter()
        .filter(|c| c.class_id == class_id && c.level <= b.level)
        .collect();
    asi_choices.sort_by_key(|c| c.level);
    for choice in asi_choices {
        steps.extend(asi_steps(choice, &inputs.feat_proficiencies));
    }

    // ── 2c. Additional (multiclass) classes, in entry order ──
    // Each class is added at level 1, then leveled to its final level. Its
    // subclass is sent with the level-up at its unlock level; its ASI choices
    // follow. These come after the primary's ASI so prerequisites can use them.
    for mc in &inputs.additional_classes {
        let mc_class = mc.class_id;
        steps.push(PlanStep::new(
            format!("add class {mc_class}"),
            Method::Post,
            "/characters/{id}/classes",
            json!({
                "class_id": mc_class,
                "ignore_prerequisites": b.is_manual_mode(),
            }),
        ));
        if mc.subclass_unlock_level == 1
            && let Some(sc) = mc.subclass_id
        {
            steps.push(PlanStep::new(
                format!("set class {mc_class} to level 1 with subclass"),
                Method::Patch,
                format!("/characters/{{id}}/classes/{mc_class}"),
                json!({ "level": 1, "subclass_id": sc }),
            ));
        }
        for level in 2..=mc.level {
            let subclass_for_call = if level == mc.subclass_unlock_level {
                mc.subclass_id
            } else {
                None
            };
            let req = LevelUpRequest {
                hp_method: hp_method.to_string(),
                hp_roll: None,
                subclass_id: subclass_for_call,
            };
            steps.push(PlanStep::new(
                format!("class {mc_class} level up to {level}"),
                Method::Post,
                format!("/characters/{{id}}/classes/{mc_class}/level-up"),
                serde_json::to_value(&req).unwrap_or_default(),
            ));
        }
        let mut mc_asi: Vec<&BuilderAsiChoice> = b
            .structured_asi_choices
            .iter()
            .filter(|c| c.class_id == mc_class && c.level <= mc.level)
            .collect();
        mc_asi.sort_by_key(|c| c.level);
        for choice in mc_asi {
            steps.extend(asi_steps(choice, &inputs.feat_proficiencies));
        }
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
    let masteries = weapon_mastery_items(b);
    if !masteries.is_empty() {
        steps.push(PlanStep::new(
            "set weapon masteries",
            Method::Put,
            "/characters/{id}/weapon-masteries",
            json!({ "masteries": masteries }),
        ));
    }

    // ── 5. Spells ──
    steps.extend(b.spell_picks.iter().filter_map(spell_pick_step));
    for spell_id in &b.known_spells {
        steps.push(PlanStep::new(
            format!("add spell {spell_id}"),
            Method::Post,
            "/characters/{id}/spells",
            json!({ "spell_id": spell_id, "is_prepared": true }),
        ));
    }

    // ── 6. Equipment ──
    for (item_id, qty) in &inputs.equipment_items {
        steps.push(PlanStep::new(
            format!("add inventory item {item_id}"),
            Method::Post,
            "/characters/{id}/inventory",
            json!({ "item_id": item_id, "quantity": qty }),
        ));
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
                crate::client::trouble::short_text(body)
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
///
/// Captured once by `Core::open_builder_edit` (via `hydrate_edit_builder`) and
/// stored in `BuilderMode::Edit`. Everything here is the server's state at open
/// time; the live builder state is compared against it when saving.
#[derive(Debug, Clone, PartialEq)]
pub struct EditBaseline {
    pub character_id: uuid::Uuid,
    /// Full character as fetched (name, languages, ability scores, ...).
    pub character: crate::models::character::Character,
    pub name: String,
    /// Primary class / level / subclass (mirrors `classes[0]`).
    pub class_id: Option<i32>,
    pub level: i32,
    pub subclass_id: Option<i32>,
    /// Every class the character had, primary first.
    pub classes: Vec<crate::builder::state::BuilderClassEntry>,
    pub proficiencies: Vec<crate::models::character::CharacterProficiency>,
    /// Decision points the manifest reported as `Complete` when the builder was
    /// opened (ASI picks, grants, weapon masteries, ...). Keyed by
    /// (class_name, source_slug, level, choice_type, grant_key) when merged, so
    /// they keep their completed state while the live preview is re-computed.
    /// Replaces an `asi_levels_filled` list: a plain (class, level) pair cannot
    /// tell a skill grant from an ASI at the same level.
    pub completed_points: Vec<crate::models::character::DecisionPoint>,
    pub weapon_mastery_choices: Vec<String>,
    pub known_spells: Vec<i32>,
}

/// Live class list of the builder (primary first). Falls back to the primary
/// class fields when no multiclass entries exist (legacy single-class state).
fn live_class_entries(b: &BuilderState) -> Vec<BuilderClassEntry> {
    if !b.multiclass_entries.is_empty() {
        return b.multiclass_entries.clone();
    }
    b.class_id
        .map(|class_id| BuilderClassEntry {
            class_id,
            class_name: String::new(),
            source_slug: String::new(),
            level: b.level,
            subclass_id: b.subclass_id,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        })
        .into_iter()
        .collect()
}

/// Server class list captured at open time, with the same fallback.
fn baseline_class_entries(baseline: &EditBaseline) -> Vec<BuilderClassEntry> {
    if !baseline.classes.is_empty() {
        return baseline.classes.clone();
    }
    baseline
        .class_id
        .map(|class_id| BuilderClassEntry {
            class_id,
            class_name: String::new(),
            source_slug: String::new(),
            level: baseline.level,
            subclass_id: baseline.subclass_id,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        })
        .into_iter()
        .collect()
}

/// One `level-up` step for `class_id` at `level`, with the subclass attached
/// when `level` is the class's unlock level.
fn level_up_step(b: &BuilderState, class_id: i32, level: i32, e: &BuilderClassEntry) -> PlanStep {
    let req = LevelUpRequest {
        hp_method: b.hp_method.as_wire().to_string(),
        hp_roll: None,
        subclass_id: if level == e.subclass_unlock_level {
            e.subclass_id
        } else {
            None
        },
    };
    PlanStep::new(
        format!("class {class_id} level up to {level}"),
        Method::Post,
        format!("/characters/{{id}}/classes/{class_id}/level-up"),
        serde_json::to_value(&req).unwrap_or_default(),
    )
}

/// The class level recorded in the baseline for `class_id`, if any.
pub fn baseline_class_level(baseline: &EditBaseline, class_id: i32) -> Option<i32> {
    baseline_class_entries(baseline)
        .iter()
        .find(|e| e.class_id == class_id)
        .map(|e| e.level)
}

/// True when a row at `row_level` was already validated at creation: the
/// class is in the baseline at a level at or above the row's level.
pub fn past_baseline_level(baseline_level: Option<i32>, row_level: i32) -> bool {
    matches!(baseline_level, Some(b) if row_level <= b)
}

/// Build an incremental edit plan comparing `b` against `baseline`.
///
/// Never emits `POST /characters`: the character already exists. Classes that
/// disappeared from the builder are reported in `skipped`, never deleted.
pub fn build_edit_plan(
    baseline: &EditBaseline,
    b: &BuilderState,
    feats: &[FeatProficiencies],
) -> SubmissionPlan {
    let mut steps: Vec<PlanStep> = Vec::new();
    let base_classes = baseline_class_entries(baseline);
    let entries = live_class_entries(b);

    // ── 0. Character row: name and `:language` grant picks ──
    // It goes first and carries the baseline max and current HP. The backend
    // lowers max HP itself when a level goes down or a class is removed, so a
    // later PUT would send the old numbers back and undo that.
    let mut merged_languages = baseline.character.languages.clone().unwrap_or_default();
    let before_languages = merged_languages.len();
    for (gk, picks) in &b.grant_choices {
        if gk.ends_with(":language") {
            for lang in picks {
                if !merged_languages.contains(lang) {
                    merged_languages.push(lang.clone());
                }
            }
        }
    }
    let languages_changed = merged_languages.len() != before_languages;
    let name_changed = b.name.value().trim() != baseline.name.trim();
    if name_changed || languages_changed {
        let mut req = UpdateCharacterRequest::from_character(&baseline.character);
        req.name = b.name.value().trim().to_string();
        req.languages = if merged_languages.is_empty() {
            None
        } else {
            Some(merged_languages)
        };
        steps.push(PlanStep::new(
            "update character",
            Method::Put,
            "/characters/{id}",
            serde_json::to_value(&req).unwrap_or_default(),
        ));
    }

    // ── a. Shrinks: removed classes, then lowered levels ──
    // The backend drops everything above a lowered level (ASIs, feats,
    // masteries, HP) and deletes removed classes. These run after the
    // character row, and before any level-up or new class.
    for base in &base_classes {
        if !entries.iter().any(|e| e.class_id == base.class_id) {
            let name = if base.class_name.is_empty() {
                format!("class {}", base.class_id)
            } else {
                base.class_name.clone()
            };
            steps.push(PlanStep::new(
                format!("remove class {name}"),
                Method::Delete,
                format!("/characters/{{id}}/classes/{}", base.class_id),
                json!(null),
            ));
        }
    }
    for e in &entries {
        if let Some(base) = base_classes.iter().find(|c| c.class_id == e.class_id)
            && e.level < base.level
        {
            steps.push(PlanStep::new(
                format!("lower class {} to level {}", e.class_id, e.level),
                Method::Post,
                format!("/characters/{{id}}/classes/{}/level-down", e.class_id),
                json!({ "level": e.level }),
            ));
        }
    }

    // ── b. Classes: level-ups, PATCH for decreases / subclass changes, new classes ──
    for e in &entries {
        match base_classes.iter().find(|c| c.class_id == e.class_id) {
            Some(base) => {
                let mut subclass_sent = false;
                if e.level > base.level {
                    for level in (base.level + 1)..=e.level {
                        if level == e.subclass_unlock_level && e.subclass_id.is_some() {
                            subclass_sent = true;
                        }
                        steps.push(level_up_step(b, e.class_id, level, e));
                    }
                }
                // Lowering is done by `level-down` above. A subclass change is
                // PATCHed unless the class drops below its unlock level, where
                // the backend clears the subclass itself.
                let lowered = e.level < base.level;
                let subclass_kept = !lowered || e.level >= e.subclass_unlock_level;
                if e.subclass_id != base.subclass_id && !subclass_sent && subclass_kept {
                    steps.push(PlanStep::new(
                        format!("update class {} subclass", e.class_id),
                        Method::Patch,
                        format!("/characters/{{id}}/classes/{}", e.class_id),
                        json!({ "level": e.level, "subclass_id": e.subclass_id }),
                    ));
                }
            }
            None => {
                steps.push(PlanStep::new(
                    format!("add class {}", e.class_id),
                    Method::Post,
                    "/characters/{id}/classes",
                    json!({
                        "class_id": e.class_id,
                        "ignore_prerequisites": b.is_manual_mode(),
                    }),
                ));
                if e.subclass_unlock_level == 1
                    && let Some(sc) = e.subclass_id
                {
                    steps.push(PlanStep::new(
                        format!("set class {} to level 1 with subclass", e.class_id),
                        Method::Patch,
                        format!("/characters/{{id}}/classes/{}", e.class_id),
                        json!({ "level": 1, "subclass_id": sc }),
                    ));
                }
                for level in 2..=e.level {
                    steps.push(level_up_step(b, e.class_id, level, e));
                }
            }
        }
    }
    // ── c. New structured ASI / feat choices ──
    for c in &b.structured_asi_choices {
        let Some(entry) = entries.iter().find(|e| e.class_id == c.class_id) else {
            continue;
        };
        if c.level > entry.level {
            continue;
        }
        let already_completed = baseline.completed_points.iter().any(|p| {
            crate::builder::class::is_asi_like(&p.choice_type)
                && p.level == c.level
                && p.class_name
                    .as_deref()
                    .is_none_or(|n| n == entry.class_name || entry.class_name.is_empty())
        });
        if !already_completed {
            steps.extend(asi_steps(c, feats));
        }
    }

    // ── d. New `:skill` / `:expertise` picks ──
    // Feat picks are sent with their feat (section c), never here.
    let mut seen: Vec<(String, &'static str)> = Vec::new();
    for (gk, picks) in &b.grant_choices {
        if gk.starts_with("feat:") {
            continue;
        }
        let proficiency_type = if gk.ends_with(":expertise") {
            "expertise"
        } else if gk.ends_with(":skill") {
            "proficiency"
        } else {
            continue;
        };
        for pick in picks {
            let Some(name) = canonical_skill(pick) else {
                continue;
            };
            let already = baseline.proficiencies.iter().any(|p| {
                p.category == "skill"
                    && canonical_skill(&p.name) == Some(name)
                    && (proficiency_type == "proficiency" || p.proficiency_type == "expertise")
            });
            if already
                || seen
                    .iter()
                    .any(|(n, t)| n == name && *t == proficiency_type)
            {
                continue;
            }
            seen.push((name.to_string(), proficiency_type));
            steps.push(PlanStep::new(
                format!("add {proficiency_type} in {name}"),
                Method::Post,
                "/characters/{id}/proficiencies",
                json!({
                    "category": "skill",
                    "name": name,
                    "proficiency_type": proficiency_type,
                    "source": "class",
                    "grant_key": gk,
                }),
            ));
        }
    }

    // ── e. Weapon masteries (changed set only) ──
    let mut live_masteries: Vec<String> = weapon_mastery_items(b)
        .iter()
        .filter_map(|m| m["mastery_name"].as_str().map(str::to_string))
        .collect();
    let mut base_masteries = baseline.weapon_mastery_choices.clone();
    live_masteries.sort();
    base_masteries.sort();
    if live_masteries != base_masteries {
        steps.push(PlanStep::new(
            "set weapon masteries",
            Method::Put,
            "/characters/{id}/weapon-masteries",
            json!({ "masteries": weapon_mastery_items(b) }),
        ));
    }

    // ── f. New known spells ──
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

/// The plan for whatever mode the builder is in: Create runs the create plan,
/// Edit runs the incremental edit plan. Never produces `POST /characters` in Edit.
pub fn plan_for_builder(b: &BuilderState, inputs: &PlanInputs) -> SubmissionPlan {
    match &b.mode {
        BuilderMode::Create => build_submission_plan(b, inputs),
        BuilderMode::Edit { baseline, .. } => {
            build_edit_plan(baseline, b, &inputs.feat_proficiencies)
        }
    }
}

/// Walks a plan one answer at a time. The sync and async runners both use it,
/// so they stop and report the same way.
pub struct PlanRun<'a> {
    plan: &'a SubmissionPlan,
    character_id: Option<String>,
    next: usize,
    completed: usize,
}

impl<'a> PlanRun<'a> {
    /// `existing_id` is the character in Edit mode; `None` in Create mode.
    pub fn new(plan: &'a SubmissionPlan, existing_id: Option<String>) -> Self {
        Self {
            plan,
            character_id: existing_id,
            next: 0,
            completed: 0,
        }
    }

    /// The step to send now, or `None` once every step has succeeded.
    pub fn next_step(&self) -> Option<&'a PlanStep> {
        self.plan.steps.get(self.next)
    }

    /// The id to substitute into `{id}`, once known.
    pub fn character_id(&self) -> Option<&str> {
        self.character_id.as_deref()
    }

    /// Record the answer to the step from [`Self::next_step`]. `Some` only when
    /// the run has failed, and then the run is over.
    pub fn answered(&mut self, answer: StepResult) -> Option<RunOutcome> {
        let step = self.plan.steps.get(self.next)?;
        match answer {
            Ok(value) => {
                if step.creates_character && self.character_id.is_none() {
                    self.character_id =
                        value.get("id").and_then(|v| v.as_str()).map(str::to_string);
                }
                self.completed += 1;
                self.next += 1;
                None
            }
            Err(error) => Some(RunOutcome::Failed {
                character_id: self.character_id.clone(),
                step_name: step.name.clone(),
                error,
                completed: self.completed,
            }),
        }
    }

    /// The outcome once every step has succeeded.
    pub fn finish(self) -> RunOutcome {
        match self.character_id {
            Some(id) => RunOutcome::Success { character_id: id },
            None => RunOutcome::Failed {
                character_id: None,
                step_name: self
                    .plan
                    .steps
                    .first()
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| "create character".to_string()),
                error: PlanError {
                    status: 0,
                    message: "server did not return a character id".to_string(),
                },
                completed: self.completed,
            },
        }
    }
}

/// Run a plan sequentially, starting from an optional `existing_id` (Edit mode).
#[allow(dead_code)]
pub fn execute_plan_for_character<E: PlanExecutor>(
    plan: &SubmissionPlan,
    existing_id: Option<String>,
    exec: &mut E,
) -> RunOutcome {
    let mut run = PlanRun::new(plan, existing_id);
    loop {
        let Some(step) = run.next_step() else {
            return run.finish();
        };
        let answer = exec.execute(step, run.character_id());
        if let Some(failed) = run.answered(answer) {
            return failed;
        }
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
    use crate::builder::state::{AbilityMethod, BuilderState};
    use crate::text_input::TextInputState;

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
            origin_feat_bumps: [0; 6],
            feat_proficiencies: Vec::new(),
            additional_classes: Vec::new(),
            subclass_unlock_level: unlock,
            subclass_id: subclass,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
            background_fixed_skills: Vec::new(),
        };
        build_submission_plan(b, &inp)
    }

    #[test]
    fn skills_section_json_carries_grant_keys_only_for_grant_picks() {
        let mut b = base_builder();
        b.skill_choices = vec!["Stealth".into()];
        b.grant_choices
            .insert("class:x:skill".into(), vec!["Arcana".into()]);
        b.grant_choices
            .insert("class:x:expertise".into(), vec!["History".into()]);
        let json = serde_json::to_value(skills_section(&b, &[])).expect("serialize");
        let find = |name: &str| -> serde_json::Value {
            json.as_array()
                .expect("array")
                .iter()
                .find(|v| v["skill"] == name)
                .cloned()
                .unwrap_or_else(|| panic!("missing {name} in {json}"))
        };
        let arcana = find("arcana");
        assert_eq!(arcana["level"], "proficiency");
        assert_eq!(arcana["grant_key"], "class:x:skill");
        let history = find("history");
        assert_eq!(history["level"], "expertise");
        assert_eq!(history["grant_key"], "class:x:expertise");
        let stealth = find("stealth");
        assert!(
            stealth.get("grant_key").is_none(),
            "non-grant skill must omit grant_key: {stealth}"
        );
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
        let inp = PlanInputs {
            origin_feat_bumps: [0; 6],
            feat_proficiencies: Vec::new(),
            additional_classes: Vec::new(),
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 50,
            race_lineage: None,
            background_fixed_skills: Vec::new(),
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
        let b = base_builder();
        let inp = PlanInputs {
            origin_feat_bumps: [0; 6],
            feat_proficiencies: Vec::new(),
            additional_classes: Vec::new(),
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: vec![(7, 1), (12, 2)],
            gold_gp: 0,
            race_lineage: None,
            background_fixed_skills: Vec::new(),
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
    fn spell_picks_carry_their_source() {
        let pick = |source: &str, spell_id, prepared, in_spellbook| BuilderSpellPick {
            source: source.into(),
            spell_id,
            prepared,
            in_spellbook,
        };
        let mut b = base_builder();
        b.background_feat_id = Some(153);
        b.background_feat_ability = Some("int".into());
        b.spell_picks = vec![
            pick("class:28", 1, false, true),
            pick("subclass:24", 2, true, false),
            pick("feat:153", 3, true, false),
        ];
        b.grant_choices.insert(
            crate::builder::equipment::BG_TOOL_KEY.into(),
            vec!["Dice Set".into()],
        );
        let p = plan(&b, 3, None);
        let bodies: Vec<&serde_json::Value> = p
            .steps
            .iter()
            .filter(|s| s.path.ends_with("/spells"))
            .map(|s| &s.body)
            .collect();
        assert_eq!(bodies[0]["source_class_id"], 28);
        assert_eq!(bodies[0]["is_prepared"], false);
        assert_eq!(bodies[0]["in_spellbook"], true);
        assert_eq!(bodies[1]["source_type"], "subclass");
        assert_eq!(bodies[2]["source_feat_id"], 153);
        assert_eq!(bodies[2]["always_prepared"], true);
        // The feat is replaced right after create, to store its ability.
        assert_eq!(p.steps[1].method, Method::Delete);
        assert_eq!(p.steps[2].body["chosen_ability"], "int");
        assert_eq!(p.steps[3].body["name"], "Dice Set");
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
            origin_feat_bumps: [0; 6],
            feat_proficiencies: Vec::new(),
            additional_classes: Vec::new(),
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
            background_fixed_skills: Vec::new(),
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

    fn skill_grant_for(skills: &[serde_json::Value], name: &str) -> Option<serde_json::Value> {
        skills.iter().find(|g| g["skill"] == name).cloned()
    }

    #[test]
    fn keen_senses_choice_is_emitted_as_species_skill() {
        let mut b = base_builder();
        b.keen_senses_choice = Some("Perception".into());
        let inp = PlanInputs {
            origin_feat_bumps: [0; 6],
            feat_proficiencies: Vec::new(),
            additional_classes: Vec::new(),
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
            background_fixed_skills: Vec::new(),
        };
        let p = build_submission_plan(&b, &inp);
        let skills = p.steps[0].body["skills"].as_array().unwrap();
        let perception =
            skill_grant_for(skills, "perception").expect("keen senses skill must be emitted");
        assert_eq!(perception["level"], "proficiency");
        assert_eq!(perception["source"], "species");
    }

    #[test]
    fn background_fixed_skills_are_emitted_as_background_skills() {
        let b = base_builder();
        let inp = PlanInputs {
            origin_feat_bumps: [0; 6],
            feat_proficiencies: Vec::new(),
            additional_classes: Vec::new(),
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
            background_fixed_skills: vec!["arcana".into(), "history".into()],
        };
        let p = build_submission_plan(&b, &inp);
        let skills = p.steps[0].body["skills"].as_array().unwrap();
        for name in ["arcana", "history"] {
            let g = skill_grant_for(skills, name)
                .unwrap_or_else(|| panic!("background fixed skill {name} must be emitted"));
            assert_eq!(g["level"], "proficiency");
            assert_eq!(g["source"], "background");
        }
    }

    #[test]
    fn edit_plan_no_changes_is_empty_and_succeeds() {
        let b = base_builder();
        let baseline = EditBaseline {
            character_id: uuid::Uuid::nil(),
            character: crate::models::character::Character::default(),
            name: b.name.value().to_string(),
            class_id: b.class_id,
            level: b.level,
            subclass_id: b.subclass_id,
            classes: Vec::new(),
            proficiencies: Vec::new(),
            completed_points: Vec::new(),
            weapon_mastery_choices: b.weapon_mastery_choices.clone(),
            known_spells: b.known_spells.clone(),
        };
        let p = build_edit_plan(&baseline, &b, &[]);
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
            character: crate::models::character::Character::default(),
            name: b.name.value().to_string(),
            class_id: b.class_id,
            level: b.level,
            subclass_id: b.subclass_id,
            classes: Vec::new(),
            proficiencies: Vec::new(),
            completed_points: Vec::new(),
            weapon_mastery_choices: b.weapon_mastery_choices.clone(),
            known_spells: b.known_spells.clone(),
        };
        b.level += 1;
        b.weapon_mastery_choices.push("Shortsword (Vex)".into());
        b.known_spells.push(999);

        let p = build_edit_plan(&baseline, &b, &[]);
        assert_eq!(p.steps.len(), 3);
        // A level increase is a level-up call, not a PATCH.
        assert_eq!(p.steps[0].method, Method::Post);
        assert!(p.steps[0].path.ends_with("/level-up"));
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
            origin_feat_bumps: [0; 6],
            feat_proficiencies: Vec::new(),
            additional_classes: Vec::new(),
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
            background_fixed_skills: Vec::new(),
        };
        let p = build_submission_plan(&b, &inp);
        let notes = p.steps[0].body["notes"].as_str().unwrap_or("");
        assert!(notes.contains("Neutral Good"));
    }

    fn asi_plan_input() -> PlanInputs {
        PlanInputs {
            origin_feat_bumps: [0; 6],
            feat_proficiencies: Vec::new(),
            additional_classes: Vec::new(),
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
            background_fixed_skills: Vec::new(),
        }
    }

    fn stat_choice(level: i32, bumps: [i32; 6]) -> BuilderAsiChoice {
        BuilderAsiChoice {
            class_id: 1,
            level,
            bumps,
            feat_id: None,
            label: "+2 Intelligence".into(),
        }
    }

    #[test]
    fn plan_emits_asi_after_levelups_with_stat_bump_json() {
        let mut b = base_builder();
        b.level = 5;
        b.structured_asi_choices = vec![stat_choice(4, [0, 0, 0, 2, 0, 0])];
        let p = build_submission_plan(&b, &asi_plan_input());
        let asi_idx = p
            .steps
            .iter()
            .position(|s| s.path == "/characters/{id}/asi-choice")
            .expect("asi-choice step");
        let lvl4_idx = p
            .steps
            .iter()
            .position(|s| {
                s.path == "/characters/{id}/classes/1/level-up" && s.name == "level up to 4"
            })
            .expect("level 4 level-up");
        assert!(asi_idx > lvl4_idx, "asi must come after level-ups");
        let step = &p.steps[asi_idx];
        assert_eq!(step.method, Method::Post);
        assert_eq!(
            step.body,
            json!({"bump_int": 2, "source_type": "level", "gained_at_level": 4, "class_id": 1})
        );
    }

    #[test]
    fn plan_emits_feat_asi_with_feat_id_json() {
        let mut b = base_builder();
        b.level = 4;
        b.structured_asi_choices = vec![BuilderAsiChoice {
            class_id: 1,
            level: 4,
            bumps: [0; 6],
            feat_id: Some(42),
            label: "Alert".into(),
        }];
        let p = build_submission_plan(&b, &asi_plan_input());
        let step = p
            .steps
            .iter()
            .find(|s| s.path == "/characters/{id}/asi-choice")
            .expect("asi-choice step");
        assert_eq!(
            step.body,
            json!({"feat_id": 42, "source_type": "asi", "gained_at_level": 4, "class_id": 1})
        );
    }

    fn multiclass_inputs(extra: Vec<MulticlassPlanInput>) -> PlanInputs {
        PlanInputs {
            origin_feat_bumps: [0; 6],
            feat_proficiencies: Vec::new(),
            additional_classes: extra,
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
            background_fixed_skills: Vec::new(),
        }
    }

    #[test]
    fn multiclass_plan_orders_primary_then_secondary_classes() {
        let mut b = base_builder();
        b.class_id = Some(7);
        b.level = 5;
        b.structured_asi_choices = vec![
            BuilderAsiChoice {
                class_id: 7,
                level: 4,
                bumps: [0, 0, 0, 2, 0, 0],
                feat_id: None,
                label: "+2 Intelligence".into(),
            },
            BuilderAsiChoice {
                class_id: 9,
                level: 4,
                bumps: [0, 2, 0, 0, 0, 0],
                feat_id: None,
                label: "+2 Dexterity".into(),
            },
        ];
        let inp = multiclass_inputs(vec![MulticlassPlanInput {
            class_id: 9,
            level: 4,
            subclass_unlock_level: 3,
            subclass_id: Some(113),
        }]);
        let p = build_submission_plan(&b, &inp);
        let shape: Vec<(Method, &str)> = p
            .steps
            .iter()
            .map(|s| (s.method, s.path.as_str()))
            .collect();
        let expected: Vec<(Method, &str)> = vec![
            (Method::Post, "/characters"),
            (Method::Post, "/characters/{id}/classes/7/level-up"),
            (Method::Post, "/characters/{id}/classes/7/level-up"),
            (Method::Post, "/characters/{id}/classes/7/level-up"),
            (Method::Post, "/characters/{id}/classes/7/level-up"),
            (Method::Post, "/characters/{id}/asi-choice"),
            (Method::Post, "/characters/{id}/classes"),
            (Method::Post, "/characters/{id}/classes/9/level-up"),
            (Method::Post, "/characters/{id}/classes/9/level-up"),
            (Method::Post, "/characters/{id}/classes/9/level-up"),
            (Method::Post, "/characters/{id}/asi-choice"),
        ];
        assert_eq!(shape, expected);
        assert_eq!(p.steps[6].body["class_id"], 9);
        assert_eq!(p.steps[6].body["ignore_prerequisites"], false);
        assert_eq!(p.steps[7].body["subclass_id"], serde_json::Value::Null);
        assert_eq!(
            p.steps[8].body["subclass_id"], 113,
            "subclass at unlock level 3"
        );
        assert_eq!(p.steps[9].body["subclass_id"], serde_json::Value::Null);
        assert_eq!(p.steps[10].body["bump_dex"], 2);
        assert_eq!(p.steps[10].body["gained_at_level"], 4);
        assert_eq!(
            p.steps[5].body["bump_int"], 2,
            "primary ASI stays on primary"
        );
    }

    #[test]
    fn multiclass_unlock_level_one_patches_subclass_at_level_one() {
        let mut b = base_builder();
        b.class_id = Some(7);
        b.level = 2;
        let inp = multiclass_inputs(vec![MulticlassPlanInput {
            class_id: 9,
            level: 2,
            subclass_unlock_level: 1,
            subclass_id: Some(200),
        }]);
        let p = build_submission_plan(&b, &inp);
        let tail: Vec<(Method, &str)> = p.steps[1..]
            .iter()
            .map(|s| (s.method, s.path.as_str()))
            .collect();
        assert_eq!(
            tail,
            vec![
                (Method::Post, "/characters/{id}/classes/7/level-up"),
                (Method::Post, "/characters/{id}/classes"),
                (Method::Patch, "/characters/{id}/classes/9"),
                (Method::Post, "/characters/{id}/classes/9/level-up"),
            ]
        );
        assert_eq!(p.steps[3].body["level"], 1);
        assert_eq!(p.steps[3].body["subclass_id"], 200);
        assert_eq!(p.steps[4].body["subclass_id"], serde_json::Value::Null);
    }

    #[test]
    fn plan_skips_asi_above_primary_level() {
        let mut b = base_builder();
        b.level = 3;
        b.structured_asi_choices = vec![stat_choice(4, [0, 0, 0, 2, 0, 0])];
        let p = build_submission_plan(&b, &asi_plan_input());
        assert!(!p.steps.iter().any(|s| s.path.contains("asi-choice")));
    }

    #[test]
    fn create_request_excludes_structured_asi_bumps() {
        let mut b = base_builder();
        b.level = 5;
        b.abilities = [10, 10, 10, 10, 10, 10];
        b.structured_asi_choices = vec![stat_choice(4, [0, 0, 0, 2, 0, 0])];
        let p = build_submission_plan(&b, &asi_plan_input());
        assert_eq!(p.steps[0].body["int"], 10);
    }

    fn create_skills(p: &SubmissionPlan) -> Vec<serde_json::Value> {
        p.steps[0].body["skills"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn grant_skill_key_emits_class_proficiency() {
        let mut b = base_builder();
        b.grant_choices.insert(
            "subclass:xphb:tactician:scholar:3:skill".into(),
            vec!["Arcana".into(), "History".into()],
        );
        let skills = create_skills(&plan(&b, 3, None));
        for name in ["arcana", "history"] {
            let g = skill_grant_for(&skills, name).expect("grant skill emitted");
            assert_eq!(g["level"], "proficiency");
            assert_eq!(g["source"], "class");
        }
    }

    #[test]
    fn expertise_grant_wins_over_background_fixed_skill() {
        let mut b = base_builder();
        b.grant_choices.insert(
            "class:xphb:wizard:scholar:2:expertise".into(),
            vec!["Arcana".into()],
        );
        let inp = PlanInputs {
            origin_feat_bumps: [0; 6],
            feat_proficiencies: Vec::new(),
            additional_classes: Vec::new(),
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
            background_fixed_skills: vec!["arcana".into(), "history".into()],
        };
        let skills = create_skills(&build_submission_plan(&b, &inp));
        let arcana = skill_grant_for(&skills, "arcana").expect("arcana emitted");
        assert_eq!(
            arcana["level"], "expertise",
            "expertise must beat background duplicate"
        );
        let history = skill_grant_for(&skills, "history").expect("history emitted");
        assert_eq!(history["level"], "proficiency");
        assert_eq!(
            skills.iter().filter(|g| g["skill"] == "arcana").count(),
            1,
            "no duplicate arcana entry"
        );
    }

    #[test]
    fn language_grants_merge_after_chosen_and_dedupe() {
        let mut b = base_builder();
        b.chosen_languages = vec!["Elvish".into(), "Draconic".into()];
        b.grant_choices.insert(
            "class:xphb:tactician:polyglot:1:language".into(),
            vec!["Draconic".into(), "Abyssal".into()],
        );
        let p = plan(&b, 3, None);
        assert_eq!(
            p.steps[0].body["languages"],
            json!(["Elvish", "Draconic", "Abyssal"])
        );
    }

    #[test]
    fn weapon_mastery_grant_sends_grant_key_and_source_level() {
        let mut b = base_builder();
        let gk = "class:xphb:fighter:mastery:3:weapon_mastery";
        b.grant_choices
            .insert(gk.into(), vec!["Dagger".into(), "Shortsword".into()]);
        let p = plan(&b, 3, None);
        let wm = p
            .steps
            .iter()
            .find(|s| s.path == "/characters/{id}/weapon-masteries")
            .expect("PUT weapon masteries");
        assert_eq!(
            wm.body["masteries"],
            json!([
                { "mastery_name": "Dagger", "source_level": 3, "grant_key": gk },
                { "mastery_name": "Shortsword", "source_level": 3, "grant_key": gk }
            ])
        );
    }

    #[test]
    fn weapon_mastery_fallback_without_grant_keys_is_unchanged() {
        let mut b = base_builder();
        b.weapon_mastery_choices = vec!["Longsword".into()];
        let p = plan(&b, 3, None);
        let wm = p
            .steps
            .iter()
            .find(|s| s.path == "/characters/{id}/weapon-masteries")
            .expect("PUT weapon masteries");
        assert_eq!(
            wm.body["masteries"],
            json!([{ "mastery_name": "Longsword", "source_level": 1 }])
        );
    }
}

#[cfg(test)]
mod edit_plan_tests {
    use super::*;
    use crate::builder::state::{BuilderAsiChoice, BuilderClassEntry, BuilderState};
    use crate::models::character::{Character, DecisionPoint, DecisionPointChoice, DecisionStatus};

    fn entry(class_id: i32, name: &str, level: i32, sub: Option<i32>) -> BuilderClassEntry {
        BuilderClassEntry {
            class_id,
            class_name: name.to_string(),
            source_slug: "XPHB".to_string(),
            level,
            subclass_id: sub,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        }
    }

    /// Builder whose class list is `entries` (primary first), name "Biru E2E".
    fn live(entries: Vec<BuilderClassEntry>) -> BuilderState {
        let mut b = BuilderState {
            multiclass_entries: entries,
            ..BuilderState::default()
        };
        b.name.set_value("Biru E2E");
        b.sync_primary_fields_from_entries();
        b
    }

    /// Baseline mirroring what `hydrate_edit_builder` captures for `b`.
    fn baseline_of(b: &BuilderState) -> EditBaseline {
        let character = Character {
            name: b.name.value().to_string(),
            ..Character::default()
        };
        EditBaseline {
            character_id: uuid::Uuid::nil(),
            character,
            name: b.name.value().to_string(),
            class_id: b.class_id,
            level: b.level,
            subclass_id: b.subclass_id,
            classes: b.multiclass_entries.clone(),
            proficiencies: Vec::new(),
            completed_points: Vec::new(),
            weapon_mastery_choices: b.weapon_mastery_choices.clone(),
            known_spells: b.known_spells.clone(),
        }
    }

    fn wizard_3() -> Vec<BuilderClassEntry> {
        vec![entry(28, "Wizard", 3, Some(133))]
    }

    fn completed_asi(level: i32, class_name: &str) -> DecisionPoint {
        DecisionPoint {
            name: "Ability Score Improvement".into(),
            level,
            choice_type: "asi".into(),
            required_count: 1,
            current_choices: vec![DecisionPointChoice {
                id: "x".into(),
                description: "+2 Intelligence".into(),
            }],
            status: DecisionStatus::Complete,
            grant_key: None,
            class_name: Some(class_name.into()),
            source_slug: Some("XPHB".into()),
            subclass_short_name: None,
            options: None,
        }
    }

    #[test]
    fn level_up_existing_class_3_to_4_emits_one_level_up() {
        let base_b = live(wizard_3());
        let baseline = baseline_of(&base_b);
        let b = live(vec![entry(28, "Wizard", 4, Some(133))]);
        let p = build_edit_plan(&baseline, &b, &[]);
        assert_eq!(p.steps.len(), 1, "{:?}", p.steps);
        assert_eq!(p.steps[0].method, Method::Post);
        assert_eq!(p.steps[0].path, "/characters/{id}/classes/28/level-up");
        assert!(p.steps[0].body["subclass_id"].is_null());
    }

    #[test]
    fn new_multiclass_emits_add_class_then_levelups_with_subclass_at_unlock() {
        let base_b = live(wizard_3());
        let baseline = baseline_of(&base_b);
        let b = live(vec![
            entry(28, "Wizard", 3, Some(133)),
            BuilderClassEntry {
                subclass_unlock_level: 3,
                ..entry(24, "Tactician", 3, Some(113))
            },
        ]);
        let p = build_edit_plan(&baseline, &b, &[]);
        let paths: Vec<(Method, &str)> = p
            .steps
            .iter()
            .map(|s| (s.method, s.path.as_str()))
            .collect();
        assert_eq!(
            paths,
            vec![
                (Method::Post, "/characters/{id}/classes"),
                (Method::Post, "/characters/{id}/classes/24/level-up"),
                (Method::Post, "/characters/{id}/classes/24/level-up"),
            ],
            "{:?}",
            p.steps
        );
        assert_eq!(p.steps[0].body["class_id"], 24);
        assert_eq!(p.steps[0].body["ignore_prerequisites"], false);
        assert!(
            p.steps[1].body["subclass_id"].is_null(),
            "level 2 has no subclass"
        );
        assert_eq!(
            p.steps[2].body["subclass_id"], 113,
            "subclass at unlock level 3"
        );
    }

    #[test]
    fn new_asi_emits_asi_choice_and_baseline_complete_asi_does_not() {
        let base_b = live(vec![entry(28, "Wizard", 4, Some(133))]);
        let mut b = live(vec![entry(28, "Wizard", 4, Some(133))]);
        b.structured_asi_choices.push(BuilderAsiChoice {
            class_id: 28,
            level: 4,
            bumps: [0, 0, 0, 2, 0, 0],
            feat_id: None,
            label: "+2 Intelligence".into(),
        });

        // New pick at L4 with nothing completed in the baseline → asi-choice.
        let p = build_edit_plan(&baseline_of(&base_b), &b, &[]);
        assert_eq!(p.steps.len(), 1, "{:?}", p.steps);
        assert_eq!(p.steps[0].method, Method::Post);
        assert_eq!(p.steps[0].path, "/characters/{id}/asi-choice");
        assert_eq!(p.steps[0].body["bump_int"], 2);
        assert_eq!(p.steps[0].body["class_id"], 28);

        // Same pick, but the baseline already has a completed L4 Wizard ASI.
        let mut baseline = baseline_of(&base_b);
        baseline.completed_points.push(completed_asi(4, "Wizard"));
        let p = build_edit_plan(&baseline, &b, &[]);
        assert!(p.steps.is_empty(), "{:?}", p.steps);
    }

    #[test]
    fn new_expertise_emits_post_proficiency_with_expertise_type() {
        let base_b = live(wizard_3());
        let baseline = baseline_of(&base_b);
        let mut b = live(wizard_3());
        b.grant_choices.insert(
            "class:xphb:wizard:scholar:2:expertise".into(),
            vec!["Investigation".into()],
        );
        let p = build_edit_plan(&baseline, &b, &[]);
        assert_eq!(p.steps.len(), 1, "{:?}", p.steps);
        assert_eq!(p.steps[0].method, Method::Post);
        assert_eq!(p.steps[0].path, "/characters/{id}/proficiencies");
        assert_eq!(p.steps[0].body["category"], "skill");
        assert_eq!(p.steps[0].body["name"], "investigation");
        assert_eq!(p.steps[0].body["proficiency_type"], "expertise");
        assert_eq!(p.steps[0].body["source"], "class");
        assert_eq!(
            p.steps[0].body["grant_key"],
            "class:xphb:wizard:scholar:2:expertise"
        );
    }

    #[test]
    fn name_change_emits_put_character() {
        let base_b = live(wizard_3());
        let baseline = baseline_of(&base_b);
        let mut b = live(wizard_3());
        b.name.set_value("Biru Edited E2E");
        let p = build_edit_plan(&baseline, &b, &[]);
        assert_eq!(p.steps.len(), 1, "{:?}", p.steps);
        assert_eq!(p.steps[0].method, Method::Put);
        assert_eq!(p.steps[0].path, "/characters/{id}");
        assert_eq!(p.steps[0].body["name"], "Biru Edited E2E");
        assert!(
            p.steps[0].body.get("class_id").is_none(),
            "a rename must not touch the classes"
        );
    }

    #[test]
    fn new_language_grant_merges_into_put_languages() {
        let base_b = live(wizard_3());
        let mut baseline = baseline_of(&base_b);
        baseline.character.languages = Some(vec!["Common".into()]);
        let mut b = live(wizard_3());
        b.grant_choices.insert(
            "class:tacticianr20:tactician:polyglot:1:language".into(),
            vec!["Draconic".into(), "Common".into()],
        );
        let p = build_edit_plan(&baseline, &b, &[]);
        assert_eq!(p.steps.len(), 1, "{:?}", p.steps);
        assert_eq!(p.steps[0].method, Method::Put);
        assert_eq!(p.steps[0].body["languages"], json!(["Common", "Draconic"]));
    }

    #[test]
    fn no_change_is_empty_plan() {
        let base_b = live(wizard_3());
        let p = build_edit_plan(&baseline_of(&base_b), &base_b, &[]);
        assert!(p.steps.is_empty());
        assert!(p.skipped.is_empty());
    }

    #[test]
    fn removed_baseline_class_emits_delete_first_and_no_skip() {
        let base_b = live(vec![
            entry(28, "Wizard", 3, Some(133)),
            entry(24, "Tactician", 3, Some(113)),
        ]);
        let baseline = baseline_of(&base_b);
        let b = live(wizard_3());
        let p = build_edit_plan(&baseline, &b, &[]);
        assert_eq!(p.steps.len(), 1, "{:?}", p.steps);
        assert_eq!(p.steps[0].method, Method::Delete);
        assert_eq!(p.steps[0].path, "/characters/{id}/classes/24");
        assert_eq!(p.steps[0].name, "remove class Tactician");
        assert!(p.skipped.is_empty(), "{:?}", p.skipped);
    }

    #[test]
    fn lowering_wizard_5_to_3_emits_level_down_first_and_no_patch() {
        let base_b = live(vec![entry(28, "Wizard", 5, Some(133))]);
        let baseline = baseline_of(&base_b);
        let b = live(vec![entry(28, "Wizard", 3, Some(133))]);
        let p = build_edit_plan(&baseline, &b, &[]);
        assert_eq!(p.steps.len(), 1, "{:?}", p.steps);
        assert_eq!(p.steps[0].method, Method::Post);
        assert_eq!(p.steps[0].path, "/characters/{id}/classes/28/level-down");
        assert_eq!(p.steps[0].body, json!({ "level": 3 }));
        assert!(p.steps.iter().all(|s| s.method != Method::Patch));
    }

    #[test]
    fn removing_tactician_while_lowering_wizard_puts_delete_before_level_down() {
        let base_b = live(vec![
            entry(28, "Wizard", 5, Some(133)),
            entry(24, "Tactician", 2, Some(113)),
        ]);
        let baseline = baseline_of(&base_b);
        let b = live(vec![entry(28, "Wizard", 3, Some(133))]);
        let p = build_edit_plan(&baseline, &b, &[]);
        let paths: Vec<(Method, &str)> = p
            .steps
            .iter()
            .map(|s| (s.method, s.path.as_str()))
            .collect();
        assert_eq!(
            paths,
            vec![
                (Method::Delete, "/characters/{id}/classes/24"),
                (Method::Post, "/characters/{id}/classes/28/level-down"),
            ]
        );
    }

    #[test]
    fn lowering_a_level_while_renaming_sends_the_baseline_hp_first() {
        let base_b = live(vec![entry(28, "Wizard", 5, Some(133))]);
        let mut baseline = baseline_of(&base_b);
        baseline.character.max_hp = 33;
        let mut b = live(vec![entry(28, "Wizard", 3, Some(133))]);
        b.name.set_value("Biru Renamed");

        let p = build_edit_plan(&baseline, &b, &[]);
        let put = p
            .steps
            .iter()
            .position(|s| s.method == Method::Put && s.path == "/characters/{id}")
            .expect("the rename is a PUT");
        let down = p
            .steps
            .iter()
            .position(|s| s.path.ends_with("/level-down"))
            .expect("the level goes down");
        assert!(put < down, "{:?}", p.steps);
        assert_eq!(p.steps[put].body["max_hp"], 33);
        assert_eq!(p.steps[put].body["name"], "Biru Renamed");
    }

    #[test]
    fn lowering_below_unlock_with_subclass_kept_sends_no_patch() {
        // Wizard 3 -> 2 with the same subclass: the backend clears it, so no
        // PATCH must follow the level-down.
        let base_b = live(vec![entry(28, "Wizard", 3, Some(133))]);
        let baseline = baseline_of(&base_b);
        let b = live(vec![entry(28, "Wizard", 2, Some(133))]);
        let p = build_edit_plan(&baseline, &b, &[]);
        assert_eq!(p.steps.len(), 1, "{:?}", p.steps);
        assert_eq!(p.steps[0].path, "/characters/{id}/classes/28/level-down");
    }

    #[test]
    fn subclass_change_after_lowering_above_unlock_is_patched_after_level_down() {
        let base_b = live(vec![entry(28, "Wizard", 5, Some(133))]);
        let baseline = baseline_of(&base_b);
        let b = live(vec![entry(28, "Wizard", 4, Some(134))]);
        let p = build_edit_plan(&baseline, &b, &[]);
        assert_eq!(p.steps.len(), 2, "{:?}", p.steps);
        assert_eq!(p.steps[0].path, "/characters/{id}/classes/28/level-down");
        assert_eq!(p.steps[1].method, Method::Patch);
        assert_eq!(p.steps[1].body["subclass_id"], 134);
        assert_eq!(p.steps[1].body["level"], 4);
    }

    #[test]
    fn edit_plan_never_creates_character() {
        let base_b = live(wizard_3());
        let baseline = baseline_of(&base_b);
        let mut b = live(vec![
            entry(28, "Wizard", 4, Some(133)),
            entry(24, "Tactician", 1, None),
        ]);
        b.name.set_value("Renamed");
        b.known_spells.push(999);
        b.weapon_mastery_choices.push("Dagger".into());
        let p = build_edit_plan(&baseline, &b, &[]);
        assert!(!p.steps.is_empty());
        assert!(p.steps.iter().all(|s| !s.creates_character));
        assert!(
            p.steps
                .iter()
                .all(|s| !(s.method == Method::Post && s.path == "/characters")),
            "{:?}",
            p.steps
        );
    }
}

#[cfg(test)]
mod baseline_gate_tests {
    use super::*;
    use crate::builder::state::BuilderClassEntry;
    use crate::models::character::{CharacterProficiency, DecisionPoint};

    fn base_with(class_id: i32, level: i32) -> EditBaseline {
        EditBaseline {
            character_id: uuid::Uuid::nil(),
            character: crate::models::character::Character::default(),
            name: String::new(),
            class_id: Some(class_id),
            level,
            subclass_id: None,
            classes: vec![BuilderClassEntry {
                class_id,
                class_name: "Wizard".into(),
                source_slug: "XPHB".into(),
                level,
                subclass_id: None,
                subclass_short_name: None,
                subclass_unlock_level: 3,
            }],
            proficiencies: Vec::<CharacterProficiency>::new(),
            completed_points: Vec::<DecisionPoint>::new(),
            weapon_mastery_choices: Vec::new(),
            known_spells: Vec::new(),
        }
    }

    #[test]
    fn baseline_class_level_reads_the_matching_class() {
        let base = base_with(28, 3);
        assert_eq!(baseline_class_level(&base, 28), Some(3));
        assert_eq!(baseline_class_level(&base, 24), None);
    }

    #[test]
    fn past_baseline_level_covers_only_levels_at_or_below_the_baseline() {
        assert!(past_baseline_level(Some(3), 1));
        assert!(past_baseline_level(Some(3), 3));
        assert!(!past_baseline_level(Some(3), 4));
        assert!(!past_baseline_level(None, 1));
    }

    #[test]
    fn recovered_picks_in_state_emit_no_post() {
        use crate::builder::submission::tests_support::*;
        let mut base = base_with(28, 3);
        base.proficiencies = vec![
            prof("skill", "investigation", "expertise", Some("class")),
            prof("skill", "religion", "proficiency", Some("class")),
        ];
        let mut b = BuilderState {
            multiclass_entries: vec![BuilderClassEntry {
                class_id: 28,
                class_name: "Wizard".into(),
                source_slug: "XPHB".into(),
                level: 3,
                subclass_id: None,
                subclass_short_name: None,
                subclass_unlock_level: 3,
            }],
            ..BuilderState::default()
        };
        b.sync_primary_fields_from_entries();
        b.skill_choices = vec!["Investigation".into(), "Religion".into()];
        b.grant_choices.insert(
            "class:xphb:wizard:scholar:2:expertise".into(),
            vec!["Investigation".into()],
        );
        let p = build_edit_plan(&base, &b, &[]);
        assert!(p.steps.is_empty(), "{:?}", p.steps);
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use crate::models::character::CharacterProficiency;
    pub fn prof(
        category: &str,
        name: &str,
        ptype: &str,
        source: Option<&str>,
    ) -> CharacterProficiency {
        CharacterProficiency {
            id: 0,
            character_id: uuid::Uuid::nil(),
            category: category.into(),
            name: name.into(),
            proficiency_type: ptype.into(),
            source: source.map(str::to_string),
        }
    }
}

#[cfg(test)]
mod feat_save_tests {
    use super::*;
    use crate::builder::state::BuilderAsiChoice;
    use serde_json::json;

    fn asi(class_id: i32, level: i32, feat_id: Option<i32>) -> BuilderAsiChoice {
        BuilderAsiChoice {
            class_id,
            level,
            bumps: [0, 0, 0, 0, 0, 1],
            feat_id,
            label: "Skill Expert".into(),
        }
    }

    fn feat_rows(source: FeatSource) -> FeatProficiencies {
        FeatProficiencies {
            source,
            feat_name: "Skill Expert".into(),
            rows: vec![json!({
                "category": "skill", "name": "stealth",
                "proficiency_type": "proficiency", "source": "feat",
                "grant_key": "feat:7:4:skill",
            })],
        }
    }

    #[test]
    fn a_feat_asi_sends_its_bump_then_its_proficiencies() {
        let fp = feat_rows(FeatSource::Asi {
            class_id: 7,
            level: 4,
        });
        let steps = asi_steps(&asi(7, 4, Some(5)), std::slice::from_ref(&fp));
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].path, "/characters/{id}/asi-choice");
        assert_eq!(steps[0].body["feat_id"], 5);
        assert_eq!(steps[0].body["bump_cha"], 1);
        assert_eq!(steps[1].path, "/characters/{id}/proficiencies/batch");
        assert_eq!(steps[1].body, serde_json::Value::Array(fp.rows.clone()));
    }

    #[test]
    fn a_skipped_asi_skips_its_feat_proficiencies_too() {
        let fp = feat_rows(FeatSource::Asi {
            class_id: 7,
            level: 4,
        });
        // A stat choice has no feat, so nothing follows it.
        assert_eq!(
            asi_steps(&asi(7, 4, None), std::slice::from_ref(&fp)).len(),
            1
        );
        // Another level's feat does not belong to this choice.
        assert_eq!(
            asi_steps(&asi(7, 8, Some(5)), std::slice::from_ref(&fp)).len(),
            1
        );
    }

    #[test]
    fn feat_skill_picks_are_not_sent_as_plain_skills() {
        let mut b = BuilderState::default();
        b.grant_choices
            .insert("feat:background:skill".into(), vec!["Stealth".into()]);
        b.grant_choices
            .insert("class:x:skill".into(), vec!["Arcana".into()]);
        let names: Vec<String> = skills_section(&b, &[])
            .into_iter()
            .map(|g| g.skill)
            .collect();
        assert_eq!(names, ["arcana"]);
    }

    fn inputs(origin: [i32; 6], feats: Vec<FeatProficiencies>) -> PlanInputs {
        PlanInputs {
            subclass_unlock_level: 3,
            subclass_id: None,
            equipment_items: Vec::new(),
            gold_gp: 0,
            race_lineage: None,
            background_fixed_skills: Vec::new(),
            additional_classes: Vec::new(),
            origin_feat_bumps: origin,
            feat_proficiencies: feats,
        }
    }

    #[test]
    fn create_sends_the_origin_increase_in_the_scores() {
        let mut b = BuilderState::default();
        b.class_id = Some(7);
        b.abilities = [10, 10, 10, 10, 10, 10];
        let p = build_submission_plan(&b, &inputs([0, 1, 0, 0, 0, 0], Vec::new()));
        assert_eq!(p.steps[0].body["dex"], 11);
        assert_eq!(p.steps[0].body["str"], 10);
    }

    #[test]
    fn an_additional_class_feat_batch_follows_its_own_asi_step() {
        let mut b = BuilderState::default();
        b.class_id = Some(7);
        b.level = 1;
        b.structured_asi_choices = vec![asi(9, 4, Some(5))];
        let inp = PlanInputs {
            additional_classes: vec![MulticlassPlanInput {
                class_id: 9,
                level: 4,
                subclass_unlock_level: 3,
                subclass_id: None,
            }],
            feat_proficiencies: vec![feat_rows(FeatSource::Asi {
                class_id: 9,
                level: 4,
            })],
            ..inputs([0; 6], Vec::new())
        };
        let p = build_submission_plan(&b, &inp);
        let at = p
            .steps
            .iter()
            .position(|s| s.path == "/characters/{id}/asi-choice" && s.body["class_id"] == 9)
            .expect("the additional class's asi step");
        assert_eq!(p.steps[at + 1].path, "/characters/{id}/proficiencies/batch");
    }

    #[test]
    fn edit_sends_a_new_feat_asi_then_its_proficiencies() {
        let baseline = EditBaseline {
            character_id: uuid::Uuid::nil(),
            character: crate::models::character::Character::default(),
            name: "Tester".into(),
            class_id: Some(7),
            level: 4,
            subclass_id: None,
            classes: Vec::new(),
            proficiencies: Vec::new(),
            completed_points: Vec::new(),
            weapon_mastery_choices: Vec::new(),
            known_spells: Vec::new(),
        };
        let mut b = BuilderState::default();
        b.class_id = Some(7);
        b.level = 4;
        b.structured_asi_choices.push(BuilderAsiChoice {
            class_id: 7,
            level: 4,
            bumps: [0; 6],
            feat_id: Some(1),
            label: "Skill Expert".into(),
        });
        let feats = vec![FeatProficiencies {
            source: FeatSource::Asi {
                class_id: 7,
                level: 4,
            },
            feat_name: "Skill Expert".into(),
            rows: vec![json!({"category": "skill", "name": "stealth"})],
        }];
        let p = build_edit_plan(&baseline, &b, &feats);
        let at = p
            .steps
            .iter()
            .position(|s| s.path == "/characters/{id}/asi-choice")
            .expect("the asi step");
        assert_eq!(p.steps[at + 1].path, "/characters/{id}/proficiencies/batch");
    }
}
