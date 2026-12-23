use crate::models::character::Character;

pub const ABILITY_NAMES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];

#[allow(dead_code)] // kept as the canonical XPHB standard array reference
pub const STANDARD_ARRAY: [i32; 6] = [15, 14, 13, 12, 10, 8];

// D&D 5e XP thresholds for levels 1-20
pub const XP_THRESHOLDS: [i32; 20] = [
    0, 300, 900, 2700, 6500, 14000, 23000, 34000, 48000, 64000, 85000, 100000, 120000, 140000,
    165000, 195000, 225000, 265000, 305000, 355000,
];

pub fn level_from_xp(xp: i32) -> i32 {
    for (i, &threshold) in XP_THRESHOLDS.iter().enumerate().rev() {
        if xp >= threshold {
            return (i + 1) as i32;
        }
    }
    1
}

pub fn xp_from_level(level: i32) -> i32 {
    let idx = (level - 1).clamp(0, 19) as usize;
    XP_THRESHOLDS[idx]
}

pub fn proficiency_bonus(level: i32) -> i32 {
    match level {
        1..=4 => 2,
        5..=8 => 3,
        9..=12 => 4,
        13..=16 => 5,
        17..=20 => 6,
        _ => 2,
    }
}

pub fn ability_modifier(score: i32) -> i32 {
    (score - 10).div_euclid(2)
}

pub fn format_modifier(m: i32) -> String {
    if m >= 0 {
        format!("+{m}")
    } else {
        format!("{m}")
    }
}

/// Returns the maximum number of prepared spells for a given class and level.
/// Defaults to Level + Modifier for unknown classes, but uses the 2024 PHB fixed table for Paladins.
pub fn max_prepared_spells(class_name: &str, level: i32, modifier: i32) -> i32 {
    match class_name.to_lowercase().as_str() {
        "paladin" => match level {
            1 => 2,
            2 => 3,
            3 => 4,
            4 => 5,
            5..=6 => 6,
            7..=8 => 7,
            9..=10 => 9,
            11..=12 => 10,
            13..=14 => 11,
            15..=16 => 12,
            17..=18 => 14,
            19..=20 => 15,
            _ => 15,
        },
        // Fallback for others (2014 style or generic)
        _ => level.max(1) + modifier,
    }
}

/// Returns the max spell slots for a given caster progression, level, and slot index (0=1st level).
/// Uses the standard D&D 5e spell slot table.
/// `caster_progression` should be one of: "full", "1/2", "1/3", "pact", "artificer", or a
/// class name for backwards compatibility.
pub fn spell_slots_max(caster_progression: &str, char_level: i32, slot_idx: usize) -> u8 {
    let caster_level = match caster_progression.to_lowercase().as_str() {
        // Progression-based (from API caster_progression field)
        "full" => char_level,
        "1/2" => (char_level as f32 / 2.0).ceil() as i32, // 2024 rules: Level 1 -> 1, Level 2 -> 1, Level 3 -> 2
        "1/3" => (char_level as f32 / 3.0).ceil() as i32, // 2024 rules: Level 1 -> 1, Level 4 -> 2
        "pact" => char_level, // pact magic handled separately; use same table for simplicity
        "artificer" => char_level, // artificer has its own progression similar to full
        // Legacy class name fallback
        "wizard" | "sorcerer" | "cleric" | "druid" | "bard" => char_level,
        "paladin" | "ranger" => (char_level as f32 / 2.0).ceil() as i32,
        "warlock" => char_level,
        "fighter" | "rogue" => (char_level as f32 / 3.0).ceil() as i32,
        _ => 0,
    };
    if caster_level < 1 {
        return 0;
    }
    // Standard full-caster slot table [level][slot_idx 0..8]
    const FULL_CASTER: [[u8; 9]; 20] = [
        [2, 0, 0, 0, 0, 0, 0, 0, 0], // 1
        [3, 0, 0, 0, 0, 0, 0, 0, 0], // 2
        [4, 2, 0, 0, 0, 0, 0, 0, 0], // 3
        [4, 3, 0, 0, 0, 0, 0, 0, 0], // 4
        [4, 3, 2, 0, 0, 0, 0, 0, 0], // 5
        [4, 3, 3, 0, 0, 0, 0, 0, 0], // 6
        [4, 3, 3, 1, 0, 0, 0, 0, 0], // 7
        [4, 3, 3, 2, 0, 0, 0, 0, 0], // 8
        [4, 3, 3, 3, 1, 0, 0, 0, 0], // 9
        [4, 3, 3, 3, 2, 0, 0, 0, 0], // 10
        [4, 3, 3, 3, 2, 1, 0, 0, 0], // 11
        [4, 3, 3, 3, 2, 1, 0, 0, 0], // 12
        [4, 3, 3, 3, 2, 1, 1, 0, 0], // 13
        [4, 3, 3, 3, 2, 1, 1, 0, 0], // 14
        [4, 3, 3, 3, 2, 1, 1, 1, 0], // 15
        [4, 3, 3, 3, 2, 1, 1, 1, 0], // 16
        [4, 3, 3, 3, 2, 1, 1, 1, 1], // 17
        [4, 3, 3, 3, 3, 1, 1, 1, 1], // 18
        [4, 3, 3, 3, 3, 2, 1, 1, 1], // 19
        [4, 3, 3, 3, 3, 2, 2, 1, 1], // 20
    ];
    // Half-casters use same table but at half level
    let idx = (caster_level as usize).saturating_sub(1).min(19);
    if slot_idx >= 9 {
        return 0;
    }
    FULL_CASTER[idx][slot_idx]
}

