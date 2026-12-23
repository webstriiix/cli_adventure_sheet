//! The Species step: the skills and spells that a species or lineage lets the
//! player choose.

use crate::Core;
use crate::models::RaceLineage;
use crate::models::compendium::Race;

pub const WIZARD_CANTRIPS: &[&str] = &[
    "Acid Splash",
    "Chill Touch",
    "Dancing Lights",
    "Fire Bolt",
    "Light",
    "Mage Hand",
    "Mending",
    "Message",
    "Minor Illusion",
    "Poison Spray",
    "Prestidigitation",
    "Ray of Frost",
    "Shocking Grasp",
    "True Strike",
];

/// Detection helper: whether this race needs Keen Senses choice.
pub fn needs_keen_senses(race: &Race) -> bool {
    // Generic parser: any blob with a required pick (count > 0) needs the
    // player to choose. Fixed-only grants do not.
    parse_race_skill_proficiencies(&race.skill_proficiencies).needs_pick()
}

/// One skill choice offered by a race's `skill_proficiencies` blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaceSkillChoice {
    /// How many skills to pick (0 = fixed grant, no pick).
    pub count: usize,
    /// Allowed skills; empty means "any of the 18 standard skills".
    pub from: Vec<String>,
    /// Fixed granted skills (no choice involved).
    pub fixed: Vec<String>,
}

impl RaceSkillChoice {
    /// True when this blob requires the player to make a pick.
    pub fn needs_pick(&self) -> bool {
        self.count > 0
    }
}

/// Parse `race.skill_proficiencies` into a structured choice.
///
/// Known backend shapes (from `GET /races` responses):
/// - `{"any": N}`                          → pick N from all 18 skills
/// - `{"choose": {"from": [...], "count"?: N}}` → pick N (default 1) from list
/// - `{"insight": true, ...}`              → fixed flags, no pick
/// - an array of the above objects         → merged
///
/// Unknown shapes degrade to "no automatic skills" (`count: 0`,
/// `from: []`, `fixed: []`) — never a panic.
pub fn parse_race_skill_proficiencies(v: &Option<serde_json::Value>) -> RaceSkillChoice {
    let Some(v) = v else {
        return RaceSkillChoice {
            count: 0,
            from: Vec::new(),
            fixed: Vec::new(),
        };
    };
    parse_race_skill_value(v)
}

pub fn parse_race_skill_value(v: &serde_json::Value) -> RaceSkillChoice {
    match v {
        serde_json::Value::Array(items) => {
            let mut merged = RaceSkillChoice {
                count: 0,
                from: Vec::new(),
                fixed: Vec::new(),
            };
            for it in items {
                let part = parse_race_skill_value(it);
                merged.count += part.count;
                merged.from.extend(part.from);
                merged.fixed.extend(part.fixed);
            }
            merged
        }
        serde_json::Value::Object(map) => {
            let mut out = RaceSkillChoice {
                count: 0,
                from: Vec::new(),
                fixed: Vec::new(),
            };
            // `{"any": N}` → pick N from all skills
            if let Some(n) = map.get("any").and_then(|x| x.as_u64()) {
                out.count += n as usize;
                return out; // "any" is exclusive of other keys in known data
            }
            // `{"choose": {...}}` → count + from list
            if let Some(serde_json::Value::Object(cm)) = map.get("choose") {
                let count = cm.get("count").and_then(|x| x.as_u64()).unwrap_or(1) as usize;
                let from: Vec<String> = cm
                    .get("from")
                    .and_then(|x| x.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|e| e.as_str())
                            .map(skill_label)
                            .collect()
                    })
                    .unwrap_or_default();
                out.count += count;
                out.from = from;
                // Non-object `choose` — unknown shape; degrades (count/from stay 0/[]).
            }
            // Fixed boolean flags, e.g. `{"insight": true}`
            for (k, val) in map {
                if k == "choose" || k == "any" {
                    continue;
                }
                if val.as_bool() == Some(true) {
                    out.fixed.push(skill_label(k));
                }
            }
            out
        }
        _ => RaceSkillChoice {
            count: 0,
            from: Vec::new(),
            fixed: Vec::new(),
        },
    }
}

