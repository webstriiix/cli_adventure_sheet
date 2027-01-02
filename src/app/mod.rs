//! The app: what is on screen, around the data and rules of the core library.

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Frame;
use ratatui::widgets::{ListState, TableState};
use uuid::Uuid;

use crate::client::ApiClient;
use crate::ui;
use crate::ui::dice_screen::DiceScreen;
use crate::ui::fx::Fx;
use crate::ui::shortcuts::Shortcuts;
use crate::widgets::text_input::TextInputState;
use adventure_sheet_core::Core;
pub use adventure_sheet_core::LevelUpPrompt;
use adventure_sheet_core::builder::state::BuilderState;
use adventure_sheet_core::builder::submit::SubmissionFailure;
use adventure_sheet_core::sheet::actions_view::ActionsSubTab;

mod builder_ui;
mod characters;
pub mod dice;
pub mod dice_table;
pub mod events;
mod mouse;
mod pickers;
pub mod server;
pub mod ui_state;
pub mod wake;

#[cfg(test)]
mod actions_view_tests;
#[cfg(test)]
mod builder_save_tests;
#[cfg(test)]
mod builder_wait_tests;
#[cfg(test)]
mod multiclass_tests;
#[cfg(test)]
mod refresh_tests;

pub use builder_ui::{AsiModalStage, BuilderUi};
use dice::{DiceTray, RollMenu, SlotMenu};
pub use mouse::{Click, Mouse};
use ui_state::{
    AsiMode, AuthMode, DraftResumePrompt, EditSection, FeaturesSubTab, HpPrompt, ImportPrompt,
    MulticlassSection, PickerMode, Screen, SheetTab,
};

/// The whole app. It derefs to [`Core`], so `app.active_character` and
/// `app.long_rest()` work directly.
pub struct App {
    /// The account, the characters and the rules, which know nothing of screens.
    pub core: Core,
    /// Cursors and popups of the character builder.
    pub builder_ui: BuilderUi,

    // ── Global navigation ────────────────────────────────────────────────────
    pub screen: Screen,
    pub should_quit: bool,
    pub mouse: Mouse,
    /// The list of every key, while it is open.
    pub shortcuts: Option<Shortcuts>,
    /// The animations.
    pub fx: Fx,

    // ── Server screen ────────────────────────────────────────────────────────
    pub server_input: TextInputState,
    /// Why the last address was refused.
    pub server_error: String,
    /// Where `Esc` leads. `None` = first run, there is nothing to go back to.
    pub server_back: Option<Screen>,

    /// Opens a web page. Replaced where no browser may open.
    pub open_page: fn(&str) -> std::io::Result<()>,

    // ── Auth screen ──────────────────────────────────────────────────────────
    pub auth_mode: AuthMode,
    /// [username, password, confirm_password]
    pub auth_fields: [String; 3],
    pub auth_focus: usize,

    // ── Character list ───────────────────────────────────────────────────────
    pub selected_char: usize,
    pub char_list_state: ListState,
    /// Pending delete confirmation overlay.
    pub delete_confirm: bool,
    /// Resume-or-discard prompt shown when a local builder draft exists at
    /// "new character" time. `None` = no prompt.
    pub draft_resume_prompt: Option<DraftResumePrompt>,
    /// Import-from-JSON popup on the character list. `None` = closed.
    pub import_prompt: Option<ImportPrompt>,
    /// Set when a builder submission failed; drives the failure screen.
    pub submission_failure: Option<SubmissionFailure>,
    /// Ctrl+C was pressed while a save runs. A second press quits.
    pub quit_asked: bool,

    // ── Character sheet tabs / focus ─────────────────────────────────────────
    pub sheet_tab: SheetTab,
    pub sheet_tab_index: usize,
    pub actions_sub_tab: ActionsSubTab,
    pub features_sub_tab: FeaturesSubTab,
    pub sidebar_focused: bool,
    pub content_scroll: usize,
    /// Last useful `content_scroll` of the info tabs, known once drawn.
    pub content_scroll_max: std::cell::Cell<usize>,

