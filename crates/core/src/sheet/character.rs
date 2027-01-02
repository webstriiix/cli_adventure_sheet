use uuid::Uuid;

use crate::ClassFeatureSection;
use crate::Core;
use crate::client::ApiError;
use crate::models::character::{Character, CharacterClass};
use crate::models::compendium::{ClassDetailResponse, ClassFeature, SubclassFeature};
use crate::refresh::{fetch_sheet, sheet_file};
use crate::utils::storage::{FullCharacterCache, UnsentNotes};

impl Core {
    /// Get the classes of `character` from the server, and the subclasses of the
    /// primary class, so that an edit starts from what is really saved.
    pub fn load_character_classes(&mut self, character: &Character) {
        let rt = self.rt.clone();
        if let Ok(classes) = rt.block_on(self.client.get_character_classes(character.id)) {
            self.char_classes = classes
                .iter()
                .map(|ccr| CharacterClass {
                    id: 0,
                    character_id: character.id,
                    class_id: ccr.class_id,
                    level: ccr.level,
                    is_primary: ccr.is_primary,
                    subclass_id: ccr.subclass_id,
                })
                .collect();

            // Sync active_class_id and try to pre-load class detail if there's a subclass
            if let Some(primary) = classes.iter().find(|cc| cc.is_primary) {
                self.active_class_id = primary.class_id;
                let (name, source) = self
                    .classes
                    .iter()
                    .find(|cl| cl.id == primary.class_id)
                    .map(|cl| (cl.name.clone(), cl.source_slug.clone()))
                    .unwrap_or_else(|| ("".to_string(), "".to_string()));

                if !name.is_empty()
                    && let Ok(detail) = rt.block_on(self.client.get_class_detail(&name, &source))
                {
                    self.class_detail = Some(detail);
                }
            }
        }
    }

    /// Load a character from the server and wait for it, so that the sheet
    /// shows what was just saved. The saved copy is only the fallback; to open
    /// a sheet without waiting, see [`Core::open_character`]. Returns whether
    /// there is a sheet to show.
    pub fn load_character_sheet(&mut self, character_id: Uuid) -> bool {
        // It may have read the character before the last change.
        self.cancel_sheet_refresh();
        let rt = self.rt.clone();
        let saved = self
            .storage
            .load_cache::<FullCharacterCache>(&sheet_file(character_id));

        let classes = self.class_refs();
        let fetched = rt.block_on(fetch_sheet(
            &self.client,
            character_id,
            &classes,
            saved.clone(),
        ));
        self.take_sheet(character_id, fetched, saved)
    }

    /// Show a sheet that was just fetched, or the saved copy when it failed.
    /// Returns whether there is a sheet to show.
    pub(crate) fn take_sheet(
        &mut self,
        character_id: Uuid,
        fetched: Result<FullCharacterCache, ApiError>,
        saved: Option<FullCharacterCache>,
    ) -> bool {
        match (fetched, saved) {
            (Ok(mut sheet), _) => {
                self.save_sheet(character_id, &mut sheet);
                self.apply_character_data(sheet);
                self.is_offline = false;
                self.status_msg = "Character sheet loaded.".into();
                self.send_unsent_notes();
                true
            }
            (Err(_), Some(saved)) => {
                self.apply_character_data(saved);
                self.is_offline = true;
                self.status_msg = "Loaded from local cache (Offline).".into();
                true
            }
            (Err(e), None) => {
                self.status_msg = format!("Failed to load character: {e}");
                false
            }
        }
    }

