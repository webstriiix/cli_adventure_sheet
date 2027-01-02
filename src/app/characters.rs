//! Opening characters from the list, and keeping the cursors in step with what
//! was loaded.

use ratatui::widgets::ListState;
use uuid::Uuid;

use super::App;
use super::builder_ui::BuilderUi;
use super::ui_state::{EditSection, MulticlassSection, PickerMode, Screen, SheetTab};
use crate::models::character::Character;
use adventure_sheet_core::builder::state::CharacterCreationStep;
use adventure_sheet_core::{Refreshed, Showing};

impl App {
    // ── Character list ─────────────────────────────────────────────────────

    /// Download the character list and wait for it.
    pub fn fetch_characters(&mut self) {
        let selected = self.selected_character_id();
        self.core.fetch_characters();
        self.keep_character_selected(selected);
    }

    fn selected_character_id(&self) -> Option<Uuid> {
        self.characters.get(self.selected_char).map(|c| c.id)
    }

    /// Sign in with an existing account.
    pub fn login(&mut self, email: String, password: String) {
        let selected = self.selected_character_id();
        if self.core.login(email, password) {
            self.keep_character_selected(selected);
            self.screen = Screen::CharacterList;
        }
    }

    /// Make an account and sign in.
    pub fn signup(&mut self, username: String, email: String, password: String) {
        let selected = self.selected_character_id();
        if self.core.signup(username, email, password) {
            self.keep_character_selected(selected);
            self.screen = Screen::CharacterList;
        }
    }

    /// Keep the cursor on the same character after the list was replaced.
    pub fn keep_character_selected(&mut self, selected: Option<Uuid>) {
        let index = self
            .characters
            .iter()
            .position(|c| Some(c.id) == selected)
            .unwrap_or(self.selected_char)
            .min(self.characters.len().saturating_sub(1));
        self.selected_char = index;
        self.char_list_state.select(Some(index));
    }

    // ── Background updates ─────────────────────────────────────────────────

