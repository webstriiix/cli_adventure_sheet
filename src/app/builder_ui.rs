//! Cursors, searches and open popups of the character builder. What the player
//! chose is in `BuilderState`, in the core library.

use ratatui::widgets::{ListState, TableState};

use crate::widgets::picker::PickerState;
use adventure_sheet_core::text_input::TextInputState;

/// Tracks which stage the multi-step ASI / Feat modal is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AsiModalStage {
    /// Stage 1: choose between Stat Improvement or General Feat.
    #[default]
    Mode,
    /// Stage 2a: pick which stats to improve (+2 total across two slots).
    Stats,
    /// Stage 2b: pick a feat from the list.
    Feat,
}

/// State for the choice-picker modal opened when the user presses Enter on a
/// feature slot in the Class Manager feature list.
#[derive(Debug, Clone)]
#[allow(dead_code)] // fields populated for future feature-choice modal wiring
pub struct FeatureChoiceModal {
    /// The `ClassFeature.id` this modal is choosing for.
    pub feature_id: i32,
    /// Which slot index (0-based) within the feature is being filled.
    pub slot_index: usize,
    /// Human-readable title shown in the modal border.
    pub title: String,
    /// Full option list (pre-filtered for this feature type).
    pub options: Vec<String>,
    /// Live-filter search string.
    pub search: String,
    /// Cursor within the filtered result set.
    pub cursor: usize,
}

#[allow(dead_code)]
pub struct BuilderUi {
    /// True while the left pane is choosing a class to add as a multiclass.
    pub adding_multiclass: bool,
    /// Class id highlighted in the left list when Enter was pressed with one
    /// class already chosen; `Some` while the add-vs-replace popup is open.
    pub class_choice_prompt: Option<i32>,
    /// Selected option in the add-vs-replace popup (0 = add, 1 = replace).
    pub class_choice_cursor: usize,
    pub feat_picker_search: TextInputState,
    pub feat_picker_index: usize,
    pub class_search: TextInputState,
    pub bg_ability_step: usize,  // Which choice we are making
    pub bg_ability_focus: usize, // Which option in current choice is selected
    pub show_background_skill_replacement: bool, // Whether to show replacement modal when conflict detected
    /// Digit buffer for manual ability-score entry (1..=30).
    pub manual_score_buf: String,
    /// Set while the expertise picker modal is open.
    pub show_expertise_modal: bool,
    /// Search text and cursor for the expertise picker.
    pub expertise_search: TextInputState,
    pub expertise_cursor: usize,
    pub list_state: ListState,
    pub alignment_list_state: ListState,
    pub focus_index: usize,
    /// Shared Picker state for the Background step (list + detail pane).
    pub bg_picker: PickerState,
    /// Shared Picker state for the Species list in the Species step.
    pub race_picker: PickerState,
    /// Shared Picker state for the lineage/subrace list in the Species step.
    pub lineage_picker: PickerState,
    pub species_info_scroll: u16,
    pub lineage_choice_index: usize, // Lineage choice index currently highlighted in the Info panel
    pub species_picker_expanded_choice_idx: usize, // Set to usize::MAX when nothing is expanded
    pub species_picker_scroll: u16,  // Scroll offset for the detail picker
    pub show_subclass_modal: bool,
    pub show_feat_modal: bool,
    /// Origin ASI modal (Background step): +2/+1 vs +1/+1/+1 chooser.
    pub show_origin_asi_modal: bool,
    /// 0 = mode pick, 1 = pick +2 ability, 2 = pick +1 ability.
    pub origin_asi_stage: usize,
    pub origin_asi_cursor: usize,
    pub origin_asi_plus_two: Option<usize>,
    pub show_lineage_menu: bool,
    pub subclass_list_state: ListState,
    pub feat_list_state: ListState,
    pub lineage_list_state: ListState,
    /// TableState controlling the Level Progression table scroll/selection
    pub progression_table_state: TableState,
    pub ability_cursor: usize, // currently highlighted ability row
    pub equipment_cursor: usize,
    /// Index of the spell source (class or feat) on screen.
    pub spell_source_idx: usize,
    pub spell_cursor: usize,
    pub spell_level_filter: Option<i32>,
    pub spell_search: TextInputState,
    /// The player was told which spells are missing; Enter now goes on.
    pub spell_skip_armed: bool,
    /// Index of the highlighted row in the feature list panel (titles + slot sub-rows).
    pub feature_cursor: usize,
    /// ListState that drives scroll position for the feature list.
    pub feature_list_state: ListState,
    /// Active tab in the Class Manager right-panel: 0 = Features, 1 = Spells.
    pub class_active_tab: usize,
    /// `Some((title, description))` while the Ctrl+K feature detail modal is open.
    pub feature_detail_modal: Option<(String, String)>,
    /// Scroll offset for the feature detail modal body.
    pub feature_modal_scroll: u16,
    /// `Some(...)` while the choice-picker modal is open.
    /// Stores: (feature_id, slot_index, options list, current search, cursor).
    pub feature_choice_modal: Option<FeatureChoiceModal>,
    /// Skill choice modal state
    pub show_skill_choice_modal: bool,
    pub skill_choice_list_state: ListState,
    pub skill_choice_search: TextInputState,
    pub skill_choice_cursor: usize,
    pub skill_choice_slot: usize, // Which skill slot (0-indexed)
    pub show_progression_asi_modal: bool,
    pub show_progression_wm_modal: bool,
    pub progression_blink_tick: u64,
    /// Which stage the ASI modal is on.
    pub asi_modal_stage: AsiModalStage,
    /// Cursor inside the mode-selection stage (0 = Stats, 1 = Feat).
    pub asi_mode_cursor: usize,
    /// The two stat-slots for a +1/+1 or +2 choice.
    /// Each is `None` (unset) or `Some(stat_index)` where 0=STR…5=CHA.
    pub asi_stat_slots: [Option<usize>; 2],
    /// Which of the two stat-slots is currently active (0 or 1).
    pub asi_active_slot: usize,
    /// Whether a stat-picker sub-list is open for the active slot.
    pub asi_stat_picker_open: bool,
    /// Cursor within the 6-stat picker list.
    pub asi_stat_picker_cursor: usize,
    /// Search string for the feat picker inside the ASI modal.
    pub asi_feat_search: TextInputState,
    /// Cursor within the filtered feat list in the ASI modal.
    pub asi_feat_cursor: usize,
    /// Scroll state for the background detail panel
    pub bg_detail_scroll: u16,
    /// Scroll state for the background skill picker
    pub bg_skill_scroll: u16,
    /// Background skill picker cursor
    pub bg_skill_cursor: usize,
    pub background_skill_replacement_modal_open: bool,
    pub background_skill_replacement_search: TextInputState,
    pub background_skill_replacement_cursor: usize,
}

