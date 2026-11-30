use serde::{Deserialize, Serialize};

use super::error::JsonValue;
use chrono::{DateTime, Utc};
use uuid::Uuid;

// ── Class ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Class {
    pub id: i32,
    pub name: String,
    pub source_slug: String,
    pub hit_die: i32,
    pub proficiency_saves: Option<Vec<String>>,
    pub spellcasting_ability: Option<String>,
    pub caster_progression: Option<String>,
    pub weapon_proficiencies: Option<Vec<String>>,
    pub armor_proficiencies: Option<Vec<String>>,
    /// Tool proficiencies: array of strings, possibly with `{@item Name|SRC}`
    /// 5e-tools markup, or free text like "any two tools of your choice".
    #[serde(default)]
    pub tool_proficiencies: Option<JsonValue>,
    pub skill_choices: JsonValue,
    pub starting_equipment: JsonValue,
    pub multiclass_requirements: Option<JsonValue>,
    pub class_table: Option<Vec<JsonValue>>,
    /// 2D array of spell slots: spell_slots[character_level - 1][spell_level_index] = max slots.
    #[serde(default)]
    pub spell_slots: Option<Vec<Vec<i32>>>,
    /// Always-prepared/known/innate spells granted by class features.
    pub additional_spells: Option<JsonValue>,
    pub subclass_title: Option<String>,
    pub edition: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassFeature {
    pub id: i32,
    pub name: String,
    pub source_slug: String,
    pub class_name: String,
    pub level: i32,
    pub entries: Option<Vec<JsonValue>>,
    pub is_subclass_gate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subclass {
    pub id: i32,
    pub name: String,
    pub short_name: String,
    pub source_slug: String,
    pub class_name: String,
    pub class_source: String,
    pub unlock_level: i32,
    pub fluff_text: Option<String>,
    pub fluff_image_url: Option<String>,
    /// Always-prepared/known/innate spells granted by this subclass (oath/domain/circle spells).
    #[serde(default)]
    pub additional_spells: Option<JsonValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubclassFeature {
    pub id: i32,
    pub name: String,
    pub source_slug: String,
    pub subclass_short_name: String,
    pub subclass_source: String,
    pub class_name: String,
    pub level: i32,
    pub header: Option<crate::models::error::JsonValue>,
    pub entries: Option<Vec<crate::models::error::JsonValue>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubclassWithFeatures {
    pub subclass: Subclass,
    pub features: Vec<SubclassFeature>,
}

impl SubclassFeature {
    /// Convert to `ClassFeature`, combining `header` and `entries` so that
    /// description_text() works correctly in the Ctrl+K detail modal.
    #[allow(dead_code)] // kept for future sheet integration
    pub fn to_class_feature(&self) -> ClassFeature {
        ClassFeature {
            id: self.id,
            name: self.name.clone(),
            source_slug: self.source_slug.clone(),
            class_name: self.class_name.clone(),
            level: self.level,
            entries: {
                let mut combined = self.entries.clone().unwrap_or_default();
                if let Some(hdr) = &self.header {
                    combined.insert(0, hdr.clone());
                }
                Some(combined)
            },
            is_subclass_gate: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassDetailResponse {
    pub class: Class,
    pub features: Vec<ClassFeature>,
    pub subclasses: Vec<SubclassWithFeatures>,
}

// ── Race ──

/// Maps a race/background/spell source_id to a short human-readable label.
/// source_id=1 → PHB (2014), source_id=2 → XPHB (2024), etc.
pub fn source_id_label(source_id: i32) -> &'static str {
    match source_id {
        // ── Core rulebooks ──
        1 => "PHB",  // Player's Handbook 2014
        2 => "XPHB", // Player's Handbook 2024
        7 => "XPHB", // PHB 2024 (backgrounds use this id)
        28 => "PHB", // PHB 2014 backgrounds
        // ── Major supplements ──
        9 => "AAG",     // Astral Adventurer's Guide
        11 => "AKR",    // Amonkhet Reborn
        13 => "SOM",    // Shadows over Innistrad
        14 => "ERLW",   // Eberron: Rising from the Last War
        18 => "GGR",    // Guildmasters' Guide to Ravnica
        19 => "MOT",    // Mythic Odysseys of Theros
        21 => "ERLW",   // Eberron (extra backgrounds)
        26 => "IXALAN", // Rivals of Ixalan
        27 => "COS",    // Curse of Strahd
        45 => "WBtW",   // The Wild Beyond the Witchlight
        85 => "DSotDQ", // Dragonlance: Shadow of the Dragon Queen
        91 => "DSotDQ",
        118 => "EGW", // Explorer's Guide to Wildemount
        124 => "SCC", // Strixhaven: Curriculum of Chaos
        152 => "AI",  // Acquisitions Incorporated
        172 => "AI",
        196 => "SCAG",  // Sword Coast Adventurer's Guide
        259 => "ToA",   // Tomb of Annihilation
        267 => "BGDIA", // Baldur's Gate: Descent into Avernus
        280 => "CotN",  // Confrontation at Ogre Bridge (AL)
        282 => "CotN",
        287 => "CotN",
        292 => "CotN",
        311 => "GoS",   // Ghosts of Saltmarsh
        316 => "MPP",   // Morte's Planar Parade
        318 => "BGG",   // Bigby Presents: Glory of the Giants
        386 => "BMT",   // Book of Many Things
        703 => "MM",    // Monster Manual
        1198 => "MPMM", // Mordenkainen Presents: Monsters of the Multiverse
        1199 => "MPMM",
        1202 => "GGR",
        1204 => "PSK", // Plane Shift: Kaladesh
        1205 => "PSZ", // Plane Shift: Zendikar
        1207 => "ERLW",
        1208 => "EGW",
        1209 => "MOT",
        1210 => "TCE", // Tasha's Cauldron of Everything
        1214 => "FTD", // Fizban's Treasury of Dragons
        1215 => "SCC",
        1217 => "EEPC", // Elemental Evil Player's Companion
        1222 => "PLANESCAPE",
        1223 => "MPP",
        1226 => "BMT",
        1238 => "PSX", // Plane Shift: Ixalan
        1241 => "PSI", // Plane Shift: Innistrad
        1248 => "UA",  // Unearthed Arcana
        1261 => "BGDIA",
        1266 => "TDCSR", // Tal'Dorei Campaign Setting Reborn
        1281 => "PSI",
        1282 => "PSX",
        1287 => "IDRotF", // Icewind Dale: Rime of the Frostmaiden
        1303 => "SatO",   // Sigil and the Outlands
        1314 => "ToFW",   // Turn of Fortune's Wheel
        1320 => "AAG",
        1340 => "BAM", // Boo's Astral Menagerie
        1348 => "LoX", // Light of Xaryxis
        6715 => "Homebrew",
        _ => "Other",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Race {
    pub id: i32,
    pub name: String,
    pub source_id: i32,
    pub size: Vec<String>,
    pub speed: JsonValue,
    pub ability_bonuses: Vec<JsonValue>,
    pub age_description: Option<String>,
    pub alignment_description: Option<String>,
    pub skill_proficiencies: Option<JsonValue>,
    pub language_proficiencies: Option<Vec<JsonValue>>,
    pub trait_tags: Vec<String>,
    pub entries: Option<Vec<JsonValue>>,
    /// True if this race grants a free Origin feat at character creation (e.g. Human XPHB).
    #[serde(default)]
    pub grants_bonus_feat: bool,
}

// ── Background ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Background {
    pub id: i32,
    pub name: String,
    pub source_id: i32,
    pub skill_proficiencies: Option<Vec<JsonValue>>,
    pub tool_proficiencies: Option<Vec<JsonValue>>,
    pub language_count: Option<i32>,
    /// Language proficiencies from the backend: `[{"anyStandard": N}]`,
    /// fixed flags like `{"common": true}`, or other shapes.
    #[serde(default)]
    pub language_proficiencies: Option<JsonValue>,
    pub starting_equipment: Option<JsonValue>,
    pub entries: Option<Vec<JsonValue>>,
    /// True if this background grants a fixed bonus feat at character creation (all XPHB backgrounds).
    #[serde(default)]
    pub grants_bonus_feat: bool,
    /// Optional explicit feat ID granted by this background (e.g. Sage -> Magic Initiate Wizard).
    #[serde(default)]
    pub granted_feat_id: Option<i32>,
    #[serde(default)]
    pub ability_bonuses: Option<Vec<JsonValue>>,
    /// URL for the background image (e.g. "backgrounds/XPHB/Sage.webp")
    #[serde(default)]
    pub image_url: Option<String>,
    /// Narrative fluff text for the hero lore card
    #[serde(default)]
    pub fluff_text: Option<String>,
}

// ── Spell ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Spell {
    pub id: i32,
    pub name: String,
    pub source_id: i32,
    pub level: i32,
    pub school: String,
    pub casting_time: Option<Vec<JsonValue>>,
    pub range: Option<JsonValue>,
    pub components: Option<JsonValue>,
    pub duration: Option<Vec<JsonValue>>,
    pub entries: Option<Vec<JsonValue>>,
    pub entries_higher_lvl: Option<JsonValue>,
    pub ritual: Option<bool>,
    pub concentration: Option<bool>,
    /// List of classes that can cast this spell (e.g. [{"name": "Paladin", ...}])
    pub classes: Option<Vec<JsonValue>>,
}

// ── Feat ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Feat {
    pub id: i32,
    pub name: String,
    pub source_id: i32,
    #[serde(default)]
    pub source_slug: Option<String>,
    pub prerequisite: Option<JsonValue>,
    pub ability: Option<JsonValue>,
    pub entries: JsonValue,
    pub has_uses: bool,
}

// ── Item ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: i32,
    pub name: String,
    pub source_id: i32,
    #[serde(rename = "type")]
    pub item_type: Option<String>,
    pub rarity: Option<String>,
    pub weight: Option<String>,
    pub value_cp: Option<i32>,
    pub damage: Option<JsonValue>,
    pub armor_class: Option<JsonValue>,
    pub properties: Option<Vec<String>>,
    pub requires_attune: Option<bool>,
    pub mastery: Option<Vec<String>>,
    pub entries: Option<JsonValue>,
    pub is_magic: Option<bool>,
}

// ── Class Resources ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubclassChoice {
    pub subclass_feature_id: i32,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubclassOption {
    pub gate_feature_id: i32,
    pub gate_feature_name: String,
    pub choices: Vec<SubclassChoice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassResourceResponse {
    pub class_name: String,
    pub source: String,
    pub level: i32,
    pub lay_on_hands_pool: Option<i32>,
    pub channel_divinity_uses: Option<i32>,
    pub subclass_options: Option<Vec<SubclassOption>>,
}

// ── Class display helpers ────────────────────────────────────────────────────

const _KNOWN_SKILLS: &[&str] = &[
    "Acrobatics",
    "Animal Handling",
    "Arcana",
    "Athletics",
    "Deception",
    "History",
    "Insight",
    "Intimidation",
    "Investigation",
    "Medicine",
    "Nature",
    "Perception",
    "Performance",
    "Persuasion",
    "Religion",
    "Sleight of Hand",
    "Stealth",
    "Survival",
];

impl Class {
    /// Parses `skill_choices` (5e-tools JSON) into a human-readable summary.
    /// Supports both 2014 (PHB) and 2024 (XPHB) schema variations.
    /// Example output: "Choose 2 from: Arcana, History, ..."
    #[allow(dead_code)] // kept for future tooling
    pub fn skill_choices_summary(&self) -> String {
        let arr = match self.skill_choices.as_array() {
            Some(a) if !a.is_empty() => a,
            _ => return String::new(),
        };
        let mut parts: Vec<String> = Vec::new();
        for entry in arr {
            let choose_count = if let Some(n) = entry.get("choose").and_then(|v| v.as_i64()) {
                n as usize
            } else if let Some(choose_obj) = entry.get("choose").and_then(|v| v.as_object()) {
                choose_obj
                    .get("count")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as usize
            } else if let Some(n) = entry.get("count").and_then(|v| v.as_i64()) {
                n as usize
            } else {
                0
            };

            if choose_count > 0 {
                let from_array = entry.get("from").and_then(|v| v.as_array()).or_else(|| {
                    entry
                        .get("choose")
                        .and_then(|v| v.as_object())
                        .and_then(|obj| obj.get("from"))
                        .and_then(|v| v.as_array())
                });

                let from_labels: Vec<String> = from_array
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| {
                                v.as_str()
                                    .or_else(|| v.get("name").and_then(|n| n.as_str()))
                                    .map(|s| {
                                        s.split_whitespace()
                                            .map(|w| {
                                                let mut c = w.chars();
                                                match c.next() {
                                                    None => String::new(),
                                                    Some(f) => {
                                                        f.to_uppercase().collect::<String>()
                                                            + c.as_str()
                                                    }
                                                }
                                            })
                                            .collect::<Vec<_>>()
                                            .join(" ")
                                    })
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                if from_labels.is_empty() {
                    parts.push(format!("Choose {}", choose_count));
                } else {
                    parts.push(format!(
                        "Choose {} from: {}",
                        choose_count,
                        from_labels.join(", ")
                    ));
                }
            }
        }
        parts.join("; ")
    }

    /// Formats `starting_equipment` JSON into a compact summary line.
    #[allow(dead_code)] // kept for future tooling
    pub fn starting_equipment_summary(&self) -> String {
        let val = &self.starting_equipment;

        // 5e-tools "defaultData" wrapper
        let data = val.get("defaultData").or_else(|| {
            // Also try direct array
            if val.is_array() { Some(val) } else { None }
        });

        let arr = match data.and_then(|v| v.as_array()) {
            Some(a) if !a.is_empty() => a,
            _ => return String::new(),
        };

        let mut items: Vec<String> = Vec::new();
        for entry in arr {
            if let Some(item_val) = entry.get("item") {
                let name = item_val
                    .as_str()
                    .unwrap_or("")
                    .split('|')
                    .next()
                    .unwrap_or("")
                    .trim();
                let qty = entry.get("quantity").and_then(|v| v.as_i64()).unwrap_or(1);
                if !name.is_empty() {
                    if qty > 1 {
                        items.push(format!("{} ×{}", name, qty));
                    } else {
                        items.push(name.to_string());
                    }
                }
            }
        }
        if items.is_empty() {
            String::new()
        } else {
            items.join(", ")
        }
    }
}

// ── Feature interpretation helpers ───────────────────────────────────────────

impl ClassFeature {
    /// Returns `true` if `current_level` meets or exceeds this feature's required level.
    #[allow(dead_code)] // kept for future sheet feature rendering
    pub fn is_unlocked(&self, current_level: i32) -> bool {
        current_level >= self.level
    }

    /// Render all entries into a flat plain-text description suitable for the
    /// Ctrl+K detail modal.
    #[allow(dead_code)] // kept for future sheet feature rendering
    pub fn description_text(&self) -> String {
        match &self.entries {
            Some(arr) => json_array_to_text(arr),
            None => String::new(),
        }
    }

    /// How many interactive choice slots this feature exposes at character creation.
    /// Returns 0 for static features that need no player input.
    #[allow(dead_code)] // kept for future sheet feature rendering
    pub fn slot_count(&self) -> usize {
        match self.interpret() {
            crate::models::features::Feature::WeaponMastery { choose } => choose as usize,
            crate::models::features::Feature::Asi { .. } => 0, // handled by abilities step
            crate::models::features::Feature::SkillChoice { choose } => choose as usize,
            crate::models::features::Feature::GrantsOriginFeat { choose } => choose as usize,
            crate::models::features::Feature::Choice { choose, .. } => choose as usize,
            crate::models::features::Feature::Spells { choose, .. } => choose as usize,
            _ => 0,
        }
    }

    /// A short label for what kind of thing gets picked in each slot.
    /// Used as the modal title prefix.
    #[allow(dead_code)] // kept for future sheet feature rendering
    pub fn choice_kind(&self) -> &'static str {
        match self.interpret() {
            crate::models::features::Feature::WeaponMastery { .. } => "Weapon Mastery",
            crate::models::features::Feature::SkillChoice { .. } => "Skill",
            crate::models::features::Feature::GrantsOriginFeat { .. } => "Origin Feat",
            crate::models::features::Feature::Choice { .. } => "Choice",
            crate::models::features::Feature::Spells { .. } => "Spell",
            _ => "Option",
        }
    }
}

impl Feat {
    /// Extracts the minimum level a feat requires from the JSON prerequisite column.
    /// If there is no level requirement, the default is Level 1.
    pub fn min_level(&self) -> i32 {
        if let Some(reqs) = &self.prerequisite {
            if let Some(arr) = reqs.as_array() {
                for req in arr {
                    // Check the 2024 schema (directly "level": 4) inside an object array
                    if let Some(lvl) = req.get("level").and_then(|v| v.as_i64()) {
                        return lvl as i32;
                    }
                    // Check the nested schema {"level": {"level": 19}}
                    if let Some(obj) = req.get("level").and_then(|v| v.as_object())
                        && let Some(lvl) = obj.get("level").and_then(|v| v.as_i64())
                    {
                        return lvl as i32;
                    }
                }
            } else if let Some(obj) = reqs.as_object() {
                if let Some(lvl) = obj.get("level").and_then(|v| v.as_i64()) {
                    return lvl as i32;
                }
                if let Some(inner) = obj.get("level").and_then(|v| v.as_object())
                    && let Some(lvl) = inner.get("level").and_then(|v| v.as_i64())
                {
                    return lvl as i32;
                }
            }
        }
        1 // Default: Origin feat (can be taken at any time)
    }

    pub fn source_slug_str(&self) -> &str {
        if let Some(ref slug) = self.source_slug
            && !slug.is_empty()
        {
            return slug.as_str();
        }
        source_id_label(self.source_id)
    }

    /// Interpret this feat's description text into a structured [`Feature`].
    ///
    /// Extracts plain strings from the `entries` JSON array, concatenates them,
    /// and delegates to the interpreter heuristics.
    pub fn interpret(&self) -> crate::models::features::Feature {
        let text = json_entries_to_text(&self.entries);
        crate::models::features::interpret_feature(&text)
    }
}

impl ClassFeature {
    /// Interpret this class feature's description text into a structured [`Feature`].
    pub fn interpret(&self) -> crate::models::features::Feature {
        let body = match &self.entries {
            Some(arr) => json_array_to_text(arr),
            None => String::new(),
        };
        // Prepend name so the interpreter sees "Weapon Mastery. Your training..."
        // This ensures features named "Weapon Mastery" are detected even if the text varies.
        let combined = format!("{}. {}", self.name, body);
        crate::models::features::interpret_feature(&combined)
    }
}

/// Flatten a `serde_json::Value` (expected to be an array) into a single text blob.
fn json_entries_to_text(val: &JsonValue) -> String {
    match val.as_array() {
        Some(arr) => json_array_to_text(arr),
        None => val.as_str().unwrap_or("").to_string(),
    }
}

/// Recursively pull readable strings out of a JSON array (5e-tools schema).
pub fn json_array_to_text(arr: &[JsonValue]) -> String {
    let mut parts = Vec::new();
    for entry in arr {
        collect_text(entry, &mut parts);
    }
    parts.join(" ")
}

fn collect_text(val: &JsonValue, out: &mut Vec<String>) {
    use crate::utils::clean_5etools_markup;
    match val {
        JsonValue::String(s) => {
            let cleaned = clean_5etools_markup(s);
            if !cleaned.is_empty() {
                out.push(cleaned);
            }
        }
        JsonValue::Object(o) => {
            // Try "entries" sub-array, then "name" string
            if let Some(arr) = o.get("entries").and_then(|v| v.as_array()) {
                for e in arr {
                    collect_text(e, out);
                }
            }
            if let Some(arr) = o.get("items").and_then(|v| v.as_array()) {
                for e in arr {
                    collect_text(e, out);
                }
            }
            if let Some(s) = o.get("name").and_then(|v| v.as_str()) {
                let cleaned = clean_5etools_markup(s);
                if !cleaned.is_empty() {
                    out.push(cleaned);
                }
            }
        }
        JsonValue::Array(arr) => {
            for e in arr {
                collect_text(e, out);
            }
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Subrace {
    pub id: i32,
    pub name: String,
    pub source_id: i32,
    pub race_id: i32,
    pub speed: Option<JsonValue>,
    pub ability_bonuses: Option<JsonValue>,
    pub entries: Option<JsonValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaceLineage {
    pub id: i32,
    pub race_id: i32,
    pub source_id: i32,
    pub lineage_name: String,
    pub lineage_type: String,
    pub description: Option<String>,
    pub level_1_benefit: Option<String>,
    pub level_3_benefit: Option<String>,
    pub level_5_benefit: Option<String>,
    pub spell_data: Option<JsonValue>,
    pub ability_data: Option<JsonValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterRaceLineage {
    pub id: i32,
    pub character_id: Uuid,
    pub race_lineage_id: i32,
    pub selected_at: DateTime<Utc>,
}

/// Response of `GET /characters/{id}/race-lineage`.
///
/// Joins the character's chosen lineage with the static lineage definition, so
/// it carries both the selection (`race_lineage_id`, `spellcasting_ability`) and
/// the lineage content (benefits, innate spell data).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterRaceLineageResponse {
    pub id: i32,
    pub character_id: Uuid,
    pub race_lineage_id: i32,
    pub lineage_name: String,
    pub lineage_type: String,
    pub spellcasting_ability: Option<String>,
    pub level_1_benefit: Option<String>,
    pub level_3_benefit: Option<String>,
    pub level_5_benefit: Option<String>,
    pub spell_data: Option<JsonValue>,
    pub ability_data: Option<JsonValue>,
    pub selected_at: DateTime<Utc>,
}

// ── Unit Tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_feat_min_level_default_origin() {
        let feat: Feat = serde_json::from_value(json!({
            "id": 1,
            "name": "Alert",
            "source_id": 2,
            "prerequisite": null,
            "ability": null,
            "entries": [],
            "has_uses": false
        }))
        .unwrap();
        assert_eq!(feat.min_level(), 1);
        assert_eq!(feat.source_slug_str(), "XPHB");
    }

    #[test]
    fn test_feat_min_level_direct_level_4() {
        let feat: Feat = serde_json::from_value(json!({
            "id": 2,
            "name": "Actor",
            "source_id": 1,
            "source_slug": "phb",
            "prerequisite": [{"level": 4}],
            "ability": null,
            "entries": [],
            "has_uses": false
        }))
        .unwrap();
        assert_eq!(feat.min_level(), 4);
        assert_eq!(feat.source_slug_str(), "phb");
    }

    #[test]
    fn test_feat_min_level_nested_epic_boon() {
        let feat: Feat = serde_json::from_value(json!({
            "id": 3,
            "name": "Boon of Combat Prowess",
            "source_id": 2,
            "source_slug": "xphb",
            "prerequisite": [{"level": {"level": 19}}],
            "ability": null,
            "entries": [],
            "has_uses": false
        }))
        .unwrap();
        assert_eq!(feat.min_level(), 19);
        assert_eq!(feat.source_slug_str(), "xphb");
    }
}

// ── Proficiency parsers (Class tools, Background languages) ───────────────────
//
// These live in the model layer so both the builder panes and the Languages
// step read the SAME interpretation of the backend data.

/// Render a single tool-proficiency entry as readable text.
///
/// - String with 5e-tools markup `"{@item Thieves' Tools|XPHB}"` → `"Thieves' Tools"`.
/// - Plain free text like `"any two tools of your choice"` → unchanged.
/// - Unknown shapes → the raw debug text (never panics).
pub fn format_tool_proficiency(entry: &JsonValue) -> String {
    match entry {
        JsonValue::String(s) => strip_item_markup(s),
        JsonValue::Object(map) => map
            .keys()
            .map(|k| strip_item_markup(k))
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_string(),
    }
}

/// Strip `{@item Name|SOURCE}` / `{@tag text|src}` markup down to the display
/// name. Uses the shared 5e-tools cleaner, then trims.
pub fn strip_item_markup(s: &str) -> String {
    crate::utils::clean_5etools_markup(s).trim().to_string()
}

/// Parse a Class `tool_proficiencies` blob into display strings.
pub fn parse_class_tool_proficiencies(v: &Option<JsonValue>) -> Vec<String> {
    match v {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(JsonValue::Array(items)) => items
            .iter()
            .map(format_tool_proficiency)
            .filter(|s| !s.is_empty())
            .collect(),
        Some(other) => {
            let one = format_tool_proficiency(other);
            if one.is_empty() {
                Vec::new()
            } else {
                vec![one]
            }
        }
    }
}

/// Parse a `tool_proficiencies` value that is already an array of items
/// (the Background model stores `Option<Vec<JsonValue>>`).
pub fn parse_tool_proficiency_list(v: &Option<Vec<JsonValue>>) -> Vec<String> {
    match v {
        None => Vec::new(),
        Some(items) => items
            .iter()
            .map(format_tool_proficiency)
            .filter(|s| !s.is_empty())
            .collect(),
    }
}

/// One parsed language-proficiency block.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LanguageProficiencies {
    /// How many languages the player may choose (from the player's choice).
    pub any_standard: usize,
    /// Fixed languages granted outright, display-cased.
    pub fixed: Vec<String>,
    /// Anything we could not classify, rendered as readable text.
    pub other: Vec<String>,
}

impl LanguageProficiencies {
    /// Total count of languages the player can choose.
    pub fn choice_count(&self) -> usize {
        self.any_standard
    }

    /// True when this block carries no usable information at all.
    pub fn is_empty(&self) -> bool {
        self.any_standard == 0 && self.fixed.is_empty() && self.other.is_empty()
    }
}

/// Parse a language-proficiencies blob.
///
/// Known shape: `[{"anyStandard": N}]` → N player-chosen languages.
/// Fixed flags like `{"common": true}` → fixed grant.
/// Anything else degrades to `other` (readable text) — never panics.
pub fn parse_language_proficiencies(v: &Option<JsonValue>) -> LanguageProficiencies {
    let mut out = LanguageProficiencies::default();
    match v {
        None | Some(JsonValue::Null) => {}
        Some(JsonValue::Array(items)) => {
            for item in items {
                absorb_language_entry(item, &mut out);
            }
        }
        Some(other) => absorb_language_entry(other, &mut out),
    }
    out
}

fn absorb_language_entry(v: &JsonValue, out: &mut LanguageProficiencies) {
    match v {
        JsonValue::Object(map) => {
            let mut consumed = false;
            if let Some(n) = map.get("anyStandard").and_then(|x| x.as_u64()) {
                out.any_standard += n as usize;
                consumed = true;
            }
            for (k, val) in map {
                if k == "anyStandard" {
                    continue;
                }
                if val.as_bool() == Some(true) {
                    out.fixed.push(title_case_word(k));
                    consumed = true;
                }
            }
            if !consumed {
                out.other.push(v.to_string());
            }
        }
        JsonValue::String(s) => {
            let s = strip_item_markup(s);
            if !s.is_empty() {
                out.other.push(s);
            }
        }
        other => {
            let s = other.to_string();
            if s != "null" {
                out.other.push(s);
            }
        }
    }
}

fn title_case_word(s: &str) -> String {
    let spaced = s.replace('_', " ");
    let mut chars = spaced.chars();
    match chars.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

#[cfg(test)]
mod proficiency_parser_tests {
    use super::*;

    // ── tools ────────────────────────────────────────────────────────────────

    #[test]
    fn tool_markup_is_stripped() {
        let v = serde_json::json!(["{@item Thieves' Tools|XPHB}", "{@item Smith's Tools|PHB}"]);
        let out = parse_class_tool_proficiencies(&Some(v));
        assert_eq!(out, vec!["Thieves' Tools", "Smith's Tools"]);
    }

    #[test]
    fn tool_free_text_is_kept() {
        let v = serde_json::json!(["any two tools of your choice"]);
        let out = parse_class_tool_proficiencies(&Some(v));
        assert_eq!(out, vec!["any two tools of your choice"]);
    }

    #[test]
    fn tool_absent_is_empty() {
        assert!(parse_class_tool_proficiencies(&None).is_empty());
        assert!(parse_class_tool_proficiencies(&Some(serde_json::json!(null))).is_empty());
    }

    #[test]
    fn tool_unknown_shape_does_not_panic() {
        let v = serde_json::json!(42);
        let _ = parse_class_tool_proficiencies(&Some(v));
        let v2 = serde_json::json!({"weird": [1, 2]});
        let _ = parse_class_tool_proficiencies(&Some(v2));
    }

    // ── languages ────────────────────────────────────────────────────────────

    #[test]
    fn language_any_standard_count() {
        let v = serde_json::json!([{"anyStandard": 2}]);
        let p = parse_language_proficiencies(&Some(v));
        assert_eq!(p.any_standard, 2);
        assert_eq!(p.choice_count(), 2);
        assert!(p.fixed.is_empty());
        assert!(p.other.is_empty());
    }

    #[test]
    fn language_any_standard_sums_across_array() {
        let v = serde_json::json!([{"anyStandard": 1}, {"anyStandard": 1}]);
        let p = parse_language_proficiencies(&Some(v));
        assert_eq!(p.any_standard, 2);
    }

    #[test]
    fn language_fixed_flags() {
        let v = serde_json::json!([{"common": true}]);
        let p = parse_language_proficiencies(&Some(v));
        assert_eq!(p.fixed, vec!["Common"]);
        assert_eq!(p.any_standard, 0);
    }

    #[test]
    fn language_mixed_fixed_and_choice() {
        let v = serde_json::json!([{"common": true, "anyStandard": 1}]);
        let p = parse_language_proficiencies(&Some(v));
        assert_eq!(p.any_standard, 1);
        assert_eq!(p.fixed, vec!["Common"]);
    }

    #[test]
    fn language_absent_is_empty() {
        let p = parse_language_proficiencies(&None);
        assert!(p.is_empty());
        assert_eq!(p.choice_count(), 0);
    }

    #[test]
    fn language_unknown_shape_degrades_to_other() {
        let v = serde_json::json!([{"weirdKey": ["a", "b"]}]);
        let p = parse_language_proficiencies(&Some(v));
        assert_eq!(p.any_standard, 0);
        assert!(!p.other.is_empty(), "unknown shape must surface as text");
    }

    #[test]
    fn language_never_panics_on_weird_input() {
        for v in [
            serde_json::json!(42),
            serde_json::json!("plain"),
            serde_json::json!(true),
        ] {
            let _ = parse_language_proficiencies(&Some(v));
        }
    }

    #[test]
    fn language_fixed_with_markup() {
        let v = serde_json::json!(["{@language Common|XPHB}"]);
        let p = parse_language_proficiencies(&Some(v));
        assert_eq!(p.other, vec!["Common"]);
    }
}