    /// Internal helper to populate the Core state with a character's data.
    pub(crate) fn apply_character_data(&mut self, cache: FullCharacterCache) {
        let c = cache.character;
        let first_class_id = c.class_id.unwrap_or(1);

        self.active_character = Some(c.clone());
        self.active_total_level = cache.total_level;
        self.active_proficiency_bonus = cache.proficiency_bonus;
        self.active_class_id = first_class_id;
        self.char_feats = cache.feats;
        self.char_spells = cache.spells;
        self.active_sheet_spellcasting = cache.spellcasting;
        self.char_spellcasting_slots = cache.spellcasting_slots;
        self.char_weapon_masteries = cache.weapon_masteries;
        self.char_inventory = cache.inventory;
        self.char_proficiencies = cache.proficiencies;
        self.char_actions = cache.actions;
        self.spent_uses = self.storage.load_spent_uses(c.id);
        self.resource_pools = cache.resource_pools;
        // Always this character's own list, never the one of the sheet before.
        self.conditions = cache.conditions;
        self.conditions_on_server = cache.conditions_on_server;
        self.exhaustion = cache.exhaustion;
        self.exhaustion_on_server = cache.exhaustion_on_server;
        self.concentrating_on = cache.concentration;
        self.concentration_on_server = cache.concentration_on_server;
        self.char_resources = cache.resources;
        self.class_detail = cache.class_detail;

        // Character level needed early for class initialization
        let char_level = cache
            .total_level
            .unwrap_or_else(|| crate::models::rules::level_from_xp(c.experience_pts));

        // UI State — restore char_classes from cache if available
        self.char_classes = if !cache.char_classes.is_empty() {
            cache.char_classes
        } else {
            vec![crate::models::character::CharacterClass {
                id: 0,
                character_id: c.id,
                class_id: c.class_id.unwrap_or(0),
                level: char_level,
                is_primary: true,
                subclass_id: None,
            }]
        };

        // Names
        self.char_race_name = self
            .races
            .iter()
            .find(|r| Some(r.id) == c.race_id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| "Unknown".into());

        // Active species lineage: prefer the 2024 lineage record, fall back to the
        // legacy 2014 subrace table.
        self.char_race_lineage = cache.char_race_lineage;
        self.char_subrace_name = if let Some(lin) = &self.char_race_lineage {
            lin.lineage_name.clone()
        } else {
            c.subrace_id
                .and_then(|sid| self.subraces.iter().find(|sr| sr.id == sid))
                .map(|sr| sr.name.clone())
                .unwrap_or_default()
        };

        let active_class = self.classes.iter().find(|cl| cl.id == first_class_id);
        self.char_class_name = active_class
            .map(|cl| cl.name.clone())
            .unwrap_or_else(|| "Unknown".into());
        self.char_caster_progression = active_class
            .and_then(|cl| cl.caster_progression.clone())
            .unwrap_or_default();

        self.char_bg_name = self
            .backgrounds
            .iter()
            .find(|b| Some(b.id) == c.background_id)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| "None".into());

        // Skills
        let mut skills = Vec::new();
        if let Some(bg) = self
            .backgrounds
            .iter()
            .find(|b| Some(b.id) == c.background_id)
            && let Some(prof) = &bg.skill_proficiencies
        {
            for entry in prof {
                if let Some(s) = entry.as_str() {
                    skills.push(s.to_lowercase());
                } else if let Some(obj) = entry.as_object() {
                    for (key, val) in obj {
                        if val.as_bool().unwrap_or(false) {
                            skills.push(key.to_lowercase());
                        }
                    }
                }
            }
        }
        // Notes-based skills
        if let Some(ref notes) = c.notes
            && let Some(start) = notes.find("[SKILLS:")
        {
            let after = &notes[start + 8..];
            if let Some(end) = after.find(']') {
                for s in after[..end].split(',') {
                    let trimmed = s.trim().to_lowercase();
                    if !trimmed.is_empty() && !skills.contains(&trimmed) {
                        skills.push(trimmed);
                    }
                }
            }
        }
        // Load skills from character_proficiencies (primary source of truth)
        // Merge with those from notes as a fallback for old data.
        for prof in &self.char_proficiencies {
            if prof.category == "skill" {
                let key = prof.name.to_lowercase();
                if !skills.iter().any(|s| s.to_lowercase() == key) {
                    skills.push(prof.name.clone());
                }
            }
        }
        self.char_chosen_skills = skills;

        // Expertise
        self.char_expertise_skills = self
            .char_feats
            .iter()
            .filter(|cf| {
                self.all_feats
                    .iter()
                    .find(|f| f.id == cf.feat_id)
                    .map(|f| f.name.to_lowercase().contains("expertise"))
                    .unwrap_or(false)
            })
            .filter_map(|cf| cf.chosen_ability.as_ref())
            .flat_map(|s| s.split(',').map(|p| p.trim().to_lowercase().to_string()))
            .filter(|s| !s.is_empty())
            .collect();

