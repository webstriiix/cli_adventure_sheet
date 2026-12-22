use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::rules;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Character {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub experience_pts: i32,
    pub race_id: Option<i32>,
    pub subrace_id: Option<i32>,
    pub background_id: Option<i32>,
    pub class_id: Option<i32>,
    #[serde(rename = "str")]
    pub strength: i32,
    #[serde(rename = "dex")]
    pub dexterity: i32,
    #[serde(rename = "con")]
    pub constitution: i32,
    #[serde(rename = "int")]
    pub intelligence: i32,
    #[serde(rename = "wis")]
    pub wisdom: i32,
    #[serde(rename = "cha")]
    pub charisma: i32,
    pub max_hp: i32,
    pub current_hp: i32,
    pub temp_hp: i32,
    pub inspiration: bool,
    pub notes: Option<String>,
    pub death_saves_successes: i32,
    pub death_saves_failures: i32,
    pub cp: i32,
    pub sp: i32,
    pub ep: i32,
    pub gp: i32,
    pub pp: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    /// `None` = the size of the species.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
}

impl Character {
    /// Level implied by the character's XP. This is NOT the character's real
    /// level: levelling up through the API raises a class level without
    /// touching XP, so a level-3 wizard with 0 XP is level 1 by XP. Only the
    /// XP-threshold screens may use this — everything else needs the total
    /// level from the sheet or the class levels.
    pub fn level_from_xp(&self) -> i32 {
        rules::level_from_xp(self.experience_pts)
    }

    pub fn get_ability_score(&self, ability: &str) -> i32 {
        rules::ch_ability_score(self, ability)
    }

    pub fn ability_modifier(&self, ability: &str) -> i32 {
        rules::ability_modifier(self.get_ability_score(ability))
    }

    pub fn has_skill_proficiency(
        &self,
        skill: &str,
        manual_profs: &[CharacterProficiency],
        chosen_skills: &[String],
    ) -> bool {
        let skill_lower = skill.to_lowercase();
        if manual_profs.iter().any(|p| {
            p.category == "skill"
                && p.name.to_lowercase() == skill_lower
                && (p.proficiency_type == "proficiency" || p.proficiency_type == "expertise")
        }) {
            return true;
        }
        chosen_skills
            .iter()
            .any(|s| s.to_lowercase() == skill_lower)
    }

    pub fn has_skill_expertise(
        &self,
        skill: &str,
        manual_profs: &[CharacterProficiency],
        expertise_skills: &[String],
    ) -> bool {
        let skill_lower = skill.to_lowercase();
        if manual_profs.iter().any(|p| {
            p.category == "skill"
                && p.name.to_lowercase() == skill_lower
                && p.proficiency_type == "expertise"
        }) {
            return true;
        }
        expertise_skills
            .iter()
            .any(|s| s.to_lowercase().contains(&skill_lower))
    }

    pub fn get_skill_modifier(
        &self,
        skill: &str,
        ability: &str,
        manual_profs: &[CharacterProficiency],
        chosen_skills: &[String],
        expertise_skills: &[String],
        total_level: i32,
    ) -> (bool, bool, i32) {
        let base_mod = self.ability_modifier(ability);
        let is_prof = self.has_skill_proficiency(skill, manual_profs, chosen_skills);
        let is_exp = self.has_skill_expertise(skill, manual_profs, expertise_skills);
        let pb = rules::proficiency_bonus(total_level);
        let bonus = if is_exp {
            pb * 2
        } else if is_prof {
            pb
        } else {
            0
        };
        (is_prof, is_exp, base_mod + bonus)
    }

