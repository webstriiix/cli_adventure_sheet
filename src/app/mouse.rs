//! Clicks, hovering and the wheel.
//!
//! While a screen is drawn it notes what can be clicked, and where. A click
//! moves the cursor there and then presses the key that does the same, so the
//! mouse can do nothing that the keyboard cannot.

use std::cell::{Cell, RefCell};

use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::{Color, Modifier},
};

use crate::app::App;
use crate::app::dice::{RollKind, RollMenu, RollRequest};
use crate::app::ui_state::{FeaturesSubTab, HpKind, PickerMode, Screen, SheetTab};
use crate::models::rules::{ABILITY_NAMES, SKILLS};
use adventure_sheet_core::sheet::actions_view::ActionsSubTab;

/// Background of what is under the pointer.
const HOVER: Color = Color::Rgb(38, 38, 60);

/// What a click does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Click {
    /// Nothing, and neither does what lies under it.
    Nothing,
    Key(KeyCode),
    /// A tab in the menu of the sheet.
    Tab(usize),
    ActionsTab(ActionsSubTab),
    FeaturesTab(FeaturesSubTab),
    SpellLevel(usize),
    /// A row of the open tab.
    Row(usize),
    /// A cell of an inventory row that a key switches on and off.
    Switch(usize, char),
    Currency(usize),
    /// Spell slots of a level, counted from 0.
    Slots(usize),
    Initiative,
    /// The speed box: its details, with a right or left click.
    Speed,
    Ability(usize),
    Save(usize),
    HitDice,
    DeathSave,
    Hp,
    HpKind(HpKind),
    /// Add to the typed amount.
    HpAmount(i32),
    PickerRow(usize),
    MenuRow(usize),
    Character(usize),
}

/// What the last drawn frame has where.
#[derive(Default)]
pub struct Mouse {
    /// Later spots lie on top of earlier ones.
    spots: RefCell<Vec<(Rect, Click)>>,
    /// Where the pointer is, once it moved.
    at: Option<Position>,

    // Places that the effects need.
    /// The cursor of the list in use.
    pub cursor: Cell<Option<Rect>>,
    /// The open tab.
    pub content: Cell<Rect>,
    pub hp_bar: Cell<Option<Rect>>,
    /// The popup on top, and the screen without popups.
    pub popup: Cell<Option<Rect>>,
    pub under_popup: RefCell<Option<Buffer>>,
}

impl Mouse {
    /// Forget the last frame.
    pub fn clear(&mut self) {
        *self = Self {
            at: self.at,
            ..Self::default()
        };
    }

    pub fn add(&self, area: Rect, click: Click) {
        self.spots.borrow_mut().push((area, click));
    }

    /// Note a popup that is about to be drawn over everything so far. A click
    /// beside it does `outside`.
    pub fn open_popup(&self, buf: &Buffer, popup: Rect, outside: Click) {
        let mut spots = self.spots.borrow_mut();
        spots.clear();
        spots.extend([(buf.area, outside), (popup, Click::Nothing)]);
        self.under_popup
            .borrow_mut()
            .get_or_insert_with(|| buf.clone());
        self.cursor.set(None);
        self.popup.set(Some(popup));
    }

    /// Note the rows of a list that shows one line per row from `offset` on.
    pub fn add_rows(
        &self,
        area: Rect,
        offset: usize,
        count: usize,
        selected: Option<usize>,
        click: impl Fn(usize) -> Click,
    ) {
        for (y, i) in (area.top()..area.bottom()).zip(offset..count) {
            let row = Rect::new(area.x, y, area.width, 1);
            self.add(row, click(i));
            if selected == Some(i) {
                self.cursor.set(Some(row));
            }
        }
    }

    /// Note texts that follow each other on a line, given as width and click.
    pub fn add_line(&self, line: Rect, parts: impl IntoIterator<Item = (usize, Option<Click>)>) {
        let mut x = line.x;
        for (width, click) in parts {
            let end = x.saturating_add(width as u16).min(line.right());
            if let Some(click) = click
                && end > x
            {
                self.add(Rect::new(x, line.y, end - x, 1), click);
            }
            x = end;
        }
    }

