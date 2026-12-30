use crate::Core;
use crate::models::character::{AddSpellRequest, CharacterSpell, UpdateSpellRequest};
use crate::models::compendium::Spell;

impl Core {
    /// The character's spells sorted by level then name. `filter` keeps one
    /// spell level, 0 for cantrips.
    pub fn char_spells_filtered(&self, filter: Option<i32>) -> Vec<&CharacterSpell> {
        let mut entries: Vec<(i32, String, &CharacterSpell)> = self
            .char_spells
            .iter()
            .filter_map(|cs| {
                let spell = self.all_spells.iter().find(|s| s.id == cs.spell_id)?;
                if let Some(lvl) = filter
                    && spell.level != lvl
                {
                    return None;
                }
                Some((spell.level, spell.name.clone(), cs))
            })
            .collect();

        // Sort by level (ascending), then name (ascending)
        entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        entries.into_iter().map(|(_, _, cs)| cs).collect()
    }

    /// Returns whether the spell was removed. `entry_id` tells two entries of
    /// one spell apart.
    pub fn remove_spell(&mut self, spell_id: i32, entry_id: Option<i64>) -> bool {
        let character_id = match &self.active_character {
            Some(c) => c.id,
            None => return false,
        };

        let rt = self.rt.clone();
        let result = match entry_id {
            Some(id) => rt.block_on(self.client.remove_spell_entry(character_id, id)),
            None => rt.block_on(self.client.remove_spell(character_id, spell_id)),
        };
        match result {
            Ok(()) => {
                // Find and remove from the main list
                if let Some(pos) = self
                    .char_spells
                    .iter()
                    .position(|s| s.spell_id == spell_id && s.id == entry_id)
                {
                    self.char_spells.remove(pos);
                }
                if !self.char_spells.iter().any(|s| s.spell_id == spell_id) {
                    self.spell_sources.remove(&spell_id);
                    // Its `z` key is gone with its last row, so the concentration stops here.
                    if self.concentrating_on == Some(spell_id) {
                        let saved = match self.active_character.as_ref().map(|c| c.id) {
                            Some(id) => self.save_concentration(id, None),
                            None => Ok(()),
                        };
                        self.status_msg = match saved {
                            Ok(()) => "Spell removed".to_string(),
                            Err(e) => format!("Spell removed, but concentration not saved: {e}"),
                        };
                        return true;
                    }
                }
                self.status_msg = "Spell removed".to_string();
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to remove spell: {e}");
                false
            }
        }
    }

    pub fn toggle_spell_prepared(&mut self, spell_id: i32, entry_id: Option<i64>) {
        let character_id = match &self.active_character {
            Some(c) => c.id,
            None => return,
        };

        let Some(spell) = self
            .char_spells
            .iter()
            .find(|s| s.spell_id == spell_id && s.id == entry_id)
        else {
            return;
        };
        if self.is_always_prepared(spell) {
            self.status_msg = "This spell is always prepared.".to_string();
            return;
        }
        let new_prepared = !spell.is_prepared;

        let req = UpdateSpellRequest {
            is_prepared: new_prepared,
        };

        let rt = self.rt.clone();
        let result = match entry_id {
            Some(id) => rt.block_on(self.client.update_spell_entry(character_id, id, &req)),
            None => rt.block_on(self.client.update_spell(character_id, spell_id, &req)),
        };
        match result {
            Ok(updated) => {
                // Update in the main list
                if let Some(pos) = self
                    .char_spells
                    .iter()
                    .position(|s| s.spell_id == spell_id && s.id == entry_id)
                {
                    self.char_spells[pos] = updated;
                }

                self.status_msg = if new_prepared {
                    "Spell prepared".to_string()
                } else {
                    "Spell unprepared".to_string()
                };
            }
            Err(e) => {
                self.status_msg = format!("Failed to update spell: {e}");
            }
        }
    }

    /// Always prepared through a class, subclass, feat or species feature.
    pub fn is_always_prepared(&self, cs: &CharacterSpell) -> bool {
        cs.always_prepared
            || self
                .spell_sources
                .get(&cs.spell_id)
                .is_some_and(|source| source != "Spellbook")
    }

