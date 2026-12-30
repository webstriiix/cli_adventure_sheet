use uuid::Uuid;

use serde_json::json;

use crate::models::actions::ResourcePool;
use crate::models::character::{
    AddCharacterClassRequest, AddInventoryRequest, AddProficiencyRequest, AddSpellRequest,
    AsiChoiceRequest, Character, CharacterClassResponse, CharacterFeat, CharacterProficiency,
    CharacterSpell, CharacterSpellSlot, InventoryItem, PatchCharacterClassRequest,
    PatchProficiencyRequest, ProgressionManifest, UpdateCharacterRequest, UpdateInventoryRequest,
    UpdateSpellRequest,
};
use crate::models::character_sheet::CharacterSheetResponse;

use crate::models::{CharacterRaceLineageResponse, Feat};

use super::{ApiClient, ApiError};

// ── Character CRUD ──

impl ApiClient {
    pub async fn get_characters(&self) -> Result<Vec<Character>, ApiError> {
        let resp = self.auth_get("/characters").send().await?;
        self.handle_response(resp).await
    }

    /// Fetch the character's active race lineage (species subrace), if any.
    pub async fn get_character_race_lineage(
        &self,
        character_id: Uuid,
    ) -> Result<Option<CharacterRaceLineageResponse>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/race-lineage"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn get_character(&self, id: Uuid) -> Result<Character, ApiError> {
        let resp = self.auth_get(&format!("/characters/{id}")).send().await?;
        self.handle_response(resp).await
    }

    /// GET /characters/{id}/sheet — the backend's own view of the character.
    /// Carries `total_level` and `proficiency_bonus`, both authoritative and
    /// independent of XP.
    pub async fn get_character_sheet(&self, id: Uuid) -> Result<CharacterSheetResponse, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{id}/sheet"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn update_character(
        &self,
        id: Uuid,
        req: &UpdateCharacterRequest,
    ) -> Result<Character, ApiError> {
        let resp = self
            .auth_put(&format!("/characters/{id}"))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn delete_character(&self, id: Uuid) -> Result<(), ApiError> {
        let resp = self
            .auth_delete(&format!("/characters/{id}"))
            .send()
            .await?;
        self.handle_empty_response(resp).await
    }

    // ── Feats ──

    pub async fn get_feats(&self, character_id: Uuid) -> Result<Vec<CharacterFeat>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/feats"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn remove_feat(&self, character_id: Uuid, feat_id: i32) -> Result<(), ApiError> {
        let resp = self
            .auth_delete(&format!("/characters/{character_id}/feats/{feat_id}"))
            .send()
            .await?;
        self.handle_empty_response(resp).await
    }

    // ── Spells ──

    pub async fn get_character_spells(
        &self,
        character_id: Uuid,
    ) -> Result<Vec<CharacterSpell>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/spells"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn add_spell(
        &self,
        character_id: Uuid,
        req: &AddSpellRequest,
    ) -> Result<CharacterSpell, ApiError> {
        let resp = self
            .auth_post(&format!("/characters/{character_id}/spells"))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn update_spell(
        &self,
        character_id: Uuid,
        spell_id: i32,
        req: &UpdateSpellRequest,
    ) -> Result<CharacterSpell, ApiError> {
        let resp = self
            .auth_put(&format!("/characters/{character_id}/spells/{spell_id}"))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn remove_spell(&self, character_id: Uuid, spell_id: i32) -> Result<(), ApiError> {
        let resp = self
            .auth_delete(&format!("/characters/{character_id}/spells/{spell_id}"))
            .send()
            .await?;
        self.handle_empty_response(resp).await
    }

    /// Update one spell row (one source of a spell).
    pub async fn update_spell_entry(
        &self,
        character_id: Uuid,
        entry_id: i64,
        req: &UpdateSpellRequest,
    ) -> Result<CharacterSpell, ApiError> {
        let resp = self
            .auth_patch(&format!(
                "/characters/{character_id}/spell-entries/{entry_id}"
            ))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    /// Remove one spell row, keeping the same spell from other sources.
    pub async fn remove_spell_entry(
        &self,
        character_id: Uuid,
        entry_id: i64,
    ) -> Result<(), ApiError> {
        let resp = self
            .auth_delete(&format!(
                "/characters/{character_id}/spell-entries/{entry_id}"
            ))
            .send()
            .await?;
        self.handle_empty_response(resp).await
    }

    // ── Inventory ──

    pub async fn get_inventory(&self, character_id: Uuid) -> Result<Vec<InventoryItem>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/inventory"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn add_inventory_item(
        &self,
        character_id: Uuid,
        req: &AddInventoryRequest,
    ) -> Result<InventoryItem, ApiError> {
        let resp = self
            .auth_post(&format!("/characters/{character_id}/inventory"))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn update_inventory_item(
        &self,
        character_id: Uuid,
        inventory_id: i32,
        req: &UpdateInventoryRequest,
    ) -> Result<InventoryItem, ApiError> {
        let resp = self
            .auth_put(&format!(
                "/characters/{character_id}/inventory/{inventory_id}"
            ))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn remove_inventory_item(
        &self,
        character_id: Uuid,
        item_id: i32,
    ) -> Result<(), ApiError> {
        let resp = self
            .auth_delete(&format!("/characters/{character_id}/inventory/{item_id}"))
            .send()
            .await?;
        self.handle_empty_response(resp).await
    }

    // ── Resources ──

    pub async fn get_spell_slots(
        &self,
        character_id: Uuid,
    ) -> Result<Vec<CharacterSpellSlot>, ApiError> {
        // Try the collection endpoint first
        let resp = self
            .auth_get(&format!("/characters/{character_id}/spell-slots"))
            .send()
            .await?;
        if !resp.status().is_success() {
            // Collection endpoint unavailable; fetch each slot level individually
            let mut slots = Vec::new();
            for level in 1..=9 {
                let r = self
                    .auth_get(&format!("/characters/{character_id}/spell-slots/{level}"))
                    .send()
                    .await?;
                if r.status().is_success()
                    && let Ok(slot) = self.handle_response::<CharacterSpellSlot>(r).await
                    && slot.expended > 0
                {
                    slots.push(slot);
                }
            }
            return Ok(slots);
        }
        self.handle_response(resp).await
    }

    pub async fn get_spellcasting_slots(
        &self,
        character_id: Uuid,
    ) -> Result<crate::models::character::SpellcastingSlots, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/spellcasting/slots"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn patch_pact_slots(
        &self,
        character_id: Uuid,
        expended: i32,
    ) -> Result<crate::models::character::SpellcastingSlots, ApiError> {
        let resp = self
            .auth_patch(&format!(
                "/characters/{character_id}/spellcasting/pact-slots"
            ))
            .json(&json!({ "expended": expended }))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn get_hit_dice(
        &self,
        character_id: Uuid,
    ) -> Result<Vec<crate::models::CharacterHitDice>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/hit-dice"))
            .send()
            .await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        let hit_dice: crate::models::character::HitDiceResponse =
            self.handle_response(resp).await?;
        Ok(hit_dice
            .dice
            .into_iter()
            .map(|d| crate::models::CharacterHitDice {
                character_id,
                die_size: d.die_size,
                expended: d.expended,
            })
            .collect())
    }

    pub async fn patch_spell_slot(
        &self,
        character_id: Uuid,
        level: i32,
        expended: i32,
    ) -> Result<CharacterSpellSlot, ApiError> {
        let resp = self
            .auth_patch(&format!("/characters/{character_id}/spell-slots/{level}"))
            .json(&json!({ "expended": expended }))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn patch_hit_dice(
        &self,
        character_id: Uuid,
        size: i32,
        expended: i32,
    ) -> Result<crate::models::CharacterHitDice, ApiError> {
        let resp = self
            .auth_patch(&format!("/characters/{character_id}/hit-dice/{size}"))
            .json(&json!({ "expended": expended }))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn patch_feature_uses(
        &self,
        character_id: Uuid,
        feat_id: i32,
        uses_remaining: i32,
    ) -> Result<crate::models::CharacterFeat, ApiError> {
        let resp = self
            .auth_patch(&format!("/characters/{character_id}/features/{feat_id}"))
            .json(&json!({ "uses_remaining": uses_remaining }))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    // ── Actions ──

    pub async fn get_character_actions(
        &self,
        character_id: Uuid,
    ) -> Result<crate::models::actions::CharacterActionsResponse, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/actions"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    // ── Available Feats & ASI Choice ──

    /// GET /characters/{id}/available-feats
    /// Returns feats the character qualifies for at their current level/class.
    pub async fn get_available_feats(&self, character_id: Uuid) -> Result<Vec<Feat>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/available-feats"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    /// POST /characters/{id}/asi-choice
    /// Submit an ASI (ability score increase) or feat choice for a level-up milestone.
    pub async fn post_asi_choice(
        &self,
        character_id: Uuid,
        req: &AsiChoiceRequest,
    ) -> Result<Character, ApiError> {
        let resp = self
            .auth_post(&format!("/characters/{character_id}/asi-choice"))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    /// GET /characters/{id}/progression
    /// Get full progression manifest containing decision points for level 1-20.
    pub async fn get_progression_manifest(
        &self,
        character_id: Uuid,
    ) -> Result<ProgressionManifest, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/progression"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    /// POST /progression/preview
    /// Stateless progression preview of decision points for a class/level list.
    pub async fn preview_progression(
        &self,
        req: &crate::models::character::ProgressionPreviewRequest,
    ) -> Result<crate::models::character::ProgressionPreviewResponse, ApiError> {
        let resp = self
            .auth_post("/progression/preview")
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    /// GET /characters/{id}/weapon-masteries
    /// List a character's weapon masteries (id, mastery_name, source_level, ...).
    pub async fn get_weapon_masteries(
        &self,
        character_id: Uuid,
    ) -> Result<Vec<serde_json::Value>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/weapon-masteries"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    /// GET /characters/{id}/optional-features
    /// Invocations and metamagic the character has picked.
    pub async fn get_character_optional_features(
        &self,
        character_id: Uuid,
    ) -> Result<Vec<crate::models::character::CharacterOptionalFeature>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/optional-features"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    /// PUT /characters/{id}/weapon-masteries
    /// Replace weapon masteries for a character.
    #[allow(dead_code)]
    pub async fn set_weapon_masteries(
        &self,
        character_id: Uuid,
        req: &crate::models::character::SetWeaponMasteriesRequest,
    ) -> Result<Vec<serde_json::Value>, ApiError> {
        let resp = self
            .auth_put(&format!("/characters/{character_id}/weapon-masteries"))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    // ── Character Classes ──

    /// GET /characters/{id}/classes — list all classes for a character with subclass info.
    pub async fn get_character_classes(
        &self,
        character_id: Uuid,
    ) -> Result<Vec<CharacterClassResponse>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/classes"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    // ── Multiclass ──

    /// POST /characters/{id}/classes — add a new class (multiclass).
    /// Returns the updated Character object.
    pub async fn add_character_class(
        &self,
        character_id: Uuid,
        req: &AddCharacterClassRequest,
    ) -> Result<Character, ApiError> {
        let resp = self
            .auth_post(&format!("/characters/{character_id}/classes"))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    /// PATCH /characters/{id}/classes/{class_id} — update level and/or subclass.
    /// Returns the updated Character object.
    pub async fn patch_character_class(
        &self,
        character_id: Uuid,
        class_id: i32,
        req: &PatchCharacterClassRequest,
    ) -> Result<Character, ApiError> {
        let resp = self
            .auth_patch(&format!("/characters/{character_id}/classes/{class_id}"))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    // ── Death Saves ──

    pub async fn patch_death_saves(
        &self,
        character_id: Uuid,
        successes: i32,
        failures: i32,
    ) -> Result<Character, ApiError> {
        let resp = self
            .auth_patch(&format!("/characters/{character_id}/death-saves"))
            .json(&json!({ "successes": successes, "failures": failures }))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    // ── Resting ──

    pub async fn long_rest(&self, character_id: Uuid) -> Result<Character, ApiError> {
        let resp = self
            .auth_post(&format!("/characters/{character_id}/long-rest"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn short_rest(&self, character_id: Uuid) -> Result<Character, ApiError> {
        let resp = self
            .auth_post(&format!("/characters/{character_id}/short-rest"))
            // Hit dice are spent one by one with `h`, so the rest itself
            // neither spends dice nor heals.
            .json(&json!({ "healing": "none" }))
            .send()
            .await?;
        let rest: crate::models::character::ShortRestResponse = self.handle_response(resp).await?;
        Ok(rest.character)
    }

    /// GET /characters/{id}/resources. Servers before this endpoint answer 404.
    pub async fn get_resource_pools(
        &self,
        character_id: Uuid,
    ) -> Result<Vec<ResourcePool>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/resources"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    /// GET /characters/{id}/conditions. Servers before this endpoint answer 404.
    pub async fn get_conditions(&self, character_id: Uuid) -> Result<ConditionsAnswer, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/conditions"))
            .send()
            .await?;
        let body: ConditionsBody = self.handle_response(resp).await?;
        Ok(body.into())
    }

    /// PUT /characters/{id}/conditions. The list and the Exhaustion level sent
    /// replace the saved ones; what the server keeps is returned. Servers from
    /// before the level answer without it.
    pub async fn put_conditions(
        &self,
        character_id: Uuid,
        conditions: &[String],
        exhaustion: i32,
    ) -> Result<ConditionsAnswer, ApiError> {
        let resp = self
            .auth_put(&format!("/characters/{character_id}/conditions"))
            .json(&json!({ "conditions": conditions, "exhaustion": exhaustion }))
            .send()
            .await?;
        let body: ConditionsBody = self.handle_response(resp).await?;
        Ok(body.into())
    }

    /// GET /characters/{id}/concentration. Servers before this endpoint answer 404.
    pub async fn get_concentration(&self, character_id: Uuid) -> Result<Option<i32>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/concentration"))
            .send()
            .await?;
        let body: ConcentrationBody = self.handle_response(resp).await?;
        Ok(body.spell_id)
    }

    /// PUT /characters/{id}/concentration. `None` is sent as `null`, which stops
    /// the concentration; the spell the server kept is returned.
    pub async fn put_concentration(
        &self,
        character_id: Uuid,
        spell_id: Option<i32>,
    ) -> Result<Option<i32>, ApiError> {
        let resp = self
            .auth_put(&format!("/characters/{character_id}/concentration"))
            .json(&json!({ "spell_id": spell_id }))
            .send()
            .await?;
        let body: ConcentrationBody = self.handle_response(resp).await?;
        Ok(body.spell_id)
    }

    pub async fn patch_resource_uses(
        &self,
        character_id: Uuid,
        resource_name: &str,
        uses_remaining: i32,
        reset_on: &str,
    ) -> Result<(), ApiError> {
        let resp = self
            .auth_patch(&format!(
                "/characters/{character_id}/resources/{}",
                encode_path_segment(resource_name)
            ))
            .json(&json!({ "uses_remaining": uses_remaining, "reset_on": reset_on }))
            .send()
            .await?;

        if resp.status().is_success() {
            Ok(())
        } else {
            self.handle_response::<()>(resp).await
        }
    }

    // ── Proficiencies ──

    pub async fn get_proficiencies(
        &self,
        character_id: Uuid,
    ) -> Result<Vec<CharacterProficiency>, ApiError> {
        let resp = self
            .auth_get(&format!("/characters/{character_id}/proficiencies"))
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn add_proficiency(
        &self,
        character_id: Uuid,
        req: &AddProficiencyRequest,
    ) -> Result<CharacterProficiency, ApiError> {
        let resp = self
            .auth_post(&format!("/characters/{character_id}/proficiencies"))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn patch_proficiency(
        &self,
        character_id: Uuid,
        prof_id: i32,
        req: &PatchProficiencyRequest,
    ) -> Result<CharacterProficiency, ApiError> {
        let resp = self
            .auth_patch(&format!(
                "/characters/{character_id}/proficiencies/{prof_id}"
            ))
            .json(req)
            .send()
            .await?;
        self.handle_response(resp).await
    }

    pub async fn delete_proficiency(
        &self,
        character_id: Uuid,
        prof_id: i32,
    ) -> Result<(), ApiError> {
        let resp = self
            .auth_delete(&format!(
                "/characters/{character_id}/proficiencies/{prof_id}"
            ))
            .send()
            .await?;
        self.handle_empty_response(resp).await
    }
}

/// What the server keeps for a character's conditions.
#[derive(Debug, Clone, PartialEq)]
pub struct ConditionsAnswer {
    pub conditions: Vec<String>,
    /// The Exhaustion level, when the server keeps it.
    pub exhaustion: Option<i32>,
}

/// The body of `GET` and `PUT /characters/{id}/conditions`.
#[derive(serde::Deserialize)]
struct ConditionsBody {
    #[serde(default)]
    conditions: Vec<String>,
    #[serde(default)]
    exhaustion: Option<i32>,
}

impl From<ConditionsBody> for ConditionsAnswer {
    fn from(body: ConditionsBody) -> Self {
        Self {
            conditions: body.conditions,
            exhaustion: body.exhaustion,
        }
    }
}

/// The body of `GET` and `PUT /characters/{id}/concentration`.
#[derive(serde::Deserialize)]
struct ConcentrationBody {
    #[serde(default)]
    spell_id: Option<i32>,
}

/// Percent-encodes every byte except ASCII letters, digits, `-`, `_`, `.` and
/// `~`, so a counter name with `/`, `?` or `#` stays one path segment.
fn encode_path_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::encode_path_segment;

    #[test]
    fn counter_names_are_percent_encoded() {
        assert_eq!(encode_path_segment("Fire/Ice? #1"), "Fire%2FIce%3F%20%231");
        assert_eq!(encode_path_segment("Rage-x_y.z~"), "Rage-x_y.z~");
    }
}