impl Default for BuilderUi {
    fn default() -> Self {
        Self {
            adding_multiclass: false,
            class_choice_prompt: None,
            class_choice_cursor: 0,
            feat_picker_search: TextInputState::new(0),
            feat_picker_index: 0,
            class_search: TextInputState::new(0),
            bg_ability_step: 0,
            bg_ability_focus: 0,
            manual_score_buf: String::new(),
            show_expertise_modal: false,
            expertise_search: TextInputState::new(0),
            expertise_cursor: 0,
            list_state: ListState::default().with_selected(Some(0)),
            alignment_list_state: ListState::default().with_selected(Some(0)),
            focus_index: 0,
            bg_picker: PickerState::new(false, 0),
            race_picker: PickerState::new(false, 0),
            lineage_picker: PickerState::new(false, 0),
            species_info_scroll: 0,
            lineage_choice_index: 0,
            species_picker_expanded_choice_idx: usize::MAX,
            species_picker_scroll: 0,
            show_subclass_modal: false,
            show_feat_modal: false,
            show_origin_asi_modal: false,
            origin_asi_stage: 0,
            origin_asi_cursor: 0,
            origin_asi_plus_two: None,
            show_lineage_menu: false,
            subclass_list_state: ListState::default().with_selected(Some(0)),
            feat_list_state: ListState::default().with_selected(Some(0)),
            lineage_list_state: ListState::default().with_selected(Some(0)),
            progression_table_state: TableState::default().with_selected(Some(0)),
            ability_cursor: 0,
            equipment_cursor: 0,
            spell_source_idx: 0,
            spell_cursor: 0,
            spell_level_filter: None,
            spell_search: TextInputState::new(0),
            spell_skip_armed: false,
            feature_cursor: 0,
            feature_list_state: ListState::default().with_selected(Some(0)),
            class_active_tab: 0,
            feature_detail_modal: None,
            feature_modal_scroll: 0,
            feature_choice_modal: None,
            show_skill_choice_modal: false,
            skill_choice_list_state: ListState::default().with_selected(Some(0)),
            skill_choice_search: TextInputState::new(0),
            skill_choice_cursor: 0,
            skill_choice_slot: 0,
            show_progression_asi_modal: false,
            show_progression_wm_modal: false,
            progression_blink_tick: 0,
            asi_modal_stage: AsiModalStage::Mode,
            asi_mode_cursor: 0,
            asi_stat_slots: [None, None],
            asi_active_slot: 0,
            asi_stat_picker_open: false,
            asi_stat_picker_cursor: 0,
            asi_feat_search: TextInputState::new(0),
            asi_feat_cursor: 0,
            bg_detail_scroll: 0,
            bg_skill_scroll: 0,
            bg_skill_cursor: 0,
            show_background_skill_replacement: false,
            background_skill_replacement_modal_open: false,
            background_skill_replacement_search: TextInputState::new(0),
            background_skill_replacement_cursor: 0,
        }
    }
}
