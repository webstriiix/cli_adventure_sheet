//! Saving what was typed on the edit screen of an existing character.

use uuid::Uuid;

use crate::Core;
use crate::models::UpdateCharacterRequest;
use crate::models::compendium::Race;
use crate::sheet::creature_size::race_sizes;

/// The new values of a character. A field that is not a number is `None`.
#[derive(Debug, Clone)]
pub struct CharacterEdit {
    pub character_id: Uuid,
    /// Total level and XP before the edit, to tell what was changed.
    pub old_level: i32,
    pub old_xp: i32,
    pub name: String,
    pub xp: i32,
    pub level: Option<i32>,
    pub max_hp: i32,
    pub current_hp: Option<i32>,
    pub temp_hp: Option<i32>,
    /// From Strength to Charisma.
    pub abilities: [Option<i32>; 6],
    pub inspiration: Option<bool>,
    pub size: String,
    pub race_id: Option<i32>,
    pub background_id: Option<i32>,
    pub class_id: i32,
    /// Save `subclass_id`. Otherwise the subclass stays as it is.
    pub choose_subclass: bool,
    pub subclass_id: Option<i32>,
}

/// What came of an edit. `Core::status_msg` has the message for the player.
#[derive(Debug, Clone, Default)]
pub struct EditOutcome {
    pub saved: bool,
    /// The class level is too low for a subclass, so it was left out.
    pub subclass_too_early: bool,
    /// The maximum HP that the new level gave.
    pub new_max_hp: Option<i32>,
}

/// Total level and XP to save, from what was there and what was typed.
///
/// XP only drives the level of a character whose level matches its XP. A
/// milestone or multiclass character keeps its level when XP changes, and
/// keeps its XP when the level changes.
fn resolve_level_and_xp(
    old_level: i32,
    old_xp: i32,
    typed_level: Option<i32>,
    typed_xp: i32,
) -> (i32, i32) {
    use crate::models::rules::{level_from_xp, xp_from_level};
    let typed_level = typed_level.map_or(old_level, |l| l.clamp(1, 20));
    let follows_xp = level_from_xp(old_xp) == old_level;
    if !follows_xp {
        (typed_level, typed_xp)
    } else if typed_level == old_level {
        (level_from_xp(typed_xp), typed_xp)
    } else if level_from_xp(typed_xp) == typed_level {
        (typed_level, typed_xp)
    } else {
        (typed_level, xp_from_level(typed_level))
    }
}

/// The size to save. A size that the newly picked species cannot have is
/// dropped; one the character already had with its species is kept.
pub fn size_after_edit(size: &str, race: Option<&Race>, original_race_id: Option<i32>) -> String {
    let sizes = race.map(race_sizes).unwrap_or_default();
    let species_changed = race.map(|r| r.id) != original_race_id;
    if species_changed && !sizes.is_empty() && !sizes.contains(&size) {
        return String::new();
    }
    size.to_string()
}