    /// What granted this spell, as shown in the Source column.
    pub fn spell_source_label(&self, cs: &CharacterSpell) -> String {
        let class_name = cs.source_class_id.and_then(|id| {
            self.classes
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.name.clone())
        });
        let label = match cs.source_type.as_str() {
            "class" => class_name,
            "subclass" => self
                .char_class_sections
                .iter()
                .find(|s| Some(&s.class_name) == class_name.as_ref())
                .map(|s| s.subclass_name.clone())
                .filter(|name| !name.is_empty())
                .or(class_name),
            "feat" => cs.source_feat_id.map(|id| self.feat_name(id)),
            "optional_feature" => self
                .optional_features
                .iter()
                .find(|f| Some(f.id) == cs.source_optional_feature_id)
                .map(|f| f.name.clone())
                .or(class_name),
            "species" => Some(if self.char_subrace_name.is_empty() {
                self.char_race_name.clone()
            } else {
                self.char_subrace_name.clone()
            }),
            _ => None,
        };
        label
            .or_else(|| {
                self.spell_sources
                    .get(&cs.spell_id)
                    .filter(|source| *source != "Spellbook")
                    .cloned()
            })
            .or_else(|| match self.multiclass_spell_stats().as_slice() {
                [(name, ..)] => Some(casting_name(name)),
                _ => None,
            })
            // Added by hand while several classes cast spells.
            .unwrap_or_else(|| "Manual".to_string())
    }

    /// Everything the character casts spells through: classes, the species
    /// lineage and Magic Initiate, each with its ability key if known.
    pub fn spellcasting_sources(&self) -> Vec<(String, Option<&'static str>)> {
        use crate::models::rules::ability_key;

        let mut sources: Vec<(String, Option<&'static str>)> =
            if self.active_sheet_spellcasting.is_empty() {
                self.multiclass_spell_stats()
                    .into_iter()
                    .map(|(name, ..)| {
                        let ability = self
                            .classes_taken()
                            .into_iter()
                            .find(|(class, _)| class.name == name)
                            .and_then(|(class, _)| class.spellcasting_ability.as_deref())
                            .and_then(ability_key);
                        (name, ability)
                    })
                    .collect()
            } else {
                self.active_sheet_spellcasting
                    .iter()
                    .map(|s| (casting_name(&s.class_name), ability_key(&s.ability)))
                    .collect()
            };
        if let Some(lineage) = &self.char_race_lineage
            && let Some(ability) = &lineage.spellcasting_ability
        {
            sources.push((lineage.lineage_name.clone(), ability_key(ability)));
        }
        for feat in &self.char_feats {
            let name = self.feat_name(feat.feat_id);
            if name.starts_with("Magic Initiate") {
                let ability = feat.chosen_ability.as_deref().and_then(ability_key);
                sources.push((name, ability));
            }
        }
        sources
    }

    /// (attack bonus, save DC) for spells cast with `ability`.
    pub fn ability_cast_stats(&self, ability: &str) -> Option<(i32, i32)> {
        let character = self.active_character.as_ref()?;
        let prof = self.active_proficiency_bonus.unwrap_or_else(|| {
            crate::models::rules::proficiency_bonus(self.active_total_level.unwrap_or(1))
        });
        let attack = prof + character.ability_modifier(ability);
        Some((attack, 8 + attack))
    }

    /// (attack bonus, save DC) this spell is cast with.
    pub fn spell_cast_stats(&self, cs: &CharacterSpell) -> Option<(i32, i32)> {
        if cs.source_class_id.is_some()
            && let Some(s) = self
                .active_sheet_spellcasting
                .iter()
                .find(|s| s.class_id == cs.source_class_id)
        {
            return Some((s.attack_bonus, s.save_dc));
        }
        let stats = self.multiclass_spell_stats();
        if matches!(
            cs.source_type.as_str(),
            "class" | "subclass" | "optional_feature"
        ) && let Some(class) = self
            .classes
            .iter()
            .find(|c| Some(c.id) == cs.source_class_id)
            && let Some((_, _, attack, dc)) = stats.iter().find(|(name, ..)| *name == class.name)
        {
            return Some((*attack, *dc));
        }
        if cs.source_type == "species"
            && let Some(ability) = self
                .char_race_lineage
                .as_ref()
                .and_then(|l| l.spellcasting_ability.as_deref())
        {
            return self.ability_cast_stats(ability);
        }
        if cs.source_type == "feat"
            && let Some(ability) = self
                .char_feats
                .iter()
                .find(|f| Some(f.feat_id) == cs.source_feat_id)
                .and_then(|f| f.chosen_ability.as_deref())
                .and_then(crate::models::rules::ability_key)
        {
            return self.ability_cast_stats(ability);
        }
        stats.first().map(|(_, _, attack, dc)| (*attack, *dc))
    }

    /// Leveled spells the player prepared, always-prepared ones left out.
    pub fn prepared_spell_count(&self) -> usize {
        self.char_spells
            .iter()
            .filter(|cs| cs.is_prepared && !self.is_always_prepared(cs))
            .filter(|cs| {
                self.all_spells
                    .iter()
                    .any(|s| s.id == cs.spell_id && s.level > 0)
            })
            .count()
    }

    /// How many spells the character can prepare across its classes. `None`
    /// when one of them has no known limit (a casting subclass).
    pub fn prepared_spell_limit(&self) -> Option<i32> {
        self.multiclass_spell_stats()
            .iter()
            .map(|(name, modifier, _, _)| {
                let (cc, class) = self.char_classes.iter().find_map(|cc| {
                    let class = self.classes.iter().find(|c| c.id == cc.class_id)?;
                    (class.name == *name).then_some((cc, class))
                })?;
                class.spellcasting_ability.as_ref()?;
                Some(class.prepared_spells_at(cc.level).unwrap_or_else(|| {
                    crate::models::rules::max_prepared_spells(name, cc.level, *modifier)
                }))
            })
            .try_fold(0, |sum, limit| Some(sum + limit?))
            .filter(|&limit| limit > 0)
    }

    /// Returns whether the spell was added.
    pub fn add_spell(&mut self, spell_id: i32) -> bool {
        let character_id = match &self.active_character {
            Some(c) => c.id,
            None => return false,
        };

        let req = AddSpellRequest {
            spell_id,
            is_prepared: Some(false),
        };

        let rt = self.rt.clone();
        match rt.block_on(self.client.add_spell(character_id, &req)) {
            Ok(char_spell) => {
                self.char_spells.push(char_spell);
                self.spell_sources.insert(spell_id, "Spellbook".to_string());
                self.status_msg = "Spell added!".to_string();
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to add spell: {e}");
                false
            }
        }
    }

    pub fn filtered_spells(&self, search: &str) -> Vec<&Spell> {
        let search = search.to_lowercase();
        let always_prepared = self.always_prepared_spell_ids();

        self.all_spells
            .iter()
            .filter(|s| {
                if always_prepared.contains(&s.id) {
                    return false;
                }
                search.is_empty() || s.name.to_lowercase().contains(&search)
            })
            .take(50)
            .collect()
    }
}