        // Primary class entry: drives the subclass name and the legacy single-class lists.
        let primary = self
            .char_classes
            .iter()
            .find(|cc| cc.is_primary)
            .or(self.char_classes.first())
            .cloned();
        let primary_level = primary.as_ref().map(|cc| cc.level).unwrap_or(char_level);

        // Subclass — get subclass_id from the primary char_classes entry, then look up by ID
        let subclass_id = primary.as_ref().and_then(|cc| cc.subclass_id);
        self.char_subclass_name = if let Some(sid) = subclass_id {
            self.class_detail
                .as_ref()
                .and_then(|d| d.subclasses.iter().find(|swf| swf.subclass.id == sid))
                .map(|swf| swf.subclass.name.clone())
                .unwrap_or_default()
        } else {
            cache.subclass_name.clone()
        };

        // Features & Traits (primary class, filtered by the primary class's own level)
        self.char_class_features = self
            .class_detail
            .as_ref()
            .map(|d| {
                d.features
                    .iter()
                    .filter(|f| f.level <= primary_level && !f.is_subclass_gate)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();

        // Subclass features — match by subclass_id, not name
        self.char_subclass_features = self
            .class_detail
            .as_ref()
            .and_then(|d| {
                subclass_id
                    .and_then(|sid| d.subclasses.iter().find(|swf| swf.subclass.id == sid))
                    .map(|swf| {
                        swf.features
                            .iter()
                            .filter(|f| f.level <= primary_level)
                            .cloned()
                            .collect()
                    })
            })
            .unwrap_or_default();

        // Per-class sections for every class the character has.
        self.char_class_sections = build_class_sections(
            &self.char_classes,
            self.class_detail.as_ref(),
            &cache.extra_class_details,
        );
        self.add_options_to_class_sections(&cache.optional_features);

        self.char_race_traits =
            if let Some(race) = self.races.iter().find(|r| Some(r.id) == c.race_id) {
                let mut traits = Vec::new();
                if let Some(entries) = &race.entries {
                    for entry in entries {
                        if let Some(obj) = entry.as_object() {
                            let name = obj
                                .get("name")
                                .and_then(|v| v.as_str())
                                .map(crate::utils::clean_5etools_markup)
                                .unwrap_or_default();
                            // Recursively flatten so nested sections and lists are
                            // kept, and strip 5e-tools tags from every string.
                            let desc = obj
                                .get("entries")
                                .map(crate::utils::clean_entry_to_lines)
                                .map(|lines| lines.join("\n"))
                                .unwrap_or_default();
                            if !name.is_empty() {
                                traits.push((name, desc));
                            }
                        } else if let Some(s) = entry.as_str() {
                            let cleaned = crate::utils::clean_5etools_markup(s);
                            if !cleaned.is_empty() {
                                traits.push((cleaned, String::new()));
                            }
                        }
                    }
                }
                traits
            } else {
                Vec::new()
            };

        // Spell slots from API class definition
        self.char_spell_slots = self
            .class_detail
            .as_ref()
            .and_then(|d| d.class.spell_slots.as_ref())
            .map(|rows| {
                rows.iter()
                    .map(|row| row.iter().map(|&v| v as u8).collect())
                    .collect()
            })
            .unwrap_or_default();

        // Spell sources
        self.spell_sources = cache.spell_sources.into_iter().collect();

        // Resources
        self.spell_slots_used = [0; 9];
        for slot in cache.spell_slots {
            if slot.slot_level >= 1 && slot.slot_level <= 9 {
                self.spell_slots_used[(slot.slot_level - 1) as usize] = slot.expended as u8;
            }
        }

        self.hit_dice_used = [0; 4];
        self.hit_die_selected = 0;
        for hd in cache.hit_dice {
            if let Some(i) = crate::hit_die_index(hd.die_size) {
                self.hit_dice_used[i] = hd.expended as u8;
            }
        }

        self.death_saves_success = c.death_saves_successes as u8;
        self.death_saves_fail = c.death_saves_failures as u8;

        // Mark spells dirty so sync runs on next render
        self.spells_dirty = true;

        // Merge derived actions into the stored char_actions
        let derived = self.derive_actions();
        if let Some(ref mut actions) = self.char_actions {
            for la in derived {
                // If it's a limited use action, merge into limited_use
                if la.max_uses.is_some() {
                    if !actions.limited_use.iter().any(|a| a.name == la.name) {
                        actions.limited_use.push(la.clone());
                    } else {
                        // Update max_uses in case level changed
                        if let Some(existing) =
                            actions.limited_use.iter_mut().find(|a| a.name == la.name)
                        {
                            existing.max_uses = la.max_uses;
                        }
                    }
                }
                // Also merge into 'all' if not present
                if !actions.all.iter().any(|a| a.name == la.name) {
                    actions.all.push(la.clone());
                } else {
                    if let Some(existing) = actions.all.iter_mut().find(|a| a.name == la.name) {
                        existing.max_uses = la.max_uses;
                    }
                }
                // Merge into 'attack' if it has hit_bonus/damage and not present
                if (la.hit_bonus.is_some() || la.damage.is_some())
                    && !actions.attack.iter().any(|a| a.name == la.name)
                {
                    actions.attack.push(la);
                }
            }
        } else {
            // If no char_actions from API, create it from derived
            let mut actions = crate::models::actions::CharacterActionsResponse {
                all: Vec::new(),
                attack: Vec::new(),
                action: Vec::new(),
                bonus_action: Vec::new(),
                reaction: Vec::new(),
                other: Vec::new(),
                limited_use: Vec::new(),
            };
            for la in derived {
                actions.all.push(la.clone());
                if la.max_uses.is_some() {
                    actions.limited_use.push(la.clone());
                }
                if la.hit_bonus.is_some() || la.damage.is_some() {
                    actions.attack.push(la);
                }
            }
            self.char_actions = Some(actions);
        }

        // Check if the character is missing a subclass despite meeting the level requirement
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

        let has_subclass = self
            .primary_char_class()
            .and_then(|cc| cc.subclass_id)
            .is_some();

        // The level of this class decides, not the total of a multiclass.
        let primary_level = self.primary_char_class().map_or(char_level, |cc| cc.level);

        if primary_level >= subclass_gate && !has_subclass {
            let class_name = self.char_class_name.clone();
            self.level_up_queue
                .push(crate::LevelUpPrompt::SubclassChoice {
                    class_id: first_class_id,
                    class_name,
                });
        }
    }

    /// Save the current in-memory char_subclass_name, spell_sources, and char_classes to the local cache.
    pub fn persist_subclass_to_cache(&mut self) {
        if let Some(character) = &self.active_character {
            let filename = format!("char_{}.json", character.id);
            if let Some(mut cache) = self.storage.load_cache::<FullCharacterCache>(&filename) {
                cache.subclass_name = self.char_subclass_name.clone();
                cache.spell_sources = self
                    .spell_sources
                    .iter()
                    .map(|(id, src)| (*id, src.clone()))
                    .collect();
                cache.char_classes = self.char_classes.clone();
                self.storage.save_cache(&filename, &cache);
            }
        }
    }

    /// Re-calculate char_subclass_features from current state (used after subclass selection).
    pub fn refresh_subclass_features(&mut self) {
        let primary = self
            .char_classes
            .iter()
            .find(|cc| cc.is_primary)
            .or(self.char_classes.first())
            .cloned();
        let subclass_id = primary.as_ref().and_then(|cc| cc.subclass_id);
        let char_level = primary
            .as_ref()
            .map(|cc| cc.level)
            .unwrap_or_else(|| self.active_total_level.unwrap_or(1));

        self.char_subclass_name = if let Some(sid) = subclass_id {
            self.class_detail
                .as_ref()
                .and_then(|d| d.subclasses.iter().find(|swf| swf.subclass.id == sid))
                .map(|swf| swf.subclass.name.clone())
                .unwrap_or_default()
        } else {
            String::new()
        };

        self.char_subclass_features = self
            .class_detail
            .as_ref()
            .and_then(|d| {
                subclass_id
                    .and_then(|sid| d.subclasses.iter().find(|swf| swf.subclass.id == sid))
                    .map(|swf| {
                        swf.features
                            .iter()
                            .filter(|f| f.level <= char_level)
                            .cloned()
                            .collect()
                    })
            })
            .unwrap_or_default();

        // Keep the primary section (always first) in step with the new subclass.
        if let Some(sec) = self.char_class_sections.first_mut()
            && sec.class_name == self.char_class_name
        {
            sec.subclass_name = self.char_subclass_name.clone();
            sec.subclass_features = self.char_subclass_features.clone();
        }

        // Mark spells dirty since subclass changed (may affect always-prepared spells)
        self.spells_dirty = true;
    }

    /// Features per class. Falls back to the single-class lists when no
    /// per-class sections were built.
    pub fn class_sections(&self) -> Vec<ClassFeatureSection> {
        if !self.char_class_sections.is_empty() {
            return self.char_class_sections.clone();
        }
        if self.char_class_features.is_empty() && self.char_subclass_features.is_empty() {
            return Vec::new();
        }
        vec![ClassFeatureSection {
            class_name: self.char_class_name.clone(),
            class_level: self.active_total_level.unwrap_or(1),
            subclass_name: self.char_subclass_name.clone(),
            features: self.char_class_features.clone(),
            subclass_features: self.char_subclass_features.clone(),
        }]
    }

    /// The notes of the open character, without the tag that lists its skills.
    pub fn notes_text(&self) -> String {
        let raw = self
            .active_character
            .as_ref()
            .and_then(|c| c.notes.clone())
            .unwrap_or_default();
        // Strip internal [SKILLS:...] tag from edit buffer
        if let Some(start) = raw.find("[SKILLS:") {
            let end = raw[start..]
                .find(']')
                .map(|e| start + e + 1)
                .unwrap_or(raw.len());
            format!("{}{}", &raw[..start], &raw[end..])
                .trim()
                .to_string()
        } else {
            raw
        }
    }

    /// Save the notes of the open character. Notes that cannot be sent stay on
    /// this device until the server answers.
    pub fn save_notes(&mut self, text: &str) {
        let before = self.notes_text();
        let (character_id, final_notes) = {
            let c = match &self.active_character {
                Some(c) => c,
                None => return,
            };

            let existing_notes = c.notes.as_deref().unwrap_or("");
            let skills_tag = if let Some(start) = existing_notes.find("[SKILLS:") {
                let end = existing_notes[start..]
                    .find(']')
                    .map(|e| start + e + 1)
                    .unwrap_or(existing_notes.len());
                Some(existing_notes[start..end].to_string())
            } else {
                None
            };

            let notes = if let Some(tag) = skills_tag {
                if text.trim().is_empty() {
                    tag
                } else {
                    format!("{}\n{}", text, tag)
                }
            } else {
                text.to_string()
            };

            (c.id, notes)
        };

        // Update local state immediately for responsiveness
        if let Some(active) = self.active_character.as_mut() {
            active.notes = Some(final_notes.clone());
        }

        let Some(character_ref) = self.active_character.as_ref() else {
            self.status_msg = "No active character to save notes".into();
            return;
        };
        if self.sheet_unconfirmed() {
            let reason = match self.client.trouble() {
                Some(trouble) => trouble.to_string(),
                None => "the server has not answered yet".into(),
            };
            self.keep_unsent_notes(character_id, text, before, &reason);
            return;
        }
        let update = crate::models::character::UpdateCharacterRequest {
            notes: Some(final_notes),
            ..crate::models::character::UpdateCharacterRequest::from_character(character_ref)
        };

        let rt = self.rt.clone();
        match rt.block_on(self.client.update_character(character_id, &update)) {
            Ok(updated) => {
                self.storage.clear_unsent_notes(character_id);
                self.active_character = Some(updated.clone());
                // Cache updated version
                let filename = format!("char_{}.json", character_id);
                if let Some(mut cache) = self.storage.load_cache::<FullCharacterCache>(&filename) {
                    cache.character = updated;
                    self.storage.save_cache(&filename, &cache);
                }
                self.status_msg = "Notes saved.".into();
            }
            Err(e) => self.keep_unsent_notes(character_id, text, before, &e.to_string()),
        }
    }

    /// Keep notes that could not be sent, and show them in the saved copy.
    fn keep_unsent_notes(&mut self, id: Uuid, text: &str, before: String, reason: &str) {
        let before = match self.storage.load_unsent_notes(id) {
            Some(unsent) => unsent.before,
            None => before,
        };
        let unsent = UnsentNotes {
            text: text.into(),
            before,
        };
        self.status_msg = match self.storage.save_unsent_notes(id, &unsent) {
            Ok(()) => format!("Notes kept on this device, and sent later: {reason}."),
            Err(e) => format!("Notes not saved: {reason}, and this device cannot keep them: {e}"),
        };
        let file = sheet_file(id);
        if let Some(mut saved) = self.storage.load_cache::<FullCharacterCache>(&file)
            && let Some(active) = &self.active_character
        {
            saved.character.notes = active.notes.clone();
            self.storage.save_cache(&file, &saved);
        }
    }

    /// Send the notes that were kept, once the server's data is on the sheet.
    pub(crate) fn send_unsent_notes(&mut self) {
        let Some(id) = self.active_character.as_ref().map(|c| c.id) else {
            return;
        };
        let Some(unsent) = self.storage.load_unsent_notes(id) else {
            return;
        };
        let on_server = self.notes_text();
        // Changed elsewhere in the meantime: keep both.
        let text = if on_server == unsent.before || on_server == unsent.text {
            unsent.text
        } else {
            format!("{on_server}\n\n{}", unsent.text)
        };
        self.save_notes(&text);
    }
}

/// Build the Features & Traits sections: the primary class first, then the
/// other classes in `char_classes` order. Each class is filtered to its own
/// level. A class whose detail is unavailable gets no section.
pub fn build_class_sections(
    char_classes: &[CharacterClass],
    primary: Option<&ClassDetailResponse>,
    extras: &[ClassDetailResponse],
) -> Vec<ClassFeatureSection> {
    if char_classes.is_empty() {
        return Vec::new();
    }
    let primary_idx = char_classes
        .iter()
        .position(|cc| cc.is_primary)
        .unwrap_or(0);
    let order =
        std::iter::once(primary_idx).chain((0..char_classes.len()).filter(|i| *i != primary_idx));
    order
        .filter_map(|i| {
            let cc = &char_classes[i];
            let detail = if i == primary_idx {
                primary
            } else {
                extras.iter().find(|d| d.class.id == cc.class_id)
            }?;
            Some(section_for_class(cc, detail))
        })
        .collect()
}

fn section_for_class(cc: &CharacterClass, detail: &ClassDetailResponse) -> ClassFeatureSection {
    let mut features: Vec<ClassFeature> = detail
        .features
        .iter()
        .filter(|f| !f.is_subclass_gate && f.level <= cc.level)
        .cloned()
        .collect();
    features.sort_by_key(|f| f.level);

    let (subclass_name, subclass_features) = match cc
        .subclass_id
        .and_then(|sid| detail.subclasses.iter().find(|swf| swf.subclass.id == sid))
    {
        Some(swf) => {
            let mut sf: Vec<SubclassFeature> = swf
                .features
                .iter()
                .filter(|f| f.level <= cc.level)
                .cloned()
                .collect();
            sf.sort_by_key(|f| f.level);
            (swf.subclass.name.clone(), sf)
        }
        None => (String::new(), Vec::new()),
    };

    ClassFeatureSection {
        class_name: detail.class.name.clone(),
        class_level: cc.level,
        subclass_name,
        features,
        subclass_features,
    }
}

#[cfg(test)]
mod class_sections_tests {
    use super::*;
    use crate::models::compendium::{Class, Subclass, SubclassWithFeatures};