    /// Make the key hints in `area` clickable: a key in bold and then what it
    /// does, such as "**S/L** short/long rest".
    pub fn add_hints(&self, buf: &Buffer, area: Rect) {
        let area = area.intersection(buf.area);
        for y in area.rows().map(|row| row.y) {
            // The text of the line in pieces of the same boldness.
            let mut pieces: Vec<(bool, u16, String)> = Vec::new();
            for x in area.left()..area.right() {
                let cell = &buf[(x, y)];
                let bold = cell.modifier.contains(Modifier::BOLD);
                match pieces.last_mut() {
                    Some((last, _, text)) if *last == bold => text.push_str(cell.symbol()),
                    _ => pieces.push((bold, x, cell.symbol().to_string())),
                }
            }
            for (i, (bold, x, text)) in pieces.iter().enumerate() {
                if *bold {
                    let label = pieces.get(i + 1).map(|(_, x, text)| (*x, text.as_str()));
                    for (from, to, key) in hint_keys(*x, text, label) {
                        let area = Rect::new(from, y, to - from, 1).intersection(area);
                        self.add(area, Click::Key(key));
                    }
                }
            }
        }
    }

    /// Make every "[Enter]" in `area` clickable, along with the words after it.
    pub fn add_brackets(&self, buf: &Buffer, area: Rect) {
        let area = area.intersection(buf.area);
        for y in area.rows().map(|row| row.y) {
            let cells: Vec<&str> = (area.left()..area.right())
                .map(|x| buf[(x, y)].symbol())
                .collect();
            let mut x = 0;
            while let Some(start) = cells[x..].iter().position(|c| *c == "[").map(|i| x + i) {
                let Some(end) = cells[start..].iter().position(|c| *c == "]") else {
                    break;
                };
                let end = start + end;
                x = end + 1;
                let Some(key) = key_named(&cells[start + 1..end].concat()) else {
                    continue;
                };
                // The words end at a gap of two spaces, a bracket or a border.
                let words = (x..cells.len())
                    .find(|&i| {
                        let gap = cells[i] == " " && cells.get(i + 1).is_none_or(|c| *c == " ");
                        gap || matches!(cells[i], "[" | "│")
                    })
                    .unwrap_or(cells.len());
                let spot = Rect::new(area.x + start as u16, y, (words - start) as u16, 1);
                self.add(spot, Click::Key(key));
                x = words;
            }
        }
    }

    /// Where something can be clicked.
    pub fn area_of(&self, wanted: impl Fn(Click) -> bool) -> Option<Rect> {
        let spots = self.spots.borrow();
        spots.iter().find(|(_, c)| wanted(*c)).map(|(r, _)| *r)
    }

    fn spot(&self) -> Option<(Rect, Click)> {
        let at = self.at?;
        let spots = self.spots.borrow();
        spots.iter().rev().find(|(r, _)| r.contains(at)).copied()
    }

    /// Mark what is under the pointer.
    pub fn draw_hover(&self, buf: &mut Buffer) {
        let Some((area, click)) = self.spot() else {
            return;
        };
        if click == Click::Nothing || area == buf.area {
            return;
        }
        for position in area.intersection(buf.area).positions() {
            let cell = &mut buf[position];
            if cell.bg == Color::Reset {
                cell.bg = HOVER;
            }
        }
    }
}

fn key_named(name: &str) -> Option<KeyCode> {
    let mut chars = name.chars();
    let only = chars.next().filter(|_| chars.next().is_none());
    Some(match name {
        "Esc" => KeyCode::Esc,
        "Enter" => KeyCode::Enter,
        "Up" | "↑" => KeyCode::Up,
        "Down" | "↓" => KeyCode::Down,
        "Left" | "←" => KeyCode::Left,
        "Right" | "→" => KeyCode::Right,
        "Tab" => KeyCode::Tab,
        "S-Tab" => KeyCode::BackTab,
        _ => KeyCode::Char(only.filter(|c| !c.is_whitespace())?),
    })
}