    // ── Widget list/table states ─────────────────────────────────────────────
    pub actions_list_state: ListState,
    pub picker_list_state: ListState,
    pub sheet_table_state: TableState,

    // ── Modals ───────────────────────────────────────────────────────────────
    /// `Some((title, body))` while the action-detail modal is open.
    pub actions_detail_modal: Option<(String, String)>,
    /// `Some((title, body))` while the spell-detail modal is open.
    pub spell_detail_modal: Option<(String, String)>,
    /// `Some((title, body))` while a condition's description or the speed's
    /// details are open, both from the Core Stats tab and the conditions list.
    pub core_stats_detail_modal: Option<(String, String)>,
    /// `Some((title, body))` while the inventory-item modal is open.
    pub inventory_item_detail_modal: Option<(String, String)>,

    /// Asks for damage or healing.
    pub hp_prompt: Option<HpPrompt>,
    /// The selected row of the export menu, while it is open.
    pub export_menu: Option<usize>,

    // ── Dice ─────────────────────────────────────────────────────────────────
    /// The roll on the table, while its popup is open.
    pub dice: Option<DiceTray>,
    /// Draws the popup's picture, and holds what that takes.
    pub dice_screen: DiceScreen,
    pub roll_menu: Option<RollMenu>,
    /// The slot levels of a spell, while the player picks one.
    pub slot_menu: Option<SlotMenu>,
    /// The last results as `(title, total)`, newest first.
    pub roll_log: Vec<(String, i32)>,

    // ── Spell tab UI ─────────────────────────────────────────────────────────
    /// `None` = All, `Some(0)` = cantrips, `Some(1-9)` = spell levels.
    pub spell_level_filter: Option<i32>,
    /// 0 = All, 1 = Cantrips, 2 = 1st, …, 10 = 9th.
    pub spell_level_tab_index: usize,

    // ── Notes tab UI ─────────────────────────────────────────────────────────
    pub editing_notes: bool,
    pub notes_buffer: String,
    /// Byte offset of the cursor within `notes_buffer`.
    pub notes_cursor: usize,

    // ── Picker overlay ───────────────────────────────────────────────────────
    pub picker_mode: PickerMode,
    pub picker_search: String,
    pub picker_selected: usize,
    pub selected_list_index: usize,

    // ── ASI / Feat choice overlay ────────────────────────────────────────────
    /// 0 = ability A, 1 = ability B, 2 = confirm.
    pub asi_choice_index: usize,
    pub asi_ability_a: usize,
    pub asi_ability_b: usize,
    pub asi_ability_c: usize,
    pub asi_mode: AsiMode,
    /// `true` when `FeatPicker` was opened from the ASI choice overlay.
    pub asi_feat_mode: bool,

    // ── Inventory tab UI ─────────────────────────────────────────────────────
    /// 0 = PP, 1 = GP, 2 = EP, 3 = SP, 4 = CP.
    pub currency_selected: usize,

    // ── Proficiency editing overlay ──────────────────────────────────────────
    pub editing_proficiencies: bool,
    pub selected_ability_idx: usize,

    // ── Edit character screen ────────────────────────────────────────────────
    pub edit_character_id: Option<Uuid>,
    /// Total level and XP when the screen opened, to tell what was edited.
    pub edit_original_level: i32,
    pub edit_original_xp: i32,
    /// `true` → return to `CharacterSheet`; `false` → return to `CharacterList`.
    pub edit_return_to_sheet: bool,
    pub edit_field_index: usize,
    /// Text buffers: [name, xp, level, max_hp, cur_hp, temp_hp, str, dex, con, int, wis, cha, inspiration]
    pub edit_buffers: [String; 14],
    /// Species when the edit screen was opened.
    pub edit_original_race_id: Option<i32>,
    pub edit_race_index: usize,
    pub edit_class_index: usize,
    pub edit_subclass_index: usize,
    /// `true` when the user has an explicit subclass selection (either loaded
    /// from the character's existing subclass, or chosen by navigating the list).
    /// When `false`, `None` is sent for `subclass_id` on save.
    pub edit_subclass_selected: bool,
    pub edit_bg_index: usize,
    pub edit_race_state: ListState,
    pub edit_class_state: ListState,
    pub edit_subclass_state: ListState,
    pub edit_bg_state: ListState,
    pub edit_section: EditSection,