pub fn is_ability_code(value: &str) -> bool {
    matches!(value.to_ascii_lowercase().as_str(), "int" | "wis" | "cha")
}

/// Detection helper: whether this lineage needs Spellcasting Ability choice.
/// In 2024 rules (XPHB), all Elven lineages (High Elf, Wood Elf, Drow), Gnome lineages,
/// and Tiefling lineages allow choosing INT, WIS, or CHA as the spellcasting ability.
pub fn needs_spellcasting_ability(lineage: &RaceLineage) -> bool {
    let name = lineage.lineage_name.to_lowercase();
    let ltype = lineage.lineage_type.to_lowercase();
    if ltype.contains("elven")
        || ltype.contains("elf")
        || name.contains("elf")
        || name.contains("tiefling")
        || name.contains("gnome")
    {
        return true;
    }

    if lineage.level_1_benefit.is_some()
        || lineage.level_3_benefit.is_some()
        || lineage.level_5_benefit.is_some()
        || lineage.spell_data.is_some()
    {
        return true;
    }

    fn contains_ability(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::String(text) => is_ability_code(text),
            serde_json::Value::Array(values) => values.iter().any(contains_ability),
            serde_json::Value::Object(values) => values.values().any(contains_ability),
            _ => false,
        }
    }

    lineage.ability_data.as_ref().is_some_and(contains_ability)
}

/// Recursively search for a `choose` string mentioning the `level=0` + `Wizard` filter.
///
/// The XPHB 2024 format nests the filter at `known.1._[0].choose` (nested array),
/// while the legacy format uses `known.1.choose` (plain string). The recursive
/// search handles both without depending on the exact JSON shape.
pub fn has_high_elf_wizard_cantrip_choice(spell: &serde_json::Value) -> bool {
    fn find_choose(value: &serde_json::Value) -> Option<String> {
        match value {
            serde_json::Value::Object(map) => {
                if let Some(choose) = map.get("choose").and_then(|v| v.as_str()) {
                    return Some(choose.to_string());
                }
                map.values().find_map(find_choose)
            }
            serde_json::Value::Array(items) => items.iter().find_map(find_choose),
            _ => None,
        }
    }

    let Some(choose) = find_choose(spell) else {
        return false;
    };
    choose.contains("level=0") && choose.contains("Wizard")
}

/// Detection helper: whether this High Elf lineage needs Wizard Cantrip choice.
pub fn needs_high_elf_cantrip(lineage: &RaceLineage) -> bool {
    let name = lineage.lineage_name.to_lowercase();
    if name.contains("high elf") {
        return true;
    }

    let spell = lineage.spell_data.as_ref();
    spell.is_some_and(has_high_elf_wizard_cantrip_choice)
}

pub fn current_lineage(core: &Core) -> Option<&RaceLineage> {
    core.builder
        .race_lineage_id
        .and_then(|id| core.builder.race_lineages.iter().find(|l| l.id == id))
}

pub fn current_race(core: &Core) -> Option<&Race> {
    core.builder
        .race_id
        .and_then(|id| core.races.iter().find(|r| r.id == id))
}

/// A choice that comes with a lineage.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(clippy::enum_variant_names)]
pub enum LineageChoice {
    PickSpellcastingAbility,
    PickHighElfCantrip,
    PickKeenSenses,
}

/// Returns the active submodal that needs user input, if any
pub fn active_submode(core: &Core) -> Option<LineageChoice> {
    // Get currently selected lineage (if any)
    let lineage_id = core.builder.race_lineage_id?;
    let lineage = core
        .builder
        .race_lineages
        .iter()
        .find(|l| l.id == lineage_id)?;

    // Get current race (if any)
    let race_id = core.builder.race_id?;
    let race = core.races.iter().find(|r| r.id == race_id)?;

    // Check in priority order: spellcasting ability -> cantrip -> keen senses
    if needs_spellcasting_ability(lineage) && core.builder.lineage_spellcasting_ability.is_none() {
        return Some(LineageChoice::PickSpellcastingAbility);
    }

    if needs_high_elf_cantrip(lineage) && core.builder.lineage_chosen_cantrip.is_none() {
        return Some(LineageChoice::PickHighElfCantrip);
    }

    if needs_keen_senses(race) && core.builder.keen_senses_choice.is_none() {
        return Some(LineageChoice::PickKeenSenses);
    }

    None
}