/// Where the keys of one hint can be clicked, as from, to and key.
fn hint_keys(x: u16, keys: &str, label: Option<(u16, &str)>) -> Vec<(u16, u16, KeyCode)> {
    let width = |text: &str| text.chars().count() as u16;
    let mut found = Vec::new();
    let names: Vec<&str> = match keys {
        "↑↓" => vec!["↑", "↓"],
        _ => keys.split('/').collect(),
    };
    let gap = u16::from(keys.contains('/'));
    let mut at = x;
    for name in &names {
        let end = at + width(name);
        if let Some(key) = key_named(name) {
            found.push((at, end, key));
        }
        at = end + gap;
    }
    let Some((label_x, label)) = label else {
        return found;
    };
    if found.len() != names.len() {
        return found;
    }

    // "short/long rest" belongs to its keys one by one, "back" to both.
    let words = label.trim_end();
    let parts: Vec<&str> = words.split('/').collect();
    if parts.len() == found.len() {
        let mut at = label_x;
        for (part, key) in parts.iter().zip(found.clone()) {
            let end = at + width(part);
            found.push((at, end, key.2));
            at = end + 1;
        }
    } else if matches!(found[0].2, KeyCode::Esc | KeyCode::Enter) {
        found.push((label_x, label_x + width(words), found[0].2));
    }
    found
}

impl App {
    pub fn handle_mouse(&mut self, event: MouseEvent) {
        self.mouse.at = Some(Position::new(event.column, event.row));
        if self.core.saving().is_some() {
            return;
        }
        match event.kind {
            MouseEventKind::Down(button @ (MouseButton::Left | MouseButton::Right)) => {
                if let Some((_, click)) = self.mouse.spot() {
                    self.click(click, button == MouseButton::Right);
                }
            }
            MouseEventKind::ScrollUp => self.scroll(false),
            MouseEventKind::ScrollDown => self.scroll(true),
            _ => {}
        }
    }

    fn press(&mut self, key: KeyCode) {
        self.handle_key(KeyEvent::from(key));
    }

    /// Do what `click` stands for. The right button shows details.
    fn click(&mut self, click: Click, right: bool) {
        if self.screen == Screen::CharacterSheet
            && !self.level_up_queue.is_empty()
            && !self.popup_open()
        {
            // Any key shows the next choice.
            self.press(KeyCode::Null);
            return;
        }
        // Leave what is being edited, as the keyboard has to.
        let elsewhere = !matches!(click, Click::Nothing | Click::Key(_) | Click::Save(_));
        if elsewhere && self.screen == Screen::CharacterSheet {
            if self.editing_notes {
                self.press(KeyCode::Esc);
            }
            self.editing_proficiencies = false;
        }

        match click {
            Click::Nothing => {}
            Click::Key(key) => {
                let on_sheet = self.screen == Screen::CharacterSheet && !self.popup_open();
                // The hints in a tab are for its keys, not for the menu's.
                if on_sheet && !self.editing_notes && self.pointer_in_content() {
                    self.sidebar_focused = false;
                }
                self.press(key);
            }
            Click::Tab(i) => {
                self.open_sheet_tab(i);
                self.sidebar_focused = false;
            }
            Click::ActionsTab(tab) => {
                self.sidebar_focused = false;
                crate::app::events::sheet::select_sub_tab(self, tab);
            }
            Click::FeaturesTab(tab) => {
                self.sidebar_focused = false;
                self.content_scroll = 0;
                self.features_sub_tab = tab;
            }
            Click::SpellLevel(i) => {
                self.sidebar_focused = false;
                self.select_spell_level(i);
            }
            Click::Row(i) => self.click_row(i, right),
            Click::Switch(i, key) => {
                self.select_row(i);
                self.press(KeyCode::Char(key));
            }
            Click::Currency(i) => {
                self.sidebar_focused = false;
                self.currency_selected = i;
            }
            Click::Slots(i) if right => {
                if !self.refuse_while_sheet_refreshes() {
                    self.recover_spell_slot(i);
                }
            }
            Click::Slots(i) => {
                if !self.refuse_while_sheet_refreshes() {
                    self.spend_spell_slot(i);
                }
            }
            Click::Initiative => self.start_roll(self.initiative_roll()),
            Click::Speed => crate::app::events::sheet::open_speed_detail(self),
            Click::Ability(i) => self.roll_named(&format!("{} check", ABILITY_NAMES[i])),
            Click::Save(i) if self.editing_proficiencies => {
                self.selected_ability_idx = i;
                self.press(KeyCode::Enter);
            }
            Click::Save(i) => self.roll_named(&format!("{} save", ABILITY_NAMES[i])),
            // A list to choose from, because rolling spends the die.
            Click::HitDice => {
                self.open_roll_menu();
                self.roll_menu = Some(RollMenu {
                    query: "Hit die".into(),
                    ..RollMenu::default()
                });
            }
            Click::DeathSave => {
                if self
                    .active_character
                    .as_ref()
                    .is_some_and(|c| c.current_hp > 0)
                {
                    self.status_msg = "Death saves are rolled at 0 HP.".into();
                } else {
                    self.start_roll(RollRequest::new("Death save", RollKind::DeathSave));
                }
            }
            Click::Hp => self.open_hp_prompt(right),
            Click::HpKind(kind) => {
                if let Some(prompt) = &mut self.hp_prompt {
                    prompt.kind = kind;
                }
            }
            Click::HpAmount(amount) => self.add_to_hp_prompt(amount),
            Click::PickerRow(i) => {
                self.picker_selected = i;
                // The right button shows what a condition does.
                if right && self.picker_mode == PickerMode::ConditionPicker {
                    self.press(KeyCode::Char('K'));
                } else {
                    self.press(KeyCode::Enter);
                }
            }
            Click::MenuRow(i) => {
                if let Some(menu) = &mut self.roll_menu {
                    menu.selected = i;
                    self.press(KeyCode::Enter);
                }
            }
            Click::Character(i) => {
                self.selected_char = i;
                self.char_list_state.select(Some(i));
                if !right {
                    self.press(KeyCode::Enter);
                }
            }
        }
    }

