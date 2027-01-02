//! The Background step: the skills, the origin feat and the ability score
//! increases that a background gives.

use crate::Core;
use crate::builder::class::ALL_SKILLS;
use crate::models::compendium::Background;

/// `grant_key` used by the duplicate-background-skill replacement picker.
pub const BG_SKILL_REPLACEMENT_KEY: &str = "__bg_skill_replacement__";

/// Normalizes a snake_case key to Title Case (e.g. "sleight_of_hand" → "Sleight of hand").
pub fn normalize_key(key: &str) -> String {
    let s = key.replace('_', " ");
    let mut c = s.chars();
    match c.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
    }
}

/// Normalizes a skill name for conflict comparison (case/space/hyphen agnostic).
pub fn normalize_cmp(s: &str) -> String {
    s.to_lowercase().replace([' ', '-', '_'], "_")
}

/// Finds a canonical display name from ALL_SKILLS or falls back to normalize_key.
pub fn canonical(s: &str) -> String {
    let cmp = normalize_cmp(s);
    for &skill in ALL_SKILLS.iter() {
        if normalize_cmp(skill) == cmp {
            return skill.to_string();
        }
    }
    normalize_key(s)
}

/// Extracts readable names from a proficiencies JSON list.
/// Accepts plain strings and `{"name": true}` flag objects.
pub fn format_mechanic_list(values: &Option<Vec<serde_json::Value>>) -> Vec<String> {
    let mut results = Vec::new();
    if let Some(list) = values {
        for val in list {
            match val {
                serde_json::Value::String(s) => results.push(normalize_key(s)),
                serde_json::Value::Object(map) => {
                    for (k, v) in map {
                        if v.as_bool().unwrap_or(false) {
                            results.push(normalize_key(k));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    results
}

/// Detects skill name conflicts between the character's existing skills
/// and the skills granted by a background.
pub fn detect_skill_conflicts(existing_skills: &[String], bg_skills: &[String]) -> Vec<String> {
    let existing_keys: std::collections::HashSet<String> =
        existing_skills.iter().map(|s| normalize_cmp(s)).collect();

    let mut conflicts = Vec::new();
    for bg in bg_skills {
        let key = normalize_cmp(bg);
        if existing_keys.contains(&key)
            && !conflicts.iter().any(|c: &String| normalize_cmp(c) == key)
        {
            conflicts.push(canonical(bg));
        }
    }
    conflicts
}

/// Standard skills already held from sources other than the background:
/// class skill picks, species skill, Keen Senses and feat skill picks.
pub fn non_background_proficient_skills(core: &Core) -> Vec<String> {
    core.builder
        .skill_choices
        .iter()
        .chain(core.builder.race_skill_choice.iter())
        .chain(core.builder.keen_senses_choice.iter())
        .chain(core.builder.feat_skill_choices.iter())
        // Class/subclass grants that give proficiencies (e.g. Tactician
        // Scholar bonus proficiencies). Expertise picks are not counted.
        .chain(
            core.builder
                .grant_choices
                .iter()
                .filter(|(gk, _)| {
                    gk.ends_with(":skill")
                        || gk.ends_with(":skilltool")
                        || gk.as_str() == crate::builder::species_options::SKILL_KEY
                })
                .flat_map(|(_, picks)| picks.iter()),
        )
        .filter_map(|s| crate::builder::submission::canonical_skill(s).map(str::to_string))
        .collect()
}

/// Title-cased standard skill names the selected background grants that the
/// character already has from another source. The background's own skills are
/// never compared against themselves.
pub fn background_skill_conflicts(core: &Core) -> Vec<String> {
    let Some(bg) = current_background(core) else {
        return Vec::new();
    };
    let existing = non_background_proficient_skills(core);
    let mut out: Vec<String> = Vec::new();
    for raw in format_mechanic_list(&bg.skill_proficiencies) {
        let Some(canon) = crate::builder::submission::canonical_skill(&raw) else {
            continue;
        };
        if existing.iter().any(|e| e == canon) {
            let title = ALL_SKILLS
                .iter()
                .find(|s| s.eq_ignore_ascii_case(canon))
                .map(|s| s.to_string())
                .unwrap_or_else(|| canon.to_string());
            if !out.contains(&title) {
                out.push(title);
            }
        }
    }
    out
}

/// Open the replacement picker for `required` duplicate skills. Returns
/// `false` (and leaves the picker closed) when fewer than `required` standard
/// skills remain, so the wizard cannot get stuck on an impossible pick.
pub fn open_bg_skill_replacement_picker(core: &mut Core, required: usize) -> bool {
    let bg_fixed: Vec<String> = current_background(core)
        .map(|bg| format_mechanic_list(&bg.skill_proficiencies))
        .unwrap_or_default();
    let taken: Vec<String> = non_background_proficient_skills(core)
        .into_iter()
        .chain(
            bg_fixed
                .iter()
                .filter_map(|s| crate::builder::submission::canonical_skill(s).map(str::to_string)),
        )
        .collect();
    let options: Vec<String> = ALL_SKILLS
        .iter()
        .filter(|s| !taken.iter().any(|t| t.eq_ignore_ascii_case(s)))
        .map(|s| s.to_string())
        .collect();
    if options.len() < required {
        return false;
    }
    let selected: Vec<String> = core
        .builder
        .background_skill_replacements
        .iter()
        .take(required)
        .cloned()
        .collect();
    let picker = crate::models::grant_picker::GrantPicker {
        grant_key: Some(crate::builder::background::BG_SKILL_REPLACEMENT_KEY.to_string()),
        choice_type: "skill".to_string(),
        title: "Replace duplicate background skill".to_string(),
        required_count: required,
        options,
        selected,
        cursor: 0,
        search: String::new(),
    };
    core.builder.active_grant_picker = Some(picker.with_cursor_on_selection());
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginAsiMode {
    PlusTwoPlusOne { plus_two: usize, plus_one: usize },
    PlusOneAllThree,
}

pub fn compute_origin_ability_bonuses(
    allowed: &[usize],
    mode: OriginAsiMode,
) -> Result<[i32; 6], &'static str> {
    if allowed.iter().any(|&idx| idx >= 6) {
        return Err("ability index out of range");
    }
    let mut bonuses = [0i32; 6];
    match mode {
        OriginAsiMode::PlusOneAllThree => {
            if allowed.len() != 3 {
                return Err("PlusOneAllThree requires exactly 3 allowed abilities");
            }
            for &idx in allowed {
                bonuses[idx] = 1;
            }
        }
        OriginAsiMode::PlusTwoPlusOne { plus_two, plus_one } => {
            if plus_two >= 6 || plus_one >= 6 {
                return Err("ability index out of range");
            }
            if plus_two == plus_one {
                return Err("+2 and +1 must target different abilities");
            }
            if !allowed.contains(&plus_two) || !allowed.contains(&plus_one) {
                return Err("selected ability is not allowed by this background");
            }
            bonuses[plus_two] = 2;
            bonuses[plus_one] = 1;
        }
    }
    Ok(bonuses)
}

pub fn apply_origin_asi_to_builder(
    b: &mut crate::builder::state::BuilderState,
    allowed: &[usize],
    mode: OriginAsiMode,
) -> Result<(), &'static str> {
    b.bg_ability_bonuses = compute_origin_ability_bonuses(allowed, mode)?;
    Ok(())
}

pub const ABILITY_KEYS: [&str; 6] = ["str", "dex", "con", "int", "wis", "cha"];

/// Ability indices (0=STR..5=CHA) a background lets the player pick for its
/// Origin ASI: every name in a `choose.weighted.from` list. Sorted, deduped.
pub fn parse_origin_asi_allowed_abilities(bg: &Background) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let Some(bonuses) = &bg.ability_bonuses else {
        return out;
    };
    for entry in bonuses {
        let from = entry
            .get("choose")
            .and_then(|c| c.get("weighted"))
            .and_then(|w| w.get("from"))
            .and_then(|f| f.as_array());
        let Some(from) = from else { continue };
        for name in from.iter().filter_map(|v| v.as_str()) {
            if let Some(idx) = ABILITY_KEYS
                .iter()
                .position(|k| k.eq_ignore_ascii_case(name))
                && !out.contains(&idx)
            {
                out.push(idx);
            }
        }
    }
    out.sort_unstable();
    out
}

/// Fixed legacy bonuses such as `{"int": 1, "wis": 2}`, summed per ability.
/// `None` when the background has no fixed bonus entries.
pub fn extract_fixed_bg_ability_bonuses(bg: &Background) -> Option<[i32; 6]> {
    let bonuses = bg.ability_bonuses.as_ref()?;
    let mut out = [0i32; 6];
    let mut found = false;
    for entry in bonuses {
        let Some(map) = entry.as_object() else {
            continue;
        };
        for (key, val) in map {
            if key == "choose" {
                continue;
            }
            if let (Some(idx), Some(n)) = (ABILITY_KEYS.iter().position(|a| a == key), val.as_i64())
            {
                out[idx] += n as i32;
                found = true;
            }
        }
    }
    found.then_some(out)
}

/// The background record for the builder's current `bg_id`, if loaded.
pub fn current_background(core: &Core) -> Option<Background> {
    let id = core.builder.bg_id?;
    core.backgrounds.iter().find(|b| b.id == id).cloned()
}

/// Ability indices allowed for the current background's Origin ASI.
pub fn current_allowed_abilities(core: &Core) -> Vec<usize> {
    current_background(core)
        .map(|bg| parse_origin_asi_allowed_abilities(&bg))
        .unwrap_or_default()
}

/// Sync the builder to a newly highlighted background. No-op when the id is
/// unchanged so that choices made for the same background are kept.
pub fn on_background_selected(core: &mut Core, new_bg_id: i32) {
    if core.builder.bg_id == Some(new_bg_id) {
        return;
    }
    let bg = core.backgrounds.iter().find(|b| b.id == new_bg_id).cloned();
    core.builder.bg_id = Some(new_bg_id);
    core.builder.bg_ability_bonuses = bg
        .as_ref()
        .and_then(extract_fixed_bg_ability_bonuses)
        .unwrap_or([0; 6]);
    core.builder.background_skill_replacements.clear();
    let new_feat = bg.and_then(|b| b.granted_feat_id);
    if new_feat != core.builder.background_feat_id {
        // The old feat's picks belong to the old feat.
        core.builder
            .grant_choices
            .retain(|key, _| !key.starts_with("feat:background:"));
    }
    core.builder.background_feat_id = new_feat;
    core.prune_feat_choices();
}