pub fn picker_options(mode: LineageChoice) -> Vec<&'static str> {
    match mode {
        LineageChoice::PickSpellcastingAbility => vec!["int", "wis", "cha"],
        LineageChoice::PickHighElfCantrip => WIZARD_CANTRIPS.to_vec(),
        // Human XPHB "Keen Senses": the backend shape is
        // {"choose": {"from": ["insight","perception","survival"], "count": 1}}.
        // The generic parser reads the same list from race JSON for other
        // species; the picker falls back to this known XPHB set.
        LineageChoice::PickKeenSenses => vec!["insight", "perception", "survival"],
    }
}

pub fn ability_label(ability: &str) -> String {
    match ability.to_ascii_lowercase().as_str() {
        "int" => "Intelligence",
        "wis" => "Wisdom",
        "cha" => "Charisma",
        _ => ability,
    }
    .to_string()
}

pub fn skill_label(skill: &str) -> String {
    let mut chars = skill.chars();
    let first = chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_default();
    format!("{first}{}", chars.collect::<String>())
}

/// List of lineage choices still pending, in `active_submode` order.
pub fn pending_choice_labels(core: &Core) -> Vec<(&'static str, &'static str)> {
    let Some(lineage) = current_lineage(core) else {
        return Vec::new();
    };
    let Some(race) = current_race(core) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if needs_spellcasting_ability(lineage) && core.builder.lineage_spellcasting_ability.is_none() {
        out.push(("Spellcasting Ability", "Choose INT / WIS / CHA"));
    }
    if needs_high_elf_cantrip(lineage) && core.builder.lineage_chosen_cantrip.is_none() {
        out.push(("Wizard Cantrip", "Choose 1 cantrip"));
    }
    if needs_keen_senses(race) && core.builder.keen_senses_choice.is_none() {
        out.push(("Keen Sense", "Choose Insight / Perception / Survival"));
    }
    out
}

pub fn pending_choice_count(core: &Core) -> usize {
    pending_choice_labels(core).len()
}

/// All pending lineage choices, in `pending_choice_labels` order.
pub fn pending_modes(core: &Core) -> Vec<LineageChoice> {
    let Some(lineage) = current_lineage(core) else {
        return Vec::new();
    };
    let Some(race) = current_race(core) else {
        return Vec::new();
    };
    let mut modes = Vec::new();
    if needs_spellcasting_ability(lineage) && core.builder.lineage_spellcasting_ability.is_none() {
        modes.push(LineageChoice::PickSpellcastingAbility);
    }
    if needs_high_elf_cantrip(lineage) && core.builder.lineage_chosen_cantrip.is_none() {
        modes.push(LineageChoice::PickHighElfCantrip);
    }
    if needs_keen_senses(race) && core.builder.keen_senses_choice.is_none() {
        modes.push(LineageChoice::PickKeenSenses);
    }
    modes
}

/// Species that match a search and the XPHB filter.
pub fn filtered_races(core: &Core, query: &str) -> Vec<Race> {
    let query = query.to_lowercase();
    let xphb_only = {
        let slugs_available = core.races.iter().any(|r| !r.source_slug.is_empty());
        slugs_available && core.builder.xphb_filter_on
    };
    core.races
        .iter()
        .filter(|r| {
            let slug_ok = !xphb_only || r.source_slug.eq_ignore_ascii_case("XPHB");
            let name_ok = query.is_empty() || r.name.to_lowercase().contains(&query);
            slug_ok && name_ok
        })
        .cloned()
        .collect()
}

/// Forget the choices that belong to one species or lineage.
pub fn reset_lineage_choices(core: &mut Core) {
    core.builder.lineage_spellcasting_ability = None;
    core.builder.lineage_chosen_cantrip = None;
    core.builder.keen_senses_choice = None;
    core.clear_species_choices();
}