    fn select_row(&mut self, i: usize) {
        self.sidebar_focused = false;
        match self.sheet_tab {
            SheetTab::Actions => self.actions_list_state.select(Some(i)),
            _ => self.selected_list_index = i,
        }
    }

    /// Roll the row, or show its details when there is nothing to roll.
    fn click_row(&mut self, i: usize, right: bool) {
        self.select_row(i);
        match self.selected_roll() {
            Ok(Some(_)) if !right => self.roll_selected(None),
            _ => {
                self.status_msg.clear();
                self.press(KeyCode::Char('K'));
            }
        }
    }

    fn roll_named(&mut self, title: &str) {
        let rolls = self.core.roll_choices(title);
        if let Some(roll) = rolls.into_iter().find(|roll| roll.title == title) {
            self.start_roll(roll);
        }
    }

    pub fn popup_open(&self) -> bool {
        self.shortcuts.is_some()
            || self.picker_mode != PickerMode::None
            || self.actions_detail_modal.is_some()
            || self.spell_detail_modal.is_some()
            || self.core_stats_detail_modal.is_some()
            || self.inventory_item_detail_modal.is_some()
            || self.hp_prompt.is_some()
            || self.export_menu.is_some()
            || self.roll_menu.is_some()
            || self.slot_menu.is_some()
            || self.dice.is_some()
    }

    fn pointer_in_content(&self) -> bool {
        self.mouse
            .at
            .is_some_and(|at| self.mouse.content.get().contains(at))
    }

    fn scroll(&mut self, down: bool) {
        if self.screen == Screen::CharacterSheet && !self.popup_open() && !self.editing_notes {
            let in_menu = self
                .mouse
                .at
                .is_some_and(|at| at.x < self.mouse.content.get().x);
            self.sidebar_focused = in_menu;
            if !in_menu && self.at_the_end(down) {
                return;
            }
        }
        self.press(if down { KeyCode::Down } else { KeyCode::Up });
    }

    /// Whether the cursor would jump to the other end of its list, which is
    /// handy on the keyboard but not with a wheel.
    fn at_the_end(&self, down: bool) -> bool {
        let (at, count) = match self.sheet_tab {
            SheetTab::Skills => (self.selected_list_index, SKILLS.len()),
            SheetTab::Actions => {
                let rows = self.action_rows(self.actions_sub_tab);
                let count = rows.iter().filter(|r| r.is_selectable()).count();
                (self.actions_list_state.selected().unwrap_or(0), count)
            }
            // These keys move through the saves instead.
            SheetTab::CoreStats => return true,
            _ => return false,
        };
        if down { at + 1 >= count } else { at == 0 }
    }
}

#[cfg(test)]
#[path = "mouse_tests.rs"]
mod tests;