    // ── Multiclass picker (within edit screen) ───────────────────────────────
    pub multiclass_section: MulticlassSection,
    pub multiclass_add_index: usize,
    pub multiclass_add_state: ListState,
    pub multiclass_selected: usize,

    // ── Subclass picker overlay ──────────────────────────────────────────────
    pub subclass_picker_class_id: i32,

    // ── Level-up prompt ──────────────────────────────────────────────────────
    /// The prompt currently shown in the edit-screen overlay.
    pub level_up_current: Option<LevelUpPrompt>,
}

impl std::ops::Deref for App {
    type Target = Core;
    fn deref(&self) -> &Core {
        &self.core
    }
}

impl std::ops::DerefMut for App {
    fn deref_mut(&mut self) -> &mut Core {
        &mut self.core
    }
}

impl App {
    /// The app, logged in when a login is saved.
    pub fn new(client: ApiClient, rt: tokio::runtime::Handle) -> Self {
        let mut app = Self::without_session(client, rt);
        if app.core.restore_session() {
            app.screen = Screen::CharacterList;
        }
        app.keep_character_selected(None);
        app
    }

    /// The app on its login screen, even when a login is saved.
    fn without_session(client: ApiClient, rt: tokio::runtime::Handle) -> Self {
        Self {
            core: Core::new(client, rt),
            builder_ui: BuilderUi::default(),
            screen: Screen::Login,
            should_quit: false,
            mouse: Mouse::default(),
            shortcuts: None,
            fx: Fx::default(),

            server_input: TextInputState::new(200),
            server_error: String::new(),
            server_back: None,
            open_page: wake::open_in_browser,

            auth_mode: AuthMode::Login,
            auth_fields: [String::new(), String::new(), String::new()],
            auth_focus: 0,

            selected_char: 0,
            char_list_state: ListState::default().with_selected(Some(0)),
            delete_confirm: false,
            draft_resume_prompt: None,
            import_prompt: None,
            submission_failure: None,
            quit_asked: false,

            sheet_tab: SheetTab::CoreStats,
            sheet_tab_index: 0,
            actions_sub_tab: ActionsSubTab::All,
            features_sub_tab: FeaturesSubTab::All,
            sidebar_focused: true,
            content_scroll: 0,
            content_scroll_max: std::cell::Cell::new(0),

            actions_list_state: ListState::default().with_selected(Some(0)),
            picker_list_state: ListState::default().with_selected(Some(0)),
            sheet_table_state: TableState::default().with_selected(Some(0)),

            actions_detail_modal: None,
            spell_detail_modal: None,
            core_stats_detail_modal: None,
            inventory_item_detail_modal: None,
            hp_prompt: None,
            export_menu: None,

            dice: None,
            dice_screen: DiceScreen::default(),
            roll_menu: None,
            slot_menu: None,
            roll_log: Vec::new(),

            spell_level_filter: None,
            spell_level_tab_index: 0,

            editing_notes: false,
            notes_buffer: String::new(),
            notes_cursor: 0,

            picker_mode: PickerMode::None,
            picker_search: String::new(),
            picker_selected: 0,
            selected_list_index: 0,

            asi_choice_index: 0,
            asi_ability_a: 0,
            asi_ability_b: 1,
            asi_ability_c: 2,
            asi_mode: AsiMode::PlusOneTwo,
            asi_feat_mode: false,

            currency_selected: 0,

            editing_proficiencies: false,
            selected_ability_idx: 0,

            edit_character_id: None,
            edit_original_level: 1,
            edit_original_xp: 0,
            edit_return_to_sheet: false,
            edit_field_index: 0,
            edit_buffers: Default::default(),
            edit_original_race_id: None,
            edit_race_index: 0,
            edit_class_index: 0,
            edit_subclass_index: 0,
            edit_subclass_selected: false,
            edit_bg_index: 0,
            edit_race_state: ListState::default().with_selected(Some(0)),
            edit_class_state: ListState::default().with_selected(Some(0)),
            edit_subclass_state: ListState::default().with_selected(Some(0)),
            edit_bg_state: ListState::default().with_selected(Some(0)),
            edit_section: EditSection::Fields,

            multiclass_section: MulticlassSection::List,
            multiclass_add_index: 0,
            multiclass_add_state: ListState::default().with_selected(Some(0)),
            multiclass_selected: 0,

            subclass_picker_class_id: 0,

            level_up_current: None,
        }
    }