    pub fn get_saving_throw_modifier(
        &self,
        ability: &str,
        manual_profs: &[CharacterProficiency],
        class_saves: &[String],
        total_level: i32,
    ) -> (bool, bool, i32) {
        let base_mod = self.ability_modifier(ability);
        let manual = manual_profs
            .iter()
            .find(|p| p.category == "saving_throw" && p.name.eq_ignore_ascii_case(ability));

        let (is_prof, is_exp) = match manual {
            Some(p) => (true, p.proficiency_type == "expertise"),
            None => (
                class_saves.iter().any(|s| s.eq_ignore_ascii_case(ability)),
                false,
            ),
        };

        let pb = rules::proficiency_bonus(total_level);
        let bonus = if is_exp {
            pb * 2
        } else if is_prof {
            pb
        } else {
            0
        };
        (is_prof, is_exp, base_mod + bonus)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterSpellSlot {
    pub character_id: Uuid,
    pub slot_level: i32,
    pub expended: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterHitDice {
    pub character_id: Uuid,
    pub die_size: i32,
    pub expended: i32,
}

/// Response of GET /characters/{id}/hit-dice.
#[derive(Debug, Clone, Deserialize)]
pub struct HitDiceResponse {
    pub dice: Vec<HitDieState>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HitDieState {
    pub die_size: i32,
    pub expended: i32,
}

/// Response of POST /characters/{id}/short-rest.
#[derive(Debug, Clone, Deserialize)]
pub struct ShortRestResponse {
    pub character: Character,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCharacterRequest {
    pub name: String,
    pub class_id: i32,
    pub race_id: Option<i32>,
    pub subrace_id: Option<i32>,
    pub background_id: Option<i32>,
    #[serde(rename = "str")]
    pub strength: i32,
    #[serde(rename = "dex")]
    pub dexterity: i32,
    #[serde(rename = "con")]
    pub constitution: i32,
    #[serde(rename = "int")]
    pub intelligence: i32,
    #[serde(rename = "wis")]
    pub wisdom: i32,
    #[serde(rename = "cha")]
    pub charisma: i32,
    /// Feat granted by race/species at creation (optional).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bonus_feat_id: Option<i32>,
    /// Feat granted by background at creation (optional).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_feat_id: Option<i32>,
    /// Languages chosen by the player (Common is implicit).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    /// Skill proficiencies applied server-side in the same transaction.
    /// Names MUST be lowercase standard skills; one invalid name fails the
    /// whole request with 400.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<SkillGrant>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gp: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Size picked for a species that offers several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
}

// ── Skill grants (POST /characters `skills` array) ───────────────────────────

/// Provenance of a skill proficiency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillSource {
    Class,
    Background,
    Species,
    Feat,
    Manual,
}

/// Proficiency level of a granted skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillLevel {
    Proficiency,
    Expertise,
}

/// One `{ skill, level, source }` entry of the create request's `skills`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillGrant {
    pub skill: String,
    pub level: SkillLevel,
    pub source: SkillSource,
    /// Grant key of the feature choice that produced this skill (omitted when none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_key: Option<String>,
}

/// Request for POST /characters/{id}/classes/{class_id}/level-up.
///
/// Levels up exactly one level. `subclass_id` is only set on the call whose
/// new level reaches the subclass unlock level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelUpRequest {
    /// "average" | "roll" | "auto"
    pub hp_method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hp_roll: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subclass_id: Option<i32>,
}

// ── ASI Choice ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsiChoiceRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bump_str: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bump_dex: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bump_con: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bump_int: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bump_wis: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bump_cha: Option<i32>,
    /// Feat to grant instead of ability score increase.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feat_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_type: Option<String>,
    /// Class whose ASI level this is (needed when two classes both have a
    /// level-4 ASI). Legacy callers leave it out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_id: Option<i32>,
    /// The ASI/feat level slot being filled (required by backend).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gained_at_level: Option<i32>,
}

/// LEGACY: POST /characters/{id}/race-lineage request — the endpoint is not
/// used by the Phase-2 submission plan (lineage rides on the create body).
#[allow(dead_code)]
/// Request for POST /characters/{id}/race-lineage
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SelectRaceLineageRequest {
    pub race_lineage_id: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spellcasting_ability: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen_cantrip_name: Option<String>,
}