/// Levels a class adds to the combined Multiclass Spellcaster table. 2024
/// rules round half casters up, 2014 rules round them down.
pub fn multiclass_caster_level(progression: &str, class_level: i32, round_up: bool) -> i32 {
    match progression.to_lowercase().as_str() {
        "full" => class_level,
        "artificer" => (class_level + 1) / 2,
        "1/2" if round_up => (class_level + 1) / 2,
        "1/2" => class_level / 2,
        "1/3" => class_level / 3,
        _ => 0,
    }
}

/// Canonical short key ("int") for an ability written short or in full.
pub fn ability_key(name: &str) -> Option<&'static str> {
    match name.trim().to_lowercase().as_str() {
        "str" | "strength" => Some("str"),
        "dex" | "dexterity" => Some("dex"),
        "con" | "constitution" => Some("con"),
        "int" | "intelligence" => Some("int"),
        "wis" | "wisdom" => Some("wis"),
        "cha" | "charisma" => Some("cha"),
        _ => None,
    }
}

/// Full ability name for a short or full key; unknown keys pass through.
pub fn ability_full_name(name: &str) -> &str {
    match ability_key(name) {
        Some("str") => "Strength",
        Some("dex") => "Dexterity",
        Some("con") => "Constitution",
        Some("int") => "Intelligence",
        Some("wis") => "Wisdom",
        Some("cha") => "Charisma",
        _ => name,
    }
}

pub fn ch_ability_score(ch: &Character, key: &str) -> i32 {
    match key.to_lowercase().as_str() {
        "str" | "strength" => ch.strength,
        "dex" | "dexterity" => ch.dexterity,
        "con" | "constitution" => ch.constitution,
        "int" | "intelligence" => ch.intelligence,
        "wis" | "wisdom" => ch.wisdom,
        "cha" | "charisma" => ch.charisma,
        _ => 0,
    }
}

/// Calculate maximum HP for a character given hit_die, con_mod, and level.
/// Level 1: hit_die + con_mod (minimum 1)
/// Level 2+: + (hit_die / 2 + 1 + con_mod).max(1) per additional level
/// How many languages a character must choose at creation, by edition.
///
/// `source_slug` is the background's authoritative origin: XPHB (2024) versus
/// the legacy PHB (2014) rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageRule {
    /// 2024 rules: Common plus two languages chosen from the standard list,
    /// regardless of background (`book-xphb.json:4395`).
    Xphb,
    /// 2014 rules: the count comes from race/background data as before.
    Legacy,
}

