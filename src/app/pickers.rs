//! What the player does with the selected row of a list or a picker.

use super::ui_state::{AsiMode, PickerMode, Screen};
use super::{App, LevelUpPrompt};
use crate::models::character::{Character, CharacterSpell};
use crate::models::compendium::{Feat, Item, Spell};
use adventure_sheet_core::sheet::actions_view::ActionRow;

impl App {
    // ── Actions ────────────────────────────────────────────────────────────

    /// The row the cursor is on, if any.
    pub fn selected_action_row(&self) -> Option<ActionRow> {
        let selected = self.actions_list_state.selected().unwrap_or(0);
        let mut selectable: Vec<ActionRow> = self
            .action_rows(self.actions_sub_tab)
            .into_iter()
            .filter(ActionRow::is_selectable)
            .collect();
        if selectable.is_empty() {
            return None;
        }
        let index = selected.min(selectable.len() - 1);
        Some(selectable.swap_remove(index))
    }

    // ── Inventory ──────────────────────────────────────────────────────────

    pub fn remove_selected_inventory_item(&mut self) {
        if self.core.remove_inventory_item(self.selected_list_index) {
            self.stay_in_list(self.char_inventory.len());
        }
    }

    pub fn toggle_inventory_equipped(&mut self) {
        self.core
            .toggle_inventory_equipped(self.selected_list_index);
    }

    pub fn toggle_inventory_attuned(&mut self) {
        self.core.toggle_inventory_attuned(self.selected_list_index);
    }

    pub fn update_inventory_quantity(&mut self, delta: i32) {
        self.core
            .update_inventory_quantity(self.selected_list_index, delta);
    }

    pub fn add_item_from_picker(&mut self) {
        let Some(item_id) = self
            .filtered_items()
            .get(self.picker_selected)
            .map(|i| i.id)
        else {
            return;
        };
        if self.core.add_item(item_id) {
            self.picker_mode = PickerMode::None;
        }
    }

    pub fn filtered_items(&self) -> Vec<&Item> {
        self.core.filtered_items(&self.picker_search)
    }

    /// Weapons that match the search of the open picker.
    pub fn filtered_mastery_weapons(&self) -> Vec<&Item> {
        let search = if self.screen == Screen::CharacterBuilder {
            self.builder_ui.feat_picker_search.value()
        } else {
            &self.picker_search
        };
        self.core.filtered_mastery_weapons(search)
    }

    // ── Spells ─────────────────────────────────────────────────────────────

    /// The spells of the selected level, sorted by level then name.
    pub fn char_spells_filtered(&self) -> Vec<&CharacterSpell> {
        self.core.char_spells_filtered(self.spell_level_filter)
    }

    /// Spell id and entry id of the selected spell.
    fn selected_spell(&self) -> Option<(i32, Option<i64>)> {
        self.char_spells_filtered()
            .get(self.selected_list_index)
            .map(|s| (s.spell_id, s.id))
    }

    pub fn remove_selected_spell(&mut self) {
        if let Some((spell_id, entry_id)) = self.selected_spell()
            && self.core.remove_spell(spell_id, entry_id)
        {
            self.stay_in_list(self.char_spells_filtered().len());
        }
    }

    pub fn toggle_spell_prepared(&mut self) {
        if let Some((spell_id, entry_id)) = self.selected_spell() {
            self.core.toggle_spell_prepared(spell_id, entry_id);
        }
    }

    pub fn add_spell_from_picker(&mut self) {
        let Some(spell_id) = self
            .filtered_spells()
            .get(self.picker_selected)
            .map(|s| s.id)
        else {
            return;
        };
        if self.core.add_spell(spell_id) {
            self.picker_mode = PickerMode::None;
        }
    }

    pub fn filtered_spells(&self) -> Vec<&Spell> {
        self.core.filtered_spells(&self.picker_search)
    }

    // ── Feats ──────────────────────────────────────────────────────────────

    pub fn expend_selected_feat(&mut self, change: i32) {
        self.core.expend_feat(self.selected_list_index, change);
    }

    pub fn remove_selected_feat(&mut self) {
        if self.core.remove_feat(self.selected_list_index) {
            self.stay_in_list(self.char_feats.len());
        }
    }

    /// Feats that match the search, and the prerequisites when a character is
    /// given.
    pub fn filtered_feats(&self, character: Option<Character>) -> Vec<&Feat> {
        self.core.filtered_feats(&self.picker_search, character)
    }

    // ── Level-up choices ───────────────────────────────────────────────────

    /// Open the picker for the next queued level-up choice, unless one is open.
    pub fn drain_level_up_queue(&mut self) {
        if self.picker_mode != PickerMode::None {
            return;
        }
        match self.core.next_level_up_prompt() {
            Some(LevelUpPrompt::SubclassChoice { class_id, .. }) => {
                self.show_subclass_picker(class_id);
            }
            Some(LevelUpPrompt::AsiOrFeat { .. }) => self.open_asi_choice(),
            None => {}
        }
    }

    /// Open the ASI/Feat choice overlay.
    pub fn open_asi_choice(&mut self) {
        self.picker_mode = PickerMode::AsiFeatChoice;
        self.asi_choice_index = 0;
        self.asi_mode = AsiMode::PlusOneTwo;
        self.asi_ability_a = 0;
        self.asi_ability_b = 1;
        self.asi_ability_c = 2;
        self.picker_search.clear();
        self.picker_selected = 0;
        self.status_msg = "Level-up: choose ASI or Feat!".to_string();
    }

    pub fn confirm_asi_choice(&mut self) {
        if self.core.choose_asi(self.asi_ability_a, self.asi_ability_b) {
            self.picker_mode = PickerMode::None;
        }
    }

    /// Confirm a feat pick from the ASI/Feat choice overlay.
    pub fn confirm_feat_asi_choice(&mut self) {
        let Some(feat_id) = self
            .filtered_feats(self.active_character.clone())
            .get(self.picker_selected)
            .map(|f| f.id)
        else {
            return;
        };
        if self.core.choose_asi_feat(feat_id) {
            self.picker_mode = PickerMode::None;
        }
    }

    /// Open the subclass picker for a class (0 means the primary class).
    pub fn open_subclass_picker(&mut self, class_id: i32) {
        let class_id = if class_id == 0 {
            self.active_class_id
        } else {
            class_id
        };
        if self.core.load_subclasses(class_id) {
            self.show_subclass_picker(class_id);
        }
    }

    fn show_subclass_picker(&mut self, class_id: i32) {
        self.subclass_picker_class_id = class_id;
        self.picker_mode = PickerMode::SubclassPicker;
        self.picker_selected = 0;
    }

    /// Confirm the selected subclass from the SubclassPicker overlay.
    pub fn confirm_subclass_pick(&mut self) {
        let Some(subclass_id) = self
            .class_detail
            .as_ref()
            .and_then(|d| d.subclasses.get(self.picker_selected))
            .map(|s| s.subclass.id)
        else {
            return;
        };
        self.core
            .choose_subclass(self.subclass_picker_class_id, subclass_id);
        self.picker_mode = PickerMode::None;
    }

    // ── Notes ──────────────────────────────────────────────────────────────

    /// Save what was typed on the Notes tab.
    pub fn save_notes(&mut self) {
        self.core.save_notes(&self.notes_buffer);
    }

    // ── Lists ──────────────────────────────────────────────────────────────

    /// Keep the cursor inside a list that lost a row.
    fn stay_in_list(&mut self, len: usize) {
        self.selected_list_index = self.selected_list_index.min(len.saturating_sub(1));
    }
}