/// PUT /characters/{id} expects the same shape as POST (required fields must be present).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UpdateCharacterRequest {
    // Required by the API (same as create)
    pub name: String,
    /// Only set to make another class the primary one. Saving anything else
    /// must not touch the classes, so it is left out of the body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_id: Option<i32>,
    #[serde(rename = "str")]
    pub strength: i32,
    #[serde(rename = "dex")]
    pub dexterity: i32,
    #[serde(rename = "con")]
    pub constitution: i32,
    #[serde(rename = "int")]
    pub intelligence: i32,
    #[serde(rename = "wis")]
    pub wisdom: i32,
    #[serde(rename = "cha")]
    pub charisma: i32,
    pub max_hp: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subclass_id: Option<i32>,
    // Optional extras
    #[serde(skip_serializing_if = "Option::is_none")]
    pub race_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subrace_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_hp: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temp_hp: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inspiration: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub experience_pts: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub death_saves_successes: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub death_saves_failures: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cp: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sp: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ep: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gp: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pp: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    /// Left out: keep the size. Empty: back to the size of the species.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
}

impl UpdateCharacterRequest {
    /// Build a request pre-filled from an existing Character. It leaves the
    /// classes alone.
    pub fn from_character(c: &Character) -> Self {
        Self {
            name: c.name.clone(),
            class_id: None,
            strength: c.strength,
            dexterity: c.dexterity,
            constitution: c.constitution,
            intelligence: c.intelligence,
            wisdom: c.wisdom,
            charisma: c.charisma,
            max_hp: c.max_hp,
            subclass_id: None, // usually set explicitly during update
            race_id: c.race_id,
            subrace_id: c.subrace_id,
            background_id: c.background_id,
            current_hp: Some(c.current_hp),
            temp_hp: Some(c.temp_hp),
            inspiration: Some(c.inspiration),
            notes: c.notes.clone(),
            experience_pts: Some(c.experience_pts),
            death_saves_successes: Some(c.death_saves_successes),
            death_saves_failures: Some(c.death_saves_failures),
            cp: Some(c.cp),
            sp: Some(c.sp),
            ep: Some(c.ep),
            gp: Some(c.gp),
            pp: Some(c.pp),
            languages: c.languages.clone(),
            size: c.size.clone(),
        }
    }
}

// ── Multiclass ──

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterClass {
    pub id: i32,
    pub character_id: Uuid,
    pub class_id: i32,
    pub level: i32,
    #[serde(default)]
    pub is_primary: bool,
    pub subclass_id: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddCharacterClassRequest {
    pub class_id: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchCharacterClassRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subclass_id: Option<i32>,
}

/// Response from GET /characters/{id}/classes — includes subclass details.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterClassResponse {
    pub class_id: i32,
    pub class_name: String,
    pub class_source: String,
    pub level: i32,
    #[serde(default)]
    pub is_primary: bool,
    pub subclass_id: Option<i32>,
    pub subclass_name: Option<String>,
    pub subclass_short_name: Option<String>,
    pub subclass_source: Option<String>,
}

// ── Character Feats ──

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterFeat {
    pub id: i32,
    pub character_id: Uuid,
    pub feat_id: i32,
    pub chosen_ability: Option<String>,
    pub uses_remaining: Option<i32>,
    pub uses_max: Option<i32>,
    pub recharge_on: Option<String>,
    #[serde(default)]
    pub source_type: String,
    pub gained_at_level: Option<i32>,
    /// Builder choice the feat was picked for (e.g. a fighting style slot).
    #[serde(default)]
    pub grant_key: Option<String>,
}

/// An invocation or metamagic the character has picked.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterOptionalFeature {
    pub optional_feature_id: i32,
    pub name: String,
    pub source_slug: String,
    pub feature_type: String,
    pub entries: serde_json::Value,
    pub class_id: i32,
    pub gained_at_level: i32,
}