    fn class(id: i32, name: &str) -> Class {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": name,
            "source_slug": "PHB",
            "hit_die": 6,
            "skill_choices": null,
            "starting_equipment": null,
        }))
        .unwrap()
    }

    fn feat(name: &str, level: i32, gate: bool) -> ClassFeature {
        ClassFeature {
            id: 0,
            name: name.into(),
            source_slug: "PHB".into(),
            class_name: String::new(),
            level,
            entries: None,
            is_subclass_gate: gate,
        }
    }

    fn sub_feat(name: &str, level: i32) -> SubclassFeature {
        SubclassFeature {
            id: 0,
            name: name.into(),
            source_slug: "PHB".into(),
            subclass_short_name: String::new(),
            subclass_source: "PHB".into(),
            class_name: String::new(),
            level,
            header: None,
            entries: None,
        }
    }

    fn subclass(id: i32, name: &str, features: Vec<SubclassFeature>) -> SubclassWithFeatures {
        SubclassWithFeatures {
            subclass: Subclass {
                id,
                name: name.into(),
                short_name: name.into(),
                source_slug: "PHB".into(),
                class_name: String::new(),
                class_source: "PHB".into(),
                unlock_level: 3,
                fluff_text: None,
                fluff_image_url: None,
                additional_spells: None,
            },
            features,
        }
    }

    fn wizard_detail() -> ClassDetailResponse {
        ClassDetailResponse {
            class: class(1, "Wizard"),
            features: vec![
                feat("Spellcasting", 1, false),
                feat("Ritual Adept", 1, false),
                feat("Scholar", 2, false),
                feat("Memorize Spell", 5, false),
                feat("Empowered Evocation", 10, false),
                feat("Evocation Gate", 3, true),
            ],
            subclasses: vec![subclass(
                100,
                "Evoker",
                vec![
                    sub_feat("Evocation Savant", 3),
                    sub_feat("Potent Cantrip", 6),
                    sub_feat("Sculpt Spells", 10),
                ],
            )],
        }
    }

    fn tactician_detail() -> ClassDetailResponse {
        ClassDetailResponse {
            class: class(2, "Tactician"),
            features: vec![
                feat("Tactical Mind", 1, false),
                feat("Maneuver", 2, false),
                feat("Tactical Shift", 3, false),
                feat("Tactical Master", 9, false),
            ],
            subclasses: vec![subclass(200, "Scholar", vec![sub_feat("Study", 3)])],
        }
    }

    fn cc(class_id: i32, level: i32, is_primary: bool, subclass_id: Option<i32>) -> CharacterClass {
        CharacterClass {
            id: 0,
            character_id: Uuid::nil(),
            class_id,
            level,
            is_primary,
            subclass_id,
        }
    }

    #[test]
    fn sections_filter_each_class_by_its_own_level_primary_first() {
        let classes = vec![cc(1, 5, true, Some(100)), cc(2, 5, false, Some(200))];
        let secs = build_class_sections(&classes, Some(&wizard_detail()), &[tactician_detail()]);

        assert_eq!(secs.len(), 2);
        let wiz = &secs[0];
        let tac = &secs[1];
        assert_eq!(wiz.class_name, "Wizard");
        assert_eq!(wiz.class_level, 5);
        assert_eq!(wiz.subclass_name, "Evoker");
        assert!(wiz.features.iter().all(|f| f.name != "Empowered Evocation"));
        assert!(wiz.features.iter().any(|f| f.name == "Memorize Spell"));
        assert!(wiz.features.iter().all(|f| f.name != "Evocation Gate"));
        assert!(
            wiz.subclass_features
                .iter()
                .any(|f| f.name == "Evocation Savant")
        );
        assert!(
            wiz.subclass_features
                .iter()
                .all(|f| f.name != "Potent Cantrip")
        );
        assert!(
            wiz.subclass_features
                .iter()
                .all(|f| f.name != "Sculpt Spells")
        );

        assert_eq!(tac.class_name, "Tactician");
        assert_eq!(tac.class_level, 5);
        assert_eq!(tac.subclass_name, "Scholar");
        assert_eq!(tac.features.len(), 3);
        assert_eq!(tac.subclass_features.len(), 1);
        assert!(tac.features.iter().all(|f| f.name != "Tactical Master"));
    }

    #[test]
    fn primary_section_comes_first_even_when_listed_later() {
        let classes = vec![cc(2, 5, false, None), cc(1, 5, true, Some(100))];
        let secs = build_class_sections(&classes, Some(&wizard_detail()), &[tactician_detail()]);
        assert_eq!(secs[0].class_name, "Wizard");
        assert_eq!(secs[1].class_name, "Tactician");
    }

    #[test]
    fn class_without_detail_gets_no_section() {
        let classes = vec![cc(1, 5, true, None), cc(2, 5, false, None)];
        let secs = build_class_sections(&classes, Some(&wizard_detail()), &[]);
        assert_eq!(secs.len(), 1);
        assert_eq!(secs[0].class_name, "Wizard");
    }

    #[test]
    fn cache_without_extra_class_details_still_deserializes() {
        let cache = FullCharacterCache::default();
        let mut value = serde_json::to_value(&cache).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("extra_class_details")
            .expect("field is serialized");
        let back: FullCharacterCache = serde_json::from_value(value).unwrap();
        assert!(back.extra_class_details.is_empty());
    }
}