/// Choose a species: clears the legacy subrace / XPHB lineage choices and
/// fetches the species' lineage list from the server. Returns `false`, without
/// a fetch, when it is already chosen.
pub fn select_race(core: &mut Core, race_id: i32) -> bool {
    if core.builder.race_id == Some(race_id) {
        return false;
    }
    core.builder.race_id = Some(race_id);
    core.builder.subrace_id = None;
    core.builder.lineage_id = None;
    core.builder.race_lineage_id = None;
    reset_lineage_choices(core);
    let rt = core.rt.clone();
    match rt.block_on(core.client.get_race_lineages(race_id)) {
        Ok(lineages) => core.builder.race_lineages = lineages,
        Err(e) => {
            tracing::error!("Failed to fetch lineages for race {race_id}: {e}");
            core.builder.race_lineages = Vec::new();
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_any_n_shape() {
        // {"any": 1} — Human XPHB "any skill of your choice"
        let v = serde_json::json!({"any": 1});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert!(c.needs_pick());
        assert_eq!(c.count, 1);
        assert!(c.from.is_empty(), "'any' means all 18 skills, not a subset");
        assert!(c.fixed.is_empty());
    }

    #[test]
    fn parse_any_n_multiple() {
        let v = serde_json::json!({"any": 2});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.count, 2);
        assert!(c.needs_pick());
    }

    #[test]
    fn parse_choose_from_with_count() {
        // {"choose": {"from": ["insight","perception","survival"], "count": 1}}
        let v = serde_json::json!({"choose": {"from": ["insight", "perception", "survival"], "count": 1}});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert!(c.needs_pick());
        assert_eq!(c.count, 1);
        assert_eq!(c.from, vec!["Insight", "Perception", "Survival"]);
        assert!(c.fixed.is_empty());
    }

    #[test]
    fn parse_choose_from_count_defaults_to_one() {
        // count omitted → defaults to 1
        let v = serde_json::json!({"choose": {"from": ["history", "arcana"]}});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.count, 1);
        assert_eq!(c.from, vec!["History", "Arcana"]);
    }

    #[test]
    fn parse_fixed_flags() {
        // {"insight": true} — fixed grant, no pick
        let v = serde_json::json!({"insight": true});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert!(!c.needs_pick());
        assert_eq!(c.count, 0);
        assert_eq!(c.fixed, vec!["Insight"]);
    }

    #[test]
    fn parse_fixed_flags_multiple() {
        let v = serde_json::json!({"insight": true, "survival": true});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.fixed, vec!["Insight", "Survival"]);
        assert!(!c.needs_pick());
    }

    #[test]
    fn parse_null_degrades_to_no_skills() {
        let c = parse_race_skill_proficiencies(&None);
        assert_eq!(c.count, 0);
        assert!(c.from.is_empty());
        assert!(c.fixed.is_empty());
        assert!(!c.needs_pick());
    }

    #[test]
    fn parse_unknown_shape_degrades_gracefully() {
        // Unknown shapes must degrade to "no automatic skills", not panic.
        let v = serde_json::json!({"weird_key": {"nested": [1, 2, 3]}});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.count, 0);
        assert!(c.from.is_empty());
        assert!(c.fixed.is_empty());

        let v2 = serde_json::json!("just a string");
        let c2 = parse_race_skill_proficiencies(&Some(v2));
        assert_eq!(c2.count, 0);
        assert!(c2.from.is_empty());

        let v3 = serde_json::json!(42);
        let c3 = parse_race_skill_proficiencies(&Some(v3));
        assert_eq!(c3.count, 0);
    }

    #[test]
    fn parse_array_merges_parts() {
        // Array of objects merges counts and fixed flags
        let v = serde_json::json!([{"any": 1}, {"insight": true}]);
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.count, 1);
        assert_eq!(c.fixed, vec!["Insight"]);
    }

    #[test]
    fn parse_empty_choose_from_degrades() {
        // choose present but from missing → no options, no pick possible
        let v = serde_json::json!({"choose": {}});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.count, 1); // count default
        assert!(c.from.is_empty());
    }
}
