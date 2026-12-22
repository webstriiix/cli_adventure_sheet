use crate::App;
use crate::models::app_state::{MulticlassSection, PickerMode};
use crate::models::character::{
    AddCharacterClassRequest, CharacterClass, PatchCharacterClassRequest,
};

impl App {
    /// Add the selected class from the add-picker as a multiclass.
    /// POST /characters/{id}/classes — returns updated Character.
    pub fn add_multiclass(&mut self) {
        let character_id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };

        let picked = match self.classes.get(self.multiclass_add_index) {
            Some(c) => c.clone(),
            None => return,
        };

        // Prevent adding the primary class again or a duplicate multiclass
        if picked.id == self.active_class_id {
            self.status_msg = "Already your primary class.".to_string();
            return;
        }
        if self.char_classes.iter().any(|cc| cc.class_id == picked.id) {
            self.status_msg = "Already multiclassed into that class.".to_string();
            return;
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
                self.count_saved_level();
                self.multiclass_section = MulticlassSection::List;
                self.status_msg = format!("Added multiclass: {}", picked.name);
            }
            Err(e) => self.status_msg = format!("Failed to add multiclass: {e}"),
        }
    }

    /// Level up a multiclass entry (increase its level by 1).
    /// PATCH /characters/{id}/classes/{class_id}
    pub fn level_up_multiclass(&mut self) {
        let character_id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };

        let cc = match self.char_classes.get(self.multiclass_selected).cloned() {
            Some(cc) => cc,
            None => return,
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
                let idx = self.multiclass_selected;
                self.char_classes[idx].level = new_level;
                self.active_character = Some(updated_char);
                self.count_saved_level();
                self.status_msg = format!("Multiclass level updated to {new_level}.");
            }
            Err(e) => self.status_msg = format!("Failed to update level: {e}"),
        }
    }

    /// The multiclass list saves a level right away. Count it in the Level
    /// field too, so that saving the screen does not take it back.
    fn count_saved_level(&mut self) {
        self.edit_original_level += 1;
        if let Ok(level) = self.edit_buffers[2].trim().parse::<i32>() {
            self.edit_buffers[2] = (level + 1).to_string();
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

    /// Open the subclass picker for the primary class (class_id == 0 means primary).
    /// Fetches class detail if not already cached.
    pub fn open_subclass_picker(&mut self, class_id: i32) {
        // If class_id == 0, use the active primary class
        let target_class_id = if class_id == 0 {
            self.active_class_id
        } else {
            class_id
        };

        // Find class name + source to fetch detail
        let (class_name, source_slug) = match self.classes.iter().find(|c| c.id == target_class_id)
        {
            Some(c) => (c.name.clone(), c.source_slug.clone()),
            None => {
                self.status_msg = "Class not found.".to_string();
                return;
            }
        };

        // Fetch class detail if needed (or if wrong class is cached)
        let needs_fetch = self
            .class_detail
            .as_ref()
            .map(|d| d.class.id != target_class_id)
            .unwrap_or(true);

        if needs_fetch {
            let rt = self.rt.clone();
            match rt.block_on(self.client.get_class_detail(&class_name, &source_slug)) {
                Ok(detail) => {
                    self.class_detail = Some(detail);
                }
                Err(e) => {
                    self.status_msg = format!("Failed to load subclasses: {e}");
                    return;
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
            return;
        }

        self.subclass_picker_class_id = target_class_id;
        self.picker_mode = PickerMode::SubclassPicker;
        self.picker_selected = 0;
        self.status_msg = format!("Choose a subclass for {}:", class_name);
    }

    /// Confirm the selected subclass from the SubclassPicker overlay.
    pub fn confirm_subclass_pick(&mut self) {
        let detail = match &self.class_detail {
            Some(d) => d.clone(),
            None => return,
        };

        let swf = match detail.subclasses.get(self.picker_selected) {
            Some(s) => s.clone(),
            None => return,
        };

        let subclass_id = swf.subclass.id;
        let subclass_name = swf.subclass.name.clone();
        let class_id = self.subclass_picker_class_id;

        let saved = if class_id == self.active_class_id {
            self.patch_primary_class(None, Some(subclass_id))
        } else {
            self.set_multiclass_subclass(class_id, subclass_id)
        };
        self.picker_mode = PickerMode::None;
        if !saved {
            return;
        }

        // Update cached subclass name for primary class display
        if class_id == self.active_class_id {
            self.char_subclass_name = subclass_name.clone();
        }

        self.status_msg = format!("Subclass set: {}", subclass_name);
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{App, LevelUpPrompt};
    use crate::client::ApiClient;
    use crate::models::character::Character;
    use crossterm::event::{KeyCode, KeyEvent};
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::{Arc, Mutex};

    const WIZARD: i32 = 7;
    const TACTICIAN: i32 = 5;
    const SUBCLASS: i32 = 70;

    type Patches = Arc<Mutex<Vec<(String, Value)>>>;

    /// A backend that records every PATCH. Like the real one it refuses a
    /// class PATCH without a level.
    fn fake_backend() -> (String, Patches) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let patches = Patches::default();
        let seen = patches.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let mut head = Vec::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    head.push(line.to_lowercase());
                }
                let Some(request) = head.first().cloned() else {
                    continue;
                };
                let length = head
                    .iter()
                    .find_map(|h| h.strip_prefix("content-length:"))
                    .map_or(0, |n| n.trim().parse().unwrap());
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();

                let (status, reply) = if request.starts_with("patch") {
                    let body: Value = serde_json::from_slice(&body).unwrap();
                    let ok = body["level"].is_i64();
                    let path = request.split(' ').nth(1).unwrap().to_string();
                    seen.lock().unwrap().push((path, body));
                    if ok {
                        (
                            "200 OK",
                            serde_json::to_value(Character::default()).unwrap(),
                        )
                    } else {
                        (
                            "422 Unprocessable Entity",
                            json!({"error": "missing level"}),
                        )
                    }
                } else {
                    let taken = |id: i32, level: i32, is_primary: bool| {
                        json!({"class_id": id, "class_name": "", "class_source": "",
                               "level": level, "is_primary": is_primary})
                    };
                    let classes = [taken(TACTICIAN, 3, false), taken(WIZARD, 5, true)];
                    ("200 OK", json!(classes))
                };
                let reply = reply.to_string();
                let _ = write!(
                    reader.get_mut(),
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            }
        });
        (url, patches)
    }

    /// Wizard 5 / Tactician 3, about to pick a subclass of `class_id`.
    fn wizard_5_tactician_3(rt: &tokio::runtime::Runtime, url: String, class_id: i32) -> App {
        let mut app = App::new(ApiClient::with_base_url(url), rt.handle().clone());
        let taken = |id: i32, level: i32, is_primary: bool| {
            serde_json::from_value(json!({
                "id": 0, "character_id": uuid::Uuid::nil(), "class_id": id,
                "level": level, "is_primary": is_primary, "subclass_id": null,
            }))
            .unwrap()
        };
        // The primary class is not the first one.
        app.char_classes = vec![taken(TACTICIAN, 3, false), taken(WIZARD, 5, true)];
        app.active_class_id = WIZARD;
        app.active_total_level = Some(8);
        app.active_character = Some(Character::default());
        app.class_detail = Some(
            serde_json::from_value(json!({
                "class": {
                    "id": class_id, "name": "Class", "source_slug": "XPHB", "hit_die": 6,
                    "proficiency_saves": [], "weapon_proficiencies": [],
                    "armor_proficiencies": [], "skill_choices": [], "starting_equipment": [],
                },
                "features": [],
                "subclasses": [{"features": [], "subclass": {
                    "id": SUBCLASS, "name": "Sub", "short_name": "Sub", "source_slug": "XPHB",
                    "class_name": "Class", "class_source": "XPHB", "unlock_level": 3,
                }}],
            }))
            .unwrap(),
        );
        app
    }

    fn levels(app: &App) -> Vec<(i32, i32)> {
        app.char_classes
            .iter()
            .map(|cc| (cc.class_id, cc.level))
            .collect()
    }

    #[test]
    fn picking_a_subclass_sends_the_level_of_that_class() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        for (class_id, level) in [(WIZARD, 5), (TACTICIAN, 3)] {
            // From the sheet, and from the level-up prompt of the edit screen.
            for from_prompt in [false, true] {
                let (url, patches) = fake_backend();
                let mut app = wizard_5_tactician_3(&rt, url, class_id);
                if from_prompt {
                    app.edit_section = crate::models::app_state::EditSection::LevelUpChoice;
                    app.level_up_current = Some(LevelUpPrompt::SubclassChoice {
                        class_id,
                        class_name: "Class".into(),
                    });
                    crate::app::events::edit::handle_edit_character_key(
                        &mut app,
                        KeyEvent::from(KeyCode::Enter),
                    );
                } else {
                    app.subclass_picker_class_id = class_id;
                    app.confirm_subclass_pick();
                    assert_eq!(app.status_msg, "Subclass set: Sub");
                }

                let patches = patches.lock().unwrap();
                assert_eq!(patches.len(), 1, "{patches:?}");
                let (path, body) = &patches[0];
                assert!(path.ends_with(&format!("/classes/{class_id}")), "{path}");
                assert_eq!(body, &json!({"level": level, "subclass_id": SUBCLASS}));
                assert_eq!(levels(&app), [(TACTICIAN, 3), (WIZARD, 5)]);
            }
        }
    }

    #[test]
    fn a_refused_subclass_is_not_reported_as_set() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (url, _patches) = fake_backend();
        let mut app = wizard_5_tactician_3(&rt, url, TACTICIAN);
        // Without the class entry there is no level to send.
        app.char_classes.clear();
        app.subclass_picker_class_id = TACTICIAN;
        app.confirm_subclass_pick();
        assert!(app.status_msg.contains("Failed"), "{}", app.status_msg);
    }
}