// ── Character Spells ──

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CharacterSpell {
    pub character_id: Uuid,
    pub spell_id: i32,
    pub is_prepared: bool,
    /// Row id. A spell known from two sources has two rows. `None` = the
    /// backend predates per-source spells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    /// "class", "subclass", "feat", "species", "optional_feature" or "manual";
    /// empty = unknown.
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub source_class_id: Option<i32>,
    #[serde(default)]
    pub source_feat_id: Option<i32>,
    /// The invocation or other class option that grants the spell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_optional_feature_id: Option<i32>,
    #[serde(default)]
    pub always_prepared: bool,
}

/// Response of `GET /characters/{id}/spellcasting/slots`: the slots the
/// character really has, multiclass and subclass casters included.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SpellcastingSlots {
    #[serde(default)]
    pub slots: Vec<SpellSlotLevel>,
    #[serde(default)]
    pub pact_magic: Option<PactMagicSlots>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpellSlotLevel {
    pub level: i32,
    pub max: i32,
}

/// Warlock slots: one level, tracked apart from the regular slots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PactMagicSlots {
    pub slot_level: i32,
    pub max: i32,
    pub expended: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddSpellRequest {
    pub spell_id: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_prepared: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateSpellRequest {
    pub is_prepared: bool,
}

// ── Character Inventory ──

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InventoryItem {
    pub id: i32,
    pub character_id: Uuid,
    pub item_id: i32,
    pub quantity: i32,
    pub is_equipped: bool,
    pub is_attuned: bool,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddInventoryRequest {
    pub item_id: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quantity: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_equipped: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_attuned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateInventoryRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quantity: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_equipped: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_attuned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

// ── Character Proficiencies ──

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterProficiency {
    pub id: i32,
    pub character_id: Uuid,
    pub category: String, // "saving_throw" or "skill"
    pub name: String,
    pub proficiency_type: String, // "proficiency" or "expertise"
    /// Where the proficiency came from ("class", "species", "background", ...).
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddProficiencyRequest {
    pub category: String,
    pub name: String,
    pub proficiency_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchProficiencyRequest {
    pub proficiency_type: String,
}

/// LEGACY: the old server-side draft payload stored in `notes`.
/// No longer written; kept so legacy `[DRAFT]` rows still parse if needed.
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CharacterDraft {
    pub current_step: usize, // 1 to 5
    pub class_id: Option<i32>,
    pub level: i32,
    pub subclass_id: Option<i32>,
    pub name: String,
    pub personality: String,
    pub background_id: Option<i32>,
    pub background_feat_id: Option<i32>,
    pub species_id: Option<i32>,
    pub lineage_id: Option<i32>,
    pub abilities: [i32; 6],
    pub equipment_option: Option<usize>,
}

// ── Progression Manifest ──

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DecisionStatus {
    Pending,
    Partial,
    Complete,
    Locked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionPointChoice {
    pub id: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionPoint {
    #[serde(default)]
    pub name: String,
    pub level: i32,
    pub choice_type: String, // "asi", "weapon_mastery", "expertise", "language", etc.
    pub required_count: i32,
    pub current_choices: Vec<DecisionPointChoice>,
    pub status: DecisionStatus,
    #[serde(default)]
    pub grant_key: Option<String>,
    #[serde(default)]
    pub class_name: Option<String>,
    #[serde(default)]
    pub source_slug: Option<String>,
    #[serde(default)]
    pub subclass_short_name: Option<String>,
    #[serde(default)]
    pub options: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassLevelInput {
    pub class_name: String,
    pub source_slug: String,
    pub level: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subclass_short_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressionPreviewRequest {
    pub classes: Vec<ClassLevelInput>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressionPreviewResponse {
    pub total_level: i32,
    pub decision_points: Vec<DecisionPoint>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponMasteryItemInput {
    pub mastery_name: String,
    pub source_level: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_key: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetWeaponMasteriesRequest {
    pub masteries: Vec<WeaponMasteryItemInput>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressionManifest {
    pub character_id: Uuid,
    pub total_level: i32,
    pub class_name: String,
    pub class_source: String,
    pub decision_points: Vec<DecisionPoint>,
}

// ── Unit Tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_character() -> Character {
        Character {
            id: Uuid::new_v4(),
            experience_pts: 0, // level 1
            strength: 10,
            dexterity: 14,
            constitution: 10,
            intelligence: 10,
            wisdom: 10,
            charisma: 10,
            ..Default::default()
        }
    }

    #[test]
    fn update_request_leaves_the_class_out_unless_it_changes() {
        let req = UpdateCharacterRequest::from_character(&make_test_character());
        let body = serde_json::to_value(&req).unwrap();
        assert!(body.get("class_id").is_none(), "{body}");

        let req = UpdateCharacterRequest {
            class_id: Some(7),
            ..req
        };
        assert_eq!(serde_json::to_value(&req).unwrap()["class_id"], 7);
    }

    #[test]
    fn hit_dice_response_is_an_object_with_one_entry_per_die_size() {
        let resp: HitDiceResponse = serde_json::from_str(
            r#"{"con_modifier":2,"dice":[
                {"die_size":6,"total":5,"expended":1,"remaining":4},
                {"die_size":8,"total":3,"expended":2,"remaining":1}]}"#,
        )
        .unwrap();
        let spent: Vec<_> = resp.dice.iter().map(|d| (d.die_size, d.expended)).collect();
        assert_eq!(spent, [(6, 1), (8, 2)]);
    }

    #[test]
    fn test_has_skill_proficiency_matches_case_insensitive() {
        let ch = make_test_character();
        let manual = vec![CharacterProficiency {
            source: None,
            id: 1,
            character_id: ch.id,
            category: "skill".into(),
            name: "stealth".into(),
            proficiency_type: "proficiency".into(),
        }];
        assert!(ch.has_skill_proficiency("Stealth", &manual, &[]));
        assert!(ch.has_skill_proficiency("stealth", &manual, &[]));
        assert!(!ch.has_skill_proficiency("perception", &manual, &[]));
    }

    #[test]
    fn test_has_skill_proficiency_from_chosen_skills() {
        let ch = make_test_character();
        assert!(ch.has_skill_proficiency("arcana", &[], &["Arcana".to_string()]));
        assert!(!ch.has_skill_proficiency("history", &[], &["Arcana".to_string()]));
    }

    #[test]
    fn test_has_skill_expertise() {
        let ch = make_test_character();
        let manual = vec![CharacterProficiency {
            source: None,
            id: 1,
            character_id: ch.id,
            category: "skill".into(),
            name: "perception".into(),
            proficiency_type: "expertise".into(),
        }];
        assert!(ch.has_skill_expertise("Perception", &manual, &[]));
        assert!(ch.has_skill_expertise("perception", &manual, &[]));
        // expertise in manual_profs also satisfies has_skill_proficiency
        assert!(ch.has_skill_proficiency("perception", &manual, &[]));
        // expertise from string list
        assert!(ch.has_skill_expertise("stealth", &[], &["Stealth".to_string()]));
        assert!(!ch.has_skill_expertise("athletics", &[], &[]));
    }

    #[test]
    fn test_get_skill_modifier_proficiency_doubles() {
        // dex 14 → mod +2; level 1 (XP 0) → prof bonus +2
        // proficiency: base (+2) + PB (+2) = +4
        // expertise: base (+2) + 2*PB (+4) = +6
        // non-proficient: base (+2) + 0 = +2
        let ch = make_test_character();
        let manual_prof = vec![CharacterProficiency {
            source: None,
            id: 1,
            character_id: ch.id,
            category: "skill".into(),
            name: "stealth".into(),
            proficiency_type: "proficiency".into(),
        }];
        let manual_exp = vec![CharacterProficiency {
            source: None,
            id: 2,
            character_id: ch.id,
            category: "skill".into(),
            name: "stealth".into(),
            proficiency_type: "expertise".into(),
        }];

        let (is_prof, is_exp, bonus) =
            ch.get_skill_modifier("Stealth", "dexterity", &manual_prof, &[], &[], 1);
        assert!(is_prof);
        assert!(!is_exp);
        assert_eq!(bonus, 4);

        let (is_prof, is_exp, bonus) =
            ch.get_skill_modifier("Stealth", "dexterity", &manual_exp, &[], &[], 1);
        assert!(is_prof);
        assert!(is_exp);
        assert_eq!(bonus, 6);

        let (is_prof, is_exp, bonus) =
            ch.get_skill_modifier("Stealth", "dexterity", &[], &[], &[], 1);
        assert!(!is_prof);
        assert!(!is_exp);
        assert_eq!(bonus, 2);
    }

    #[test]
    fn decision_point_deserializes_legacy_and_extended_fields() {
        let legacy = r#"{"level":4,"choice_type":"asi","required_count":1,"current_choices":[],"status":"pending"}"#;
        let dp_legacy: DecisionPoint = serde_json::from_str(legacy).unwrap();
        assert_eq!(dp_legacy.level, 4);
        assert!(dp_legacy.grant_key.is_none());
        assert!(dp_legacy.name.is_empty());

        let extended = r#"{
            "name": "Scholar",
            "level": 2,
            "choice_type": "expertise",
            "required_count": 1,
            "current_choices": [],
            "status": "pending",
            "grant_key": "class:xphb:wizard:scholar:2:expertise",
            "class_name": "Wizard",
            "source_slug": "XPHB"
        }"#;
        let dp_ext: DecisionPoint = serde_json::from_str(extended).unwrap();
        assert_eq!(dp_ext.name, "Scholar");
        assert_eq!(
            dp_ext.grant_key.as_deref(),
            Some("class:xphb:wizard:scholar:2:expertise")
        );
        assert_eq!(dp_ext.class_name.as_deref(), Some("Wizard"));
        assert_eq!(dp_ext.source_slug.as_deref(), Some("XPHB"));
    }

    #[test]
    fn progression_preview_response_deserializes() {
        let payload = r#"{
            "total_level": 8,
            "decision_points": [
                {
                    "name": "Polyglot",
                    "level": 1,
                    "choice_type": "language",
                    "required_count": 2,
                    "current_choices": [],
                    "status": "pending",
                    "grant_key": "class:tacticianr20:tactician:polyglot:1:language",
                    "class_name": "Tactician",
                    "source_slug": "TacticianR20"
                }
            ]
        }"#;
        let resp: ProgressionPreviewResponse = serde_json::from_str(payload).unwrap();
        assert_eq!(resp.total_level, 8);
        assert_eq!(resp.decision_points.len(), 1);
        assert_eq!(resp.decision_points[0].required_count, 2);
    }

    #[test]
    fn progression_preview_response_deserializes_locked_status() {
        let payload = r#"{
            "total_level": 4,
            "decision_points": [
                {
                    "name": "Expertise",
                    "level": 9,
                    "choice_type": "skill_proficiency",
                    "required_count": 2,
                    "current_choices": [],
                    "status": "locked",
                    "grant_key": "class:xphb:wizard:expertise:9:skill",
                    "class_name": "Wizard",
                    "source_slug": "XPHB"
                }
            ]
        }"#;
        let resp: ProgressionPreviewResponse = serde_json::from_str(payload).unwrap();
        assert_eq!(resp.decision_points[0].status, DecisionStatus::Locked);
    }
}