impl LanguageRule {
    /// Resolve the rule from a background's `source_slug`.
    pub fn from_source_slug(slug: &str) -> Self {
        if slug.eq_ignore_ascii_case("XPHB") {
            LanguageRule::Xphb
        } else {
            LanguageRule::Legacy
        }
    }
}

/// 2024 characters always choose exactly two languages from the standard list.
pub const XPHB_CHOOSABLE_LANGUAGES: usize = 2;

#[allow(dead_code)] // superseded by server-side HP; kept for the sheet UI
pub fn calculate_max_hp(hit_die: i32, con_mod: i32, level: i32) -> i32 {
    let lvl = level.max(1);
    let lvl1_hp = (hit_die + con_mod).max(1);
    if lvl == 1 {
        return lvl1_hp;
    }
    let per_level = (hit_die / 2 + 1 + con_mod).max(1);
    lvl1_hp + per_level * (lvl - 1)
}

// ── Unit Tests ───────────────────────────────────────────────────────────────

/// Every skill as (name, ability abbreviation, ability index from Strength to
/// Charisma).
pub const SKILLS: [(&str, &str, usize); 18] = [
    ("Acrobatics", "DEX", 1),
    ("Animal Handling", "WIS", 4),
    ("Arcana", "INT", 3),
    ("Athletics", "STR", 0),
    ("Deception", "CHA", 5),
    ("History", "INT", 3),
    ("Insight", "WIS", 4),
    ("Intimidation", "CHA", 5),
    ("Investigation", "INT", 3),
    ("Medicine", "WIS", 4),
    ("Nature", "INT", 3),
    ("Perception", "WIS", 4),
    ("Performance", "CHA", 5),
    ("Persuasion", "CHA", 5),
    ("Religion", "INT", 3),
    ("Sleight of Hand", "DEX", 1),
    ("Stealth", "DEX", 1),
    ("Survival", "WIS", 4),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_proficiency_bonus_by_level() {
        assert_eq!(proficiency_bonus(1), 2);
        assert_eq!(proficiency_bonus(4), 2);
        assert_eq!(proficiency_bonus(5), 3);
        assert_eq!(proficiency_bonus(9), 4);
        assert_eq!(proficiency_bonus(13), 5);
        assert_eq!(proficiency_bonus(17), 6);
        assert_eq!(proficiency_bonus(20), 6);
    }

    #[test]
    fn test_ability_modifier_values() {
        assert_eq!(ability_modifier(10), 0);
        assert_eq!(ability_modifier(8), -1);
        assert_eq!(ability_modifier(14), 2);
        assert_eq!(ability_modifier(18), 4);
        assert_eq!(ability_modifier(20), 5);
    }

    #[test]
    fn test_format_modifier() {
        assert_eq!(format_modifier(0), "+0");
        assert_eq!(format_modifier(-1), "-1");
        assert_eq!(format_modifier(4), "+4");
    }

    #[test]
    fn test_level_from_xp() {
        assert_eq!(level_from_xp(0), 1);
        assert_eq!(level_from_xp(300), 2);
        assert_eq!(level_from_xp(900), 3);
        assert_eq!(level_from_xp(355_000), 20);
        assert_eq!(level_from_xp(1_000_000), 20);
    }

    #[test]
    fn test_xp_from_level() {
        assert_eq!(xp_from_level(1), 0);
        assert_eq!(xp_from_level(2), 300);
        assert_eq!(xp_from_level(20), 355_000);
    }

    #[test]
    fn test_max_prepared_spells_paladin() {
        assert_eq!(max_prepared_spells("Paladin", 1, 3), 2);
        assert_eq!(max_prepared_spells("paladin", 20, 5), 15);
        // Fallback for wizard: level + mod
        assert_eq!(max_prepared_spells("Wizard", 5, 4), 9);
    }

    #[test]
    fn test_spell_slots_max_full_caster() {
        // Level 1 wizard: 2 1st level slots
        assert_eq!(spell_slots_max("full", 1, 0), 2);
        assert_eq!(spell_slots_max("full", 1, 1), 0);
        // Level 3 wizard: 4 1st level, 2 2nd level
        assert_eq!(spell_slots_max("full", 3, 0), 4);
        assert_eq!(spell_slots_max("full", 3, 1), 2);
    }
}