    /// Says on the list or the sheet that what it shows may be out of date.
    pub fn refresh_label(&self) -> Option<&'static str> {
        self.core
            .refresh_label(self.screen == Screen::CharacterList)
    }

    /// Take over the builder save once it is done, and show what it changed.
    pub fn poll_saving(&mut self) {
        let selected = self.selected_character_id();
        let Some(outcome) = self.core.poll_saving() else {
            return;
        };
        self.quit_asked = false;
        self.keep_character_selected(selected);
        crate::app::events::builder::after_saving(self, outcome);
    }

    /// Take over what has arrived since the last call.
    pub fn poll_refreshes(&mut self) {
        self.poll_saving();
        let selected = self.selected_character_id();
        let showing = self.showing();
        let refreshed = self.core.poll_refreshes(showing);
        self.follow_refresh(refreshed, selected);
        self.show_arrived_class();
        // Go on with what the sleeping server kept the player from.
        if refreshed.awake && self.screen == Screen::Server {
            self.connect_to_typed_server();
        }
    }

    /// Wait for the running refreshes, for drivers that look at the screen
    /// right after a key press.
    #[cfg(any(test, feature = "headless"))]
    pub fn wait_for_refreshes(&mut self) {
        let started = std::time::Instant::now();
        while self.core.saving().is_some() && started.elapsed() < std::time::Duration::from_secs(60)
        {
            self.poll_saving();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let selected = self.selected_character_id();
        let showing = self.showing();
        let refreshed = self.core.wait_for_refreshes(showing);
        self.follow_refresh(refreshed, selected);
        self.show_arrived_class();
    }

    fn show_arrived_class(&mut self) {
        if self.screen == Screen::CharacterBuilder
            && self.builder.step == CharacterCreationStep::Class
        {
            crate::ui::builder::step_class::show_arrived_class(self);
        }
    }

    fn showing(&self) -> Showing {
        Showing {
            character_list: self.screen == Screen::CharacterList,
            sheet: self.screen == Screen::CharacterSheet,
            // Other screens and open pickers hold positions in these lists.
            compendium_unused: matches!(
                self.screen,
                Screen::CharacterList | Screen::CharacterSheet
            ) && self.picker_mode == PickerMode::None
                && self.import_prompt.is_none(),
        }
    }

    fn follow_refresh(&mut self, refreshed: Refreshed, selected: Option<Uuid>) {
        if refreshed.character_list {
            self.keep_character_selected(selected);
        }
        // The cursor must not end up on a row the player did not select.
        if refreshed.sheet_rows {
            self.selected_list_index = 0;
        }
    }

    // ── Open a character ───────────────────────────────────────────────────

    /// Open a character from the list, at once when there is a saved copy.
    pub fn open_character(&mut self, character_id: Uuid) {
        if self.core.open_character(character_id) {
            self.show_sheet();
        }
    }

    /// Load a character from the server, wait for it, and show its sheet.
    pub fn load_character_sheet(&mut self, character_id: Uuid) {
        if self.core.load_character_sheet(character_id) {
            self.show_sheet();
        }
    }

    pub(crate) fn show_sheet(&mut self) {
        self.screen = Screen::CharacterSheet;
        self.sheet_tab = SheetTab::CoreStats;
        self.sheet_tab_index = 0;
        self.sidebar_focused = true;
        self.content_scroll = 0;
    }

    /// Open the builder to edit an existing character (`e` in the list/sheet).
    /// On a fetch error the screen does not change.
    pub fn open_builder_edit(&mut self, character_id: Uuid, return_to_sheet: bool) {
        if self.core.open_builder_edit(character_id) {
            self.builder_ui = BuilderUi::default();
            self.edit_return_to_sheet = return_to_sheet;
            self.screen = Screen::CharacterBuilder;
        }
    }

    // ── Edit screen ────────────────────────────────────────────────────────

    /// Fill the Level field with the real level: the sum of the class levels.
    /// XP only decides for a character whose classes are unknown.
    pub fn init_edit_level(&mut self, character: &Character) {
        let class_levels: i32 = self
            .char_classes
            .iter()
            .filter(|cc| cc.character_id == character.id)
            .map(|cc| cc.level)
            .sum();
        self.edit_original_level = if class_levels > 0 {
            class_levels
        } else {
            character.level_from_xp()
        };
        self.edit_original_xp = character.experience_pts;
        self.edit_buffers[2] = self.edit_original_level.to_string();
    }

    pub fn open_edit_character(&mut self, character: &Character, return_to_sheet: bool) {
        self.edit_character_id = Some(character.id);
        self.edit_return_to_sheet = return_to_sheet;
        self.edit_section = EditSection::Fields;
        self.edit_field_index = 0;

        self.edit_buffers[0] = character.name.clone();
        self.edit_buffers[1] = character.experience_pts.to_string();
        self.edit_buffers[3] = character.max_hp.to_string();
        self.edit_buffers[4] = character.current_hp.to_string();
        self.edit_buffers[5] = character.temp_hp.to_string();
        self.edit_buffers[6] = character.strength.to_string();
        self.edit_buffers[7] = character.dexterity.to_string();
        self.edit_buffers[8] = character.constitution.to_string();
        self.edit_buffers[9] = character.intelligence.to_string();
        self.edit_buffers[10] = character.wisdom.to_string();
        self.edit_buffers[11] = character.charisma.to_string();
        self.edit_buffers[12] = if character.inspiration {
            "Yes".to_string()
        } else {
            "No".to_string()
        };
        self.edit_buffers[13] = character.size.clone().unwrap_or_default();
        self.edit_original_race_id = character.race_id;

        self.edit_race_index = self
            .races
            .iter()
            .position(|r| Some(r.id) == character.race_id)
            .unwrap_or(0);
        self.edit_race_state = ListState::default();
        let idx = self.edit_race_index;
        self.edit_race_state.select(Some(idx));

        self.edit_bg_index = if let Some(bg_id) = character.background_id {
            self.backgrounds
                .iter()
                .position(|b| b.id == bg_id)
                .unwrap_or(0)
        } else {
            0
        };
        self.edit_bg_state = ListState::default();
        let idx = self.edit_bg_index;
        self.edit_bg_state.select(Some(idx));

        self.load_character_classes(character);
        self.init_edit_level(character);

        // Initialize class picker index
        let current_class_id = self.active_class_id;
        self.edit_class_index = self
            .classes
            .iter()
            .position(|c| c.id == current_class_id)
            .unwrap_or(0);
        self.edit_class_state = ListState::default();
        let idx = self.edit_class_index;
        self.edit_class_state.select(Some(idx));

        // Initialize subclass picker index from fetched data
        let current_subclass_id = self.primary_char_class().and_then(|cc| cc.subclass_id);
        self.edit_subclass_index = self
            .class_detail
            .as_ref()
            .and_then(|d| {
                d.subclasses
                    .iter()
                    .position(|swf| Some(swf.subclass.id) == current_subclass_id)
            })
            .unwrap_or(0);
        self.edit_subclass_state = ListState::default();
        let idx = self.edit_subclass_index;
        self.edit_subclass_state.select(Some(idx));

        self.multiclass_selected = 0;
        self.multiclass_section = MulticlassSection::List;
        self.screen = Screen::EditCharacter;
        self.status_msg = "Editing character".to_string();
    }

    /// Add the class selected in the add-picker as a multiclass.
    pub fn add_multiclass(&mut self) {
        let Some(class_id) = self.classes.get(self.multiclass_add_index).map(|c| c.id) else {
            return;
        };
        if self.core.add_multiclass(class_id) {
            self.count_saved_level();
            self.multiclass_section = MulticlassSection::List;
        }
    }

    /// Level up the class selected in the multiclass list.
    pub fn level_up_multiclass(&mut self) {
        if self.core.level_up_multiclass(self.multiclass_selected) {
            self.count_saved_level();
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
}
