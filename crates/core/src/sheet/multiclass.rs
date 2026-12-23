use crate::Core;
use crate::models::character::{
    AddCharacterClassRequest, CharacterClass, PatchCharacterClassRequest,
};

impl Core {
    /// Add a class as a multiclass. Returns whether it was saved.
    /// POST /characters/{id}/classes — returns updated Character.
    pub fn add_multiclass(&mut self, class_id: i32) -> bool {
        let character_id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return false,
        };

        let picked = match self.classes.iter().find(|c| c.id == class_id) {
            Some(c) => c.clone(),
            None => return false,
        };

        // Prevent adding the primary class again or a duplicate multiclass
        if picked.id == self.active_class_id {
            self.status_msg = "Already your primary class.".to_string();
            return false;
        }
        if self.char_classes.iter().any(|cc| cc.class_id == picked.id) {
            self.status_msg = "Already multiclassed into that class.".to_string();
            return false;
        }

        let req = AddCharacterClassRequest {
            class_id: picked.id,
        };
        let rt = self.rt.clone();
        match rt.block_on(self.client.add_character_class(character_id, &req)) {
            Ok(updated_char) => {
                // Record the new multiclass entry locally (level 1, no subclass yet)
                self.char_classes.push(CharacterClass {
                    id: 0, // server doesn't return the row id directly
                    character_id,
                    class_id: picked.id,
                    level: 1,
                    is_primary: false,
                    subclass_id: None,
                });
                self.active_character = Some(updated_char);
                self.status_msg = format!("Added multiclass: {}", picked.name);
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to add multiclass: {e}");
                false
            }
        }
    }

    /// Raise the level of the class at `index` of `char_classes` by 1. Returns
    /// whether it was saved.
    /// PATCH /characters/{id}/classes/{class_id}
    pub fn level_up_multiclass(&mut self, index: usize) -> bool {
        let character_id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return false,
        };

        let cc = match self.char_classes.get(index).cloned() {
            Some(cc) => cc,
            None => return false,
        };

        let new_level = cc.level + 1;
        let req = PatchCharacterClassRequest {
            level: Some(new_level),
            subclass_id: None,
        };
        let rt = self.rt.clone();
        match rt.block_on(
            self.client
                .patch_character_class(character_id, cc.class_id, &req),
        ) {
            Ok(updated_char) => {
                self.char_classes[index].level = new_level;
                self.active_character = Some(updated_char);
                self.status_msg = format!("Multiclass level updated to {new_level}.");
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to update level: {e}");
                false
            }
        }
    }

    /// Set a subclass on a multiclass entry.
    /// PATCH /characters/{id}/classes/{class_id}
    /// Returns whether it was saved; the status message has the error.
    pub fn set_multiclass_subclass(&mut self, class_id: i32, subclass_id: i32) -> bool {
        let character_id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return false,
        };

        let req = PatchCharacterClassRequest {
            // The backend wants the level with every change of a class.
            level: self
                .char_classes
                .iter()
                .find(|cc| cc.class_id == class_id)
                .map(|cc| cc.level),
            subclass_id: Some(subclass_id),
        };
        let rt = self.rt.clone();
        match rt.block_on(
            self.client
                .patch_character_class(character_id, class_id, &req),
        ) {
            Ok(updated_char) => {
                if let Some(cc) = self
                    .char_classes
                    .iter_mut()
                    .find(|cc| cc.class_id == class_id)
                {
                    cc.subclass_id = Some(subclass_id);
                }
                self.active_character = Some(updated_char);
                self.status_msg = "Subclass set.".to_string();
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to set subclass: {e}");
                false
            }
        }
    }

    /// Set level/subclass on the primary class.
    /// PATCH /characters/{id}/classes/{primary_class_id}
    /// Returns whether it was saved; the status message has the error.
    pub fn patch_primary_class(&mut self, level: Option<i32>, subclass_id: Option<i32>) -> bool {
        let character_id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return false,
        };
        let class_id = self.active_class_id;
        // The backend wants the level with every change of a class: this
        // class's own level, not the total of a multiclass.
        let level = level.or_else(|| {
            self.char_classes
                .iter()
                .find(|cc| cc.class_id == class_id)
                .map(|cc| cc.level)
        });
        let req = PatchCharacterClassRequest { level, subclass_id };
        let rt = self.rt.clone();

        // Update local state immediately regardless of API success
        if let Some(cc) = self
            .char_classes
            .iter_mut()
            .find(|cc| cc.class_id == class_id)
        {
            if let Some(sid) = subclass_id {
                cc.subclass_id = Some(sid);
            }
            if let Some(lvl) = level {
                cc.level = lvl;
            }
        }

        let saved = match rt.block_on(self.client.patch_character_class(
            character_id,
            class_id,
            &req,
        )) {
            Ok(updated_char) => {
                self.active_character = Some(updated_char.clone());
                self.status_msg = "Class updated.".to_string();
                true
            }
            Err(e) => {
                self.status_msg = format!("Failed to update class: {e}");
                false
            }
        };

        // Verify and update local state with what backend actually saved
        let rt2 = self.rt.clone();
        if let Ok(classes) = rt2.block_on(self.client.get_character_classes(character_id)) {
            self.char_classes = classes
                .iter()
                .map(|ccr| CharacterClass {
                    id: 0,
                    character_id,
                    class_id: ccr.class_id,
                    level: ccr.level,
                    is_primary: ccr.is_primary,
                    subclass_id: ccr.subclass_id,
                })
                .collect();
        }
        saved
    }

    /// Build a display string of all classes (primary + multiclasses), e.g. "Wizard 5 / Fighter 2"
    pub fn all_classes_display(&self) -> String {
        let primary_level = self.active_total_level.unwrap_or(1);

        if self.char_classes.is_empty() {
            return format!("{} {}", self.char_class_name, primary_level);
        }

        // Calculate primary effective level (Total level - sum of multiclass levels)
        let mc_total: i32 = self
            .char_classes
            .iter()
            .filter(|cc| !cc.is_primary && cc.class_id != self.active_class_id)
            .map(|cc| cc.level)
            .sum();
        let primary_effective = (primary_level - mc_total).max(1);

        let mut parts = vec![format!("{} {}", self.char_class_name, primary_effective)];

        for cc in &self.char_classes {
            // Only add if it's not the primary class (to avoid "Paladin 3 / Paladin 3")
            if cc.is_primary || cc.class_id == self.active_class_id {
                continue;
            }

            let name = self
                .classes
                .iter()
                .find(|c| c.id == cc.class_id)
                .map(|c| c.name.as_str())
                .unwrap_or("?");
            parts.push(format!("{} {}", name, cc.level));
        }
        parts.join(" / ")
    }

    /// Load the subclasses of a class into `class_detail`, to choose one from.
    /// Returns whether there are any.
    pub fn load_subclasses(&mut self, class_id: i32) -> bool {
        // Find class name + source to fetch detail
        let (class_name, source_slug) = match self.classes.iter().find(|c| c.id == class_id) {
            Some(c) => (c.name.clone(), c.source_slug.clone()),
            None => {
                self.status_msg = "Class not found.".to_string();
                return false;
            }
        };

        // Fetch class detail if needed (or if wrong class is cached)
        let needs_fetch = self
            .class_detail
            .as_ref()
            .map(|d| d.class.id != class_id)
            .unwrap_or(true);

        if needs_fetch {
            let rt = self.rt.clone();
            match rt.block_on(self.client.get_class_detail(&class_name, &source_slug)) {
                Ok(detail) => {
                    self.class_detail = Some(detail);
                }
                Err(e) => {
                    self.status_msg = format!("Failed to load subclasses: {e}");
                    return false;
                }
            }
        }

        let subclass_count = self
            .class_detail
            .as_ref()
            .map(|d| d.subclasses.len())
            .unwrap_or(0);
        if subclass_count == 0 {
            self.status_msg = format!("No subclasses found for {}.", class_name);
            return false;
        }

        self.status_msg = format!("Choose a subclass for {}:", class_name);
        true
    }

    /// Save a subclass from `class_detail` for one of the character's classes.
    /// Returns whether it was saved.
    pub fn choose_subclass(&mut self, class_id: i32, subclass_id: i32) -> bool {
        let Some(subclass_name) = self.class_detail.as_ref().and_then(|d| {
            d.subclasses
                .iter()
                .find(|s| s.subclass.id == subclass_id)
                .map(|s| s.subclass.name.clone())
        }) else {
            return false;
        };

        let saved = if class_id == self.active_class_id {
            self.patch_primary_class(None, Some(subclass_id))
        } else {
            self.set_multiclass_subclass(class_id, subclass_id)
        };
        if !saved {
            return false;
        }

        // Update cached subclass name for primary class display
        if class_id == self.active_class_id {
            self.char_subclass_name = subclass_name.clone();
        }

        self.status_msg = format!("Subclass set: {}", subclass_name);
        true
    }
}
