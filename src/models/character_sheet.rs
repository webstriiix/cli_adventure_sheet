use serde::{Deserialize, Serialize};

/// Response of `GET /characters/{id}/sheet` — the backend's own view of the
/// character. `total_level` is the sum of the character's class levels and
/// `proficiency_bonus` is derived from it, so both are authoritative and
/// independent of XP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetSpellcasting {
    /// `None` in caches written before the id was kept.
    #[serde(default)]
    pub class_id: Option<i32>,
    #[serde(default)]
    pub class_name: String,
    #[serde(default)]
    pub ability: String,
    pub save_dc: i32,
    pub attack_bonus: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterSheetResponse {
    #[serde(default)]
    pub spellcasting: Vec<SheetSpellcasting>,
    pub character_id: uuid::Uuid,
    pub name: String,
    pub total_level: i32,
    pub proficiency_bonus: i32,
}

impl CharacterSheetResponse {
    /// Total level, never below 1 (a character with no class rows is level 1).
    pub fn total_level(&self) -> i32 {
        self.total_level.max(1)
    }
}

/// Total level from class rows that carry a level (`CharacterClassResponse`).
pub fn total_level_from_class_responses(levels: &[i32]) -> Option<i32> {
    if levels.is_empty() {
        return None;
    }
    Some(levels.iter().sum())
}
