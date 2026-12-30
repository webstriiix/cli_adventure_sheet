use crate::Core;
use crate::models::character::{AsiChoiceRequest, Character};
use crate::models::compendium::Feat;
use crate::models::{DecisionPointChoice, DecisionStatus};

impl Core {
    /// Spend (`change` 1) or recover (-1) a use of the feat at `index`.
    pub fn expend_feat(&mut self, index: usize, change: i32) {
        let character_id = match &self.active_character {
            Some(c) => c.id,
            None => return,
        };

        let Some(mut feat) = self.char_feats.get(index).cloned() else {
            return;
        };
        let max = feat.uses_max.unwrap_or(0);
        if max == 0 {
            self.status_msg = "This feature has no limited uses".to_string();
            return;
        }

        let rem = feat.uses_remaining.unwrap_or(0);
        let new_uses = (rem - change).clamp(0, max);
        if new_uses == rem {
            return;
        }

        feat.uses_remaining = Some(new_uses);
        let compendium_feat_id = feat.feat_id; // Feat ID (Compendium)

        // Optimistically update UI
        self.char_feats[index] = feat.clone();
        self.status_msg = if change > 0 {
            "Feature used".to_string()
        } else {
            "Feature uses recovered".to_string()
        };

        // Persist to API
        let rt = self.rt.clone();
        let _ = rt.block_on(self.client.patch_feature_uses(
            character_id,
            compendium_feat_id,
            new_uses,
        ));
    }

    /// Returns whether the feat at `index` was removed.
    pub fn remove_feat(&mut self, index: usize) -> bool {
        let Some(character_id) = self.active_character.as_ref().map(|c| c.id) else {
            return false;
        };
        let Some(feat) = self.char_feats.get(index) else {
            return false;
        };
        let compendium_feat_id = feat.feat_id;

        let rt = self.rt.clone();
        match rt.block_on(self.client.remove_feat(character_id, compendium_feat_id)) {
            Ok(()) => {
                self.char_feats.remove(index);
                // The server recounts max HP when a feat goes. If the copy cannot
                // be fetched, the one kept here stays.
                if let Ok(fresh) = rt.block_on(self.client.get_character(character_id)) {
                    self.active_character = Some(fresh);
                }
                self.status_msg = "Feat removed".to_string();
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to remove feat: {e}");
                false
            }
        }
    }

    /// Raise two abilities by 1, as positions in the usual order from
    /// Strength to Charisma. Returns whether it was saved.
    pub fn choose_asi(&mut self, ability_a: usize, ability_b: usize) -> bool {
        let char_id = self
            .builder
            .draft_id
            .or_else(|| self.active_character.as_ref().map(|c| c.id));
        let Some(char_id) = char_id else {
            return false;
        };

        let ability_keys = ["str", "dex", "con", "int", "wis", "cha"];
        let mut increases: std::collections::HashMap<String, i32> =
            std::collections::HashMap::new();

        // Only mode: +1/+1 to two abilities
        *increases
            .entry(ability_keys[ability_a].to_string())
            .or_insert(0) += 1;
        *increases
            .entry(ability_keys[ability_b].to_string())
            .or_insert(0) += 1;

        // The level the ASI was gained at: the character's real level (sum
        // of the class levels), not the XP-implied one.
        let lvl = self.builder.progression_slot_level.unwrap_or_else(|| {
            self.active_total_level
                .or_else(|| self.active_character.as_ref().map(|c| c.level_from_xp()))
                .unwrap_or(self.builder.level)
        });
        let req = AsiChoiceRequest {
            bump_str: increases.get("str").copied(),
            bump_dex: increases.get("dex").copied(),
            bump_con: increases.get("con").copied(),
            bump_int: increases.get("int").copied(),
            bump_wis: increases.get("wis").copied(),
            bump_cha: increases.get("cha").copied(),
            feat_id: None,
            source_type: None,
            gained_at_level: Some(lvl),
            class_id: None,
        };

        let rt = self.rt.clone();
        match rt.block_on(self.client.post_asi_choice(char_id, &req)) {
            Ok(updated_char) => {
                let label = format!(
                    "+1 {} and +1 {}",
                    crate::models::rules::ABILITY_NAMES[ability_a],
                    crate::models::rules::ABILITY_NAMES[ability_b],
                );
                self.active_character = Some(updated_char);

                // The level the ASI was gained at: the character's real level (sum
                // of the class levels), not the XP-implied one.
                let lvl = self.builder.progression_slot_level.unwrap_or_else(|| {
                    self.active_total_level
                        .or_else(|| self.active_character.as_ref().map(|c| c.level_from_xp()))
                        .unwrap_or(self.builder.level)
                });
                self.builder.asi_choices.insert(lvl, label.clone());

                if let Some(ref mut manifest) = self.builder.progression_manifest
                    && let Some(dp) = manifest
                        .decision_points
                        .iter_mut()
                        .find(|dp| dp.level == lvl && dp.choice_type == "asi")
                {
                    dp.status = DecisionStatus::Complete;
                    dp.current_choices = vec![DecisionPointChoice {
                        id: "asi".to_string(),
                        description: label.clone(),
                    }];
                }

                self.refresh_progression_manifest();

                self.status_msg = format!("ASI applied: {}", label);
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to apply ASI: {e}");
                false
            }
        }
    }