impl Core {
    /// Save an edit, with the class level that goes with a new total level.
    /// Queues the choices of a level-up in `level_up_queue`.
    pub fn save_character_edit(&mut self, edit: &CharacterEdit) -> EditOutcome {
        let mut outcome = EditOutcome::default();
        let old_level = edit.old_level;
        let (new_level, new_xp) = resolve_level_and_xp(old_level, edit.old_xp, edit.level, edit.xp);
        let class_id = edit.class_id;
        let id = edit.character_id;
        let level_changed = new_level != old_level;

        // The change goes to the picked class; the others keep their level. A
        // class the character does not have yet starts at the level of the XP.
        let old_class_level = self
            .char_classes
            .iter()
            .find(|cc| cc.class_id == class_id)
            .map(|cc| cc.level)
            .unwrap_or_else(|| crate::models::rules::level_from_xp(edit.old_xp));
        let class_level = old_class_level + new_level - old_level;
        if class_level < 1 {
            self.status_msg = format!(
                "Level {new_level} is too low: the other classes already have {} levels.",
                old_level - old_class_level
            );
            return outcome;
        }

        let auto_max_hp = if new_level != old_level {
            let con = edit.abilities[2].unwrap_or(10);
            let con_mod = (con - 10).div_euclid(2);
            let hit_die = self
                .classes
                .iter()
                .find(|c| c.id == class_id)
                .map(|c| c.hit_die)
                .unwrap_or(8);
            // Add or remove (hit_die/2 + 1 + con_mod) per level delta
            let per_level = hit_die / 2 + 1 + con_mod;
            let level_delta = new_level - old_level;
            Some((edit.max_hp + per_level * level_delta).max(1))
        } else {
            None
        };
        let computed_max_hp = auto_max_hp.unwrap_or(edit.max_hp);

        // Determine the subclass gate level from class data (default 3 for all 5.5e classes).
        let subclass_gate = self
            .class_detail
            .as_ref()
            .and_then(|d| {
                d.features
                    .iter()
                    .find(|f| f.is_subclass_gate)
                    .map(|f| f.level)
            })
            .unwrap_or(3);

        // Only include subclass_id if the user has an explicit selection AND the character
        // meets the gate level. If they're too low, force None and tell them why.
        let mut subclass_level_warning: Option<String> = None;
        let subclass_id: Option<i32> = if edit.choose_subclass {
            if class_level >= subclass_gate {
                edit.subclass_id
            } else {
                // Below the gate — block the selection silently and warn on save.
                outcome.subclass_too_early = true;
                subclass_level_warning = Some(format!(
                    "Subclass not applied: {} subclass unlocks at level {} (you are level {}).",
                    self.char_class_name, subclass_gate, class_level
                ));
                None
            }
        } else {
            None
        };

        let req = UpdateCharacterRequest {
            name: edit.name.clone(),
            // Sent only for a deliberate change of the primary class.
            class_id: (class_id != self.active_class_id).then_some(class_id),
            // The backend checks the subclass against the class level, so
            // with a new level it goes with the PATCH below instead.
            subclass_id: subclass_id.filter(|_| !level_changed),
            experience_pts: Some(new_xp),
            max_hp: computed_max_hp,
            current_hp: edit.current_hp,
            temp_hp: edit.temp_hp,
            strength: edit.abilities[0].unwrap_or_default(),
            dexterity: edit.abilities[1].unwrap_or_default(),
            constitution: edit.abilities[2].unwrap_or_default(),
            intelligence: edit.abilities[3].unwrap_or_default(),
            wisdom: edit.abilities[4].unwrap_or_default(),
            charisma: edit.abilities[5].unwrap_or_default(),
            inspiration: edit.inspiration,
            race_id: edit.race_id,
            subrace_id: None,
            background_id: edit.background_id,
            notes: None,
            death_saves_successes: None,
            death_saves_failures: None,
            cp: None,
            sp: None,
            ep: None,
            gp: None,
            pp: None,
            languages: None,
            size: Some(edit.size.clone()),
        };

        let rt = self.rt.clone();
        // Log update payload for debugging level-up saves
        if let Ok(payload) = serde_json::to_string_pretty(&req) {
            crate::utils::logs::append(
                "draft_payload.log",
                &format!("UPDATE /characters/{id} => {payload}"),
            );
        }

        match rt.block_on(self.client.update_character(id, &req)) {
            Ok(updated) => {
                // Update active character if editing the currently viewed one
                if self.active_character.as_ref().map(|c| c.id) == Some(updated.id) {
                    self.char_race_name = updated
                        .race_id
                        .and_then(|rid| self.races.iter().find(|r| r.id == rid))
                        .map(|r| r.name.clone())
                        .unwrap_or_else(|| "Unknown".to_string());
                    self.char_bg_name = updated
                        .background_id
                        .and_then(|bid| self.backgrounds.iter().find(|b| b.id == bid))
                        .map(|b| b.name.clone())
                        .unwrap_or_else(|| "Unknown".to_string());
                    if let Some(cls) = self.classes.iter().find(|c| c.id == class_id) {
                        self.char_class_name = cls.name.clone();
                        self.active_class_id = cls.id;
                    }
                    // Only a maximum worked out here differs from what was typed
                    if auto_max_hp.is_some() {
                        outcome.new_max_hp = Some(updated.max_hp);
                    }

                    // Update local subclass state immediately
                    if let Some(cc) = self
                        .char_classes
                        .iter_mut()
                        .find(|cc| cc.class_id == class_id)
                        && subclass_id.is_some()
                    {
                        cc.subclass_id = subclass_id;
                    }
                    self.refresh_subclass_features();
                    self.persist_subclass_to_cache();

                    self.active_character = Some(updated);
                    self.refresh_derived_actions();

                    // Queue level-up prompts if level changed
                    if level_changed {
                        self.check_level_up_prompts(old_class_level, class_level);
                    }
                }

                // Patch the class record when the level changed so the backend
                // class levels add up to the level that was typed in.
                if level_changed {
                    let patch_req = crate::models::character::PatchCharacterClassRequest {
                        level: Some(class_level),
                        subclass_id,
                    };
                    if let Err(e) =
                        rt.block_on(self.client.patch_character_class(id, class_id, &patch_req))
                    {
                        self.status_msg = format!("Save failed: {e}");
                        return outcome;
                    }
                    // Sync local class level
                    if let Some(cc) = self
                        .char_classes
                        .iter_mut()
                        .find(|cc| cc.class_id == class_id)
                    {
                        cc.level = class_level;
                    }
                }

                self.status_msg = if let Some(warn) = subclass_level_warning {
                    format!("Saved! ⚠ {}", warn)
                } else {
                    "Saved!".to_string()
                };
                outcome.saved = true;
            }
            Err(e) => {
                self.status_msg = format!("Save failed: {e}");
            }
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_level_and_xp;

    #[test]
    fn saving_without_touching_level_or_xp_changes_neither() {
        assert_eq!(resolve_level_and_xp(8, 0, Some(8), 0), (8, 0));
        assert_eq!(resolve_level_and_xp(5, 6500, Some(5), 6500), (5, 6500));
        // An emptied Level field is not a request for level 1.
        assert_eq!(resolve_level_and_xp(8, 0, None, 0), (8, 0));
    }

    #[test]
    fn xp_does_not_move_a_level_that_does_not_follow_it() {
        assert_eq!(resolve_level_and_xp(8, 0, Some(8), 300), (8, 300));
        assert_eq!(resolve_level_and_xp(3, 64_000, Some(3), 0), (3, 0));
        // It still moves one that does.
        assert_eq!(resolve_level_and_xp(5, 6500, Some(5), 14_000), (6, 14_000));
    }

    #[test]
    fn a_typed_level_wins() {
        assert_eq!(resolve_level_and_xp(8, 0, Some(9), 0), (9, 0));
        assert_eq!(resolve_level_and_xp(5, 6500, Some(6), 6500), (6, 14_000));
        assert_eq!(resolve_level_and_xp(5, 6500, Some(99), 6500).0, 20);
    }
}