    pub fn logout(&mut self) {
        self.core.logout();
        self.screen = Screen::Login;
    }

    /// Start the character builder over.
    pub fn reset_builder(&mut self) {
        self.core.builder = BuilderState::default();
        self.builder_ui = BuilderUi::default();
    }

    /// Restore the builder from a saved draft.
    pub fn apply_draft(&mut self, draft: &adventure_sheet_core::builder::draft::BuilderDraft) {
        self.core.apply_draft(draft);
        self.builder_ui.adding_multiclass = false;
        self.builder_ui.focus_index = 0;
    }

    // ── Render dispatch ──

    pub fn render(&mut self, frame: &mut Frame) {
        self.mouse.clear();
        match self.screen {
            Screen::Server => ui::server::render(self, frame),
            Screen::Login => ui::login::render(self, frame),
            Screen::CharacterList => ui::char_list::render(self, frame),
            Screen::CharacterBuilder => ui::builder::render(self, frame),
            Screen::CharacterSheet => ui::sheet::render(self, frame),
            Screen::EditCharacter => ui::edit_character::render(self, frame),
        }
        ui::shortcuts::render(self, frame);
        ui::wake::render(self, frame);
        self.mouse.draw_hover(frame.buffer_mut());
        let now = ui::fx::Snapshot::of(self);
        self.fx.draw(now, &self.mouse, frame.buffer_mut());
    }

    // ── Event dispatch ──

    pub fn handle_event(&mut self, event: Event) {
        match event {
            // Windows also reports that a key was let go.
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                self.fx.skip();
                self.handle_key(key);
            }
            Event::Mouse(mouse) => self.handle_mouse(mouse),
            _ => {}
        }
    }

    fn handle_key(&mut self, key: KeyEvent) {
        // Keys typed on the login screen spell out the password.
        if self.screen != Screen::Login {
            tracing::debug!("Input event: {key:?}");
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            // A save in progress is not quit at once: a second press does that.
            if self.core.saving().is_some() && !self.quit_asked {
                self.quit_asked = true;
                return;
            }
            self.should_quit = true;
            return;
        }
        // While a save runs, every other key is ignored.
        if self.core.saving().is_some() {
            return;
        }

        if key.code == wake::KEY && self.wake().is_some() {
            self.wake_server();
            return;
        }

        if ui::shortcuts::handle_key(self, key) {
            return;
        }

        match self.screen {
            Screen::Server => crate::app::events::server::handle_server_key(self, key),
            Screen::Login => crate::app::events::auth::handle_login_key(self, key),
            Screen::CharacterList => {
                crate::app::events::character_list::handle_char_list_key(self, key)
            }
            Screen::CharacterBuilder => crate::ui::builder::handle_key(self, key),
            Screen::CharacterSheet => crate::app::events::sheet::handle_sheet_key(self, key),
            Screen::EditCharacter => crate::app::events::edit::handle_edit_character_key(self, key),
        }
    }

    /// Open a tab of the sheet at its top.
    pub fn open_sheet_tab(&mut self, index: usize) {
        self.sheet_tab_index = index;
        self.sheet_tab = SheetTab::ALL[index];
        self.content_scroll = 0;
        self.selected_list_index = 0;
    }

    /// Show the spells of one level: 0 = all, 1 = cantrips, 2 = 1st, ...
    pub fn select_spell_level(&mut self, tab: usize) {
        self.spell_level_tab_index = tab;
        self.spell_level_filter = tab.checked_sub(1).map(|level| level as i32);
        self.selected_list_index = 0;
    }
}