    /// Take a feat instead of raising abilities. Returns whether it was saved.
    pub fn choose_asi_feat(&mut self, feat_id: i32) -> bool {
        let char_id = self
            .builder
            .draft_id
            .or_else(|| self.active_character.as_ref().map(|c| c.id));
        let Some(char_id) = char_id else {
            return false;
        };

        // The level the ASI was gained at: the character's real level (sum
        // of the class levels), not the XP-implied one.
        let lvl = self.builder.progression_slot_level.unwrap_or_else(|| {
            self.active_total_level
                .or_else(|| self.active_character.as_ref().map(|c| c.level_from_xp()))
                .unwrap_or(self.builder.level)
        });
        let req = AsiChoiceRequest {
            bump_str: None,
            bump_dex: None,
            bump_con: None,
            bump_int: None,
            bump_wis: None,
            bump_cha: None,
            feat_id: Some(feat_id),
            source_type: Some(self.char_class_name.clone()),
            gained_at_level: Some(lvl),
            class_id: None,
        };

        let rt = self.rt.clone();
        match rt.block_on(self.client.post_asi_choice(char_id, &req)) {
            Ok(updated_char) => {
                let name = self.feat_name(feat_id);
                self.active_character = Some(updated_char);
                // Refresh feats list
                if let Ok(feats) = rt.block_on(self.client.get_feats(char_id)) {
                    self.char_feats = feats;
                }

                if let Some(ref mut manifest) = self.builder.progression_manifest
                    && let Some(dp) = manifest
                        .decision_points
                        .iter_mut()
                        .find(|dp| dp.level == lvl && dp.choice_type == "asi")
                {
                    dp.status = DecisionStatus::Complete;
                    dp.current_choices = vec![DecisionPointChoice {
                        id: feat_id.to_string(),
                        description: name.clone(),
                    }];
                }

                self.refresh_progression_manifest();

                self.status_msg = format!("Feat chosen: {name}");
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to apply feat choice: {e}");
                false
            }
        }
    }

    /// Returns ASI/Feat levels for the given class name (D&D 5e rules).
    pub fn asi_levels_for_class(class_name: &str) -> &'static [i32] {
        match class_name.to_lowercase().as_str() {
            "fighter" => &[4, 6, 8, 12, 14, 16, 19],
            "rogue" => &[4, 8, 10, 12, 16, 19],
            _ => &[4, 8, 12, 16, 19],
        }
    }

    /// Filter feats by search string and optionally by character prerequisites.
    pub fn filtered_feats(&self, search: &str, character: Option<Character>) -> Vec<&Feat> {
        let search = search.to_lowercase();
        self.all_feats
            .iter()
            .filter(|f| search.is_empty() || f.name.to_lowercase().contains(&search))
            .filter(|f| {
                let Some(ref ch) = character else {
                    return true;
                };
                Self::feat_prereqs_met(f, ch, self.active_total_level.unwrap_or(1))
            })
            .take(100)
            .collect()
    }

    /// Check if character meets feat prerequisites. `total_level` is the
    /// character's real level (sum of the class levels); the XP-implied level
    /// must not be used here.
    pub fn feat_prereqs_met(feat: &Feat, ch: &Character, total_level: i32) -> bool {
        let prereqs = match &feat.prerequisite {
            Some(p) => p,
            None => return true, // no prereqs — always available
        };

        let arr = match prereqs.as_array() {
            Some(a) => a,
            None => return true,
        };

        // All prerequisite objects must be satisfied (AND logic across items in the array)
        for prereq in arr {
            // Ability score minimum: {"ability": [{"str": 13}]}
            if let Some(ability_arr) = prereq.get("ability").and_then(|v| v.as_array()) {
                for ab in ability_arr {
                    for key in ["str", "dex", "con", "int", "wis", "cha"] {
                        if let Some(req_val) = ab.get(key).and_then(|v| v.as_i64())
                            && crate::models::rules::ch_ability_score(ch, key) < req_val as i32
                        {
                            return false;
                        }
                    }
                }
            }

            // Level prerequisite: {"level": 4}
            if let Some(req_level) = prereq.get("level").and_then(|v| v.as_i64()) {
                // The character's real level (sum of the class levels), not
                // the XP-implied one.
                if total_level < req_level as i32 {
                    return false;
                }
            }
            // Other prereq types (campaign, class, race) are not filtered out —
            // we don't have enough context so we show the feat and let the player decide.
        }
        true
    }
}