/// The sheet names a casting subclass "Fighter (Eldritch Knight)"; the
/// subclass is the part that casts.
fn casting_name(name: &str) -> String {
    match name.split_once(" (") {
        Some((_, subclass)) => subclass.trim_end_matches(')').to_string(),
        None => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::character::CharacterSpell;
    use crate::sheet::combat::condition_tests::{
        Route, character_route, concentration_route, core_for, routed_server,
    };
    use std::sync::mpsc::Receiver;
    use uuid::Uuid;

    fn spell_row(spell_id: i32) -> CharacterSpell {
        CharacterSpell {
            spell_id,
            is_prepared: true,
            ..Default::default()
        }
    }

    fn delete_route(id: Uuid, spell_id: i32) -> Route {
        (
            format!("DELETE /api/v1/characters/{id}/spells/{spell_id}"),
            200,
            String::new(),
        )
    }

    /// A sheet that concentrates on spell 7 and has spells 7 and 8, with the
    /// given extra routes for the server.
    fn concentrating_on_seven(
        id: Uuid,
        extra: Vec<Route>,
    ) -> (Core, tokio::runtime::Runtime, Receiver<(String, String)>) {
        let mut routes = vec![
            character_route(id),
            concentration_route("GET", id, 200, r#"{"spell_id":7}"#),
        ];
        routes.extend(extra);
        let (url, sent) = routed_server(routes);
        let (mut core, rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        core.char_spells = vec![spell_row(7), spell_row(8)];
        (core, rt, sent)
    }

    #[test]
    fn removing_the_last_row_of_the_spell_stops_its_concentration() {
        let id = Uuid::new_v4();
        let (mut core, _rt, sent) = concentrating_on_seven(
            id,
            vec![
                delete_route(id, 7),
                concentration_route("PUT", id, 200, r#"{"spell_id":null}"#),
            ],
        );
        assert!(core.remove_spell(7, None));
        assert_eq!(core.concentrating_on, None);
        assert_eq!(core.status_msg, "Spell removed");
        let (_, body) = sent
            .try_iter()
            .find(|(request, _)| request.starts_with("PUT"))
            .expect("the concentration was saved");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"spell_id": null})
        );
    }

    #[test]
    fn removing_another_spell_keeps_the_concentration() {
        let id = Uuid::new_v4();
        let (mut core, _rt, sent) = concentrating_on_seven(id, vec![delete_route(id, 8)]);
        assert!(core.remove_spell(8, None));
        assert_eq!(core.concentrating_on, Some(7));
        assert!(
            !sent
                .try_iter()
                .any(|(request, _)| request.starts_with("PUT"))
        );
    }

    #[test]
    fn a_failed_stop_keeps_the_spell_removed_and_says_so() {
        let id = Uuid::new_v4();
        let (mut core, _rt, _sent) = concentrating_on_seven(
            id,
            vec![
                delete_route(id, 7),
                concentration_route("PUT", id, 400, "unknown spell: x"),
            ],
        );
        assert!(core.remove_spell(7, None));
        assert!(!core.char_spells.iter().any(|s| s.spell_id == 7));
        assert_eq!(core.concentrating_on, Some(7));
        assert!(
            core.status_msg
                .starts_with("Spell removed, but concentration not saved:"),
            "{}",
            core.status_msg
        );
    }
}
