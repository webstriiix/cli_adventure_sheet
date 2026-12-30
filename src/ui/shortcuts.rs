//! The list of every key, with those of the open screen first. A new key of any
//! screen belongs in [`SECTIONS`] too.

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::app::ui_state::{EditSection, PickerMode, Screen, SheetTab};
use crate::app::{App, Click};
use crate::ui::sheet::popup;

/// The list while it is open.
#[derive(Debug, Default)]
pub struct Shortcuts {
    pub query: String,
    scroll: usize,
    /// How far it can scroll and how many lines fit, known once drawn.
    end: Cell<usize>,
    page: Cell<usize>,
}

struct Section {
    title: &'static str,
    keys: &'static [(&'static str, &'static str)],
}

const EVERYWHERE: &str = "Everywhere";
const ANY_TAB: &str = "Character sheet, every tab";

const SECTIONS: &[Section] = &[
    Section {
        title: EVERYWHERE,
        keys: &[
            ("?", "This list, where nothing is being typed"),
            ("F1", "This list, also while typing"),
            ("F5", "Wake the server, when it is asleep"),
            ("Ctrl+C", "Quit"),
        ],
    },
    Section {
        title: ANY_TAB,
        keys: &[
            ("x, then p", "Export as a PDF to print"),
            ("x, then j", "Export as JSON for Adventure Table"),
            ("r", "Roll the selected row (not in Features & Traits)"),
            ("R", "List of rolls, or type dice such as 2d6+3"),
            ("m", "Animations on or off"),
            ("Esc", "Back to the menu"),
            ("q", "Quit"),
        ],
    },
    Section {
        title: "Sheet menu",
        keys: &[
            ("Up/Down", "Choose a tab"),
            ("Enter, Right", "Go into the tab"),
            ("-", "Take damage"),
            ("+", "Heal"),
            ("e", "Edit the character in the builder"),
            ("E", "Edit the raw values"),
            ("Esc", "Back to the character list"),
        ],
    },
    Section {
        title: "Core Stats",
        keys: &[
            ("-", "Take damage"),
            ("+", "Heal"),
            ("i", "Inspiration on or off"),
            ("K", "Where the speed comes from"),
            ("s", "Death save success"),
            ("d", "Death save failure"),
            ("h", "Spend a hit die"),
            ("H", "Next hit die type"),
            ("S", "Short rest"),
            ("L", "Long rest"),
            ("c", "Conditions"),
            ("p", "Edit saving throw proficiencies"),
        ],
    },
    Section {
        title: "Skills",
        keys: &[
            ("Up/Down", "Choose a skill"),
            ("Enter, Space", "Change its proficiency"),
            ("A", "Roll the chosen skill with advantage"),
            ("S", "Roll the chosen skill with disadvantage"),
            ("N", "Roll the chosen skill with neither"),
        ],
    },
    Section {
        title: "Actions",
        keys: &[
            ("Left/Right", "Filter by kind of action"),
            ("Up/Down", "Choose an action"),
            ("K", "Details"),
            ("-", "Spend a use"),
            ("+", "Recover a use"),
            ("A", "Roll the chosen row with advantage"),
            ("S", "Roll the chosen row with disadvantage"),
            ("N", "Roll the chosen row with neither"),
        ],
    },
    Section {
        title: "Inventory",
        keys: &[
            ("Up/Down", "Choose an item"),
            ("a", "Add an item"),
            ("d", "Remove the item"),
            ("e", "Equip or unequip"),
            ("t", "Attune or end attunement"),
            ("+ / -", "One more / one less"),
            ("K", "Details"),
            ("c", "Next currency"),
            ("] / [", "Add / take away 1 coin"),
            ("} / {", "Add / take away 10 coins"),
        ],
    },
    Section {
        title: "Spells",
        keys: &[
            ("Up/Down", "Choose a spell"),
            ("Tab, Shift+Tab", "Filter by spell level"),
            ("a", "Add a spell"),
            ("d", "Remove the spell"),
            ("p", "Prepare or unprepare"),
            ("z", "Concentrate, or stop"),
            ("K", "Details"),
            ("A", "Roll the chosen spell with advantage"),
            ("S", "Roll the chosen spell with disadvantage"),
            ("N", "Roll the chosen spell with neither"),
            ("1-9", "Spend a spell slot of that level"),
            ("Shift+1-9", "Recover a spell slot (US keyboard)"),
        ],
    },
    Section {
        title: "Features & Traits",
        keys: &[
            ("Left/Right", "Filter by source"),
            ("Up/Down", "Scroll, or choose a feat"),
            ("u", "Spend a use of the chosen feat"),
            ("r", "Recover a use of the chosen feat"),
            ("a", "Ability score improvement or feat"),
            ("s", "Choose a subclass"),
            ("w", "Weapon mastery"),
            ("d", "Remove the chosen feat"),
        ],
    },
    Section {
        title: "Prof. & Training, Background",
        keys: &[("Up/Down", "Scroll")],
    },
    Section {
        title: "Notes",
        keys: &[
            ("e, Enter", "Write"),
            ("Esc", "Save and stop writing"),
            ("Up/Down", "Scroll"),
        ],
    },
    Section {
        title: "Dice",
        keys: &[
            ("Enter, Space", "Skip the animation"),
            ("r", "Roll again"),
            ("a", "Roll again with advantage"),
            ("s", "Roll again with disadvantage"),
            ("n", "Roll again with neither"),
            ("d", "Roll the damage of the attack"),
            ("c", "Roll the damage of a critical hit"),
            ("v", "Switch a Versatile weapon between one and two hands"),
            ("Esc, Enter", "Close"),
        ],
    },
    Section {
        title: "Damage and healing",
        keys: &[
            ("0-9", "Type the amount"),
            ("Up/Down", "One more / one less"),
            ("Tab", "Damage, healing or temporary HP"),
            ("- / + / t", "Damage / healing / temporary HP"),
            ("Enter", "Apply"),
        ],
    },
    Section {
        title: "Lists to choose from",
        keys: &[
            ("Type", "Search"),
            ("Up/Down", "Choose"),
            ("Tab, Shift+Tab", "Mode of the d20 rolls, in the roll list"),
            ("1-9", "Roll at that slot level, in the slot list"),
            ("+ / -", "Exhaustion level, on its row in the conditions"),
            ("K", "Details of a condition"),
            ("Enter", "Confirm"),
            ("Esc", "Close"),
        ],
    },
    Section {
        title: "Ability score improvement",
        keys: &[
            ("Tab, Up/Down", "Change the first ability"),
            ("Shift+Tab", "Change the second ability"),
            ("f", "Choose a feat instead"),
            ("Enter", "Confirm"),
        ],
    },
    Section {
        title: "Character list",
        keys: &[
            ("Up/Down", "Choose a character"),
            ("Enter", "Open it"),
            ("n", "New character"),
            ("i", "Import a character from a JSON file"),
            ("e", "Edit in the builder"),
            ("E", "Edit the raw values"),
            ("d", "Delete"),
            ("r", "Get everything from the server again"),
            ("s", "Change the server"),
            ("l", "Log out"),
            ("Esc", "Quit"),
        ],
    },
    Section {
        title: "Builder: class",
        keys: &[
            ("Type", "Search a class, on the left"),
            ("Enter", "Choose"),
            ("x", "Only 2024 classes, on the left"),
            ("Left/Right", "Class list / levels and choices"),
            ("+ / -", "Raise / lower the level"),
            ("a", "Add another class, on the right"),
            ("d", "Remove that class, on the right"),
            ("1-9, [ ]", "Switch between classes, on the right"),
            ("s", "Choose a subclass, on the right"),
            ("Ctrl+K", "Details of a feature"),
            ("Tab", "Next step"),
            ("Esc", "Leave and keep the draft"),
        ],
    },
    Section {
        title: "Builder: background",
        keys: &[
            ("Tab", "Search box / list"),
            ("a", "Ability scores, in the list"),
            ("f", "Origin feat, in the list"),
            ("r", "Replace a duplicate skill, in the list"),
            ("x", "Only 2024 backgrounds, in the list"),
            ("Enter", "Next step"),
            ("Esc", "Back"),
        ],
    },
    Section {
        title: "Builder: species",
        keys: &[
            ("Tab", "Search box / list / choices"),
            ("Enter", "Choose or open"),
            ("PgUp/PgDn", "Scroll the description"),
            ("x", "Only 2024 species, outside the search box"),
            ("Esc", "Back"),
        ],
    },
    Section {
        title: "Builder: languages",
        keys: &[("Space", "Choose"), ("Enter", "Next step"), ("Esc", "Back")],
    },
    Section {
        title: "Builder: ability scores",
        keys: &[
            ("Tab", "Standard array, point buy or manual"),
            ("+ / -", "Raise / lower the score"),
            ("o", "Ability scores of the background"),
            ("Enter", "Next step"),
            ("Esc", "Back"),
        ],
    },
    Section {
        title: "Builder: equipment",
        keys: &[
            ("Space, Enter", "Choose"),
            ("s", "Skip the equipment, or not"),
            ("Tab", "Next step"),
            ("Esc", "Back"),
        ],
    },
    Section {
        title: "Builder: spells",
        keys: &[
            ("Type", "Search"),
            ("Space", "Take the spell, or not"),
            ("Left/Right", "Filter by spell level"),
            ("Tab", "Next spell list"),
            ("Enter", "Next step"),
            ("Esc", "Back"),
        ],
    },
    Section {
        title: "Builder: summary",
        keys: &[
            ("Tab", "Name / personality / hit points"),
            ("Left/Right", "How hit points are counted"),
            ("Enter", "Save the character"),
            ("Esc", "Back"),
        ],
    },
    Section {
        title: "Edit raw values",
        keys: &[
            ("Tab, Shift+Tab", "Next / previous field"),
            ("Ctrl+S", "Save, from the fields on the left"),
            ("a", "Add a class, in the class levels"),
            ("+", "Raise a class level, in the class levels"),
            ("Esc", "Back"),
        ],
    },
    Section {
        title: "Login and server address",
        keys: &[
            ("Tab", "Next field"),
            ("Enter", "Log in, sign up or connect"),
            ("F2", "Login / sign up"),
            ("F3", "Change the server"),
            ("Ctrl+U", "Clear the server address"),
            ("Esc", "Back or quit"),
        ],
    },
];

/// The section of what is open now.
fn current(app: &App) -> &'static str {
    use adventure_sheet_core::builder::state::CharacterCreationStep as Step;
    match app.screen {
        Screen::Server | Screen::Login => "Login and server address",
        Screen::CharacterList => "Character list",
        Screen::EditCharacter => "Edit raw values",
        Screen::CharacterBuilder => match app.builder.step {
            Step::Class => "Builder: class",
            Step::Background => "Builder: background",
            Step::Species => "Builder: species",
            Step::Languages => "Builder: languages",
            Step::Abilities => "Builder: ability scores",
            Step::Equipment => "Builder: equipment",
            Step::Spells => "Builder: spells",
            Step::Summary => "Builder: summary",
        },
        Screen::CharacterSheet => match app.picker_mode {
            PickerMode::AsiFeatChoice => "Ability score improvement",
            PickerMode::None if app.hp_prompt.is_some() => "Damage and healing",
            PickerMode::None if app.roll_menu.is_some() || app.slot_menu.is_some() => {
                "Lists to choose from"
            }
            PickerMode::None if app.sidebar_focused => "Sheet menu",
            PickerMode::None => match app.sheet_tab {
                SheetTab::Proficiency | SheetTab::Background => "Prof. & Training, Background",
                tab => tab.label(),
            },
            _ => "Lists to choose from",
        },
    }
}

/// The sections to show: what is open now, what works around it, and the rest.
fn sections(app: &App, query: &str) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    let current = current(app);
    let mut sections: Vec<&Section> = SECTIONS.iter().collect();
    sections.sort_by_key(|section| match section.title {
        title if title == current => 0,
        ANY_TAB if app.screen == Screen::CharacterSheet => 1,
        EVERYWHERE => 2,
        _ => 3,
    });
    let query = query.trim().to_lowercase();
    let has = |text: &str| text.to_lowercase().contains(&query);
    sections
        .into_iter()
        .map(|section| {
            let all = has(section.title);
            let keys = section.keys.iter().copied();
            let keys = keys.filter(|(key, what)| all || has(what) || has(key));
            (section.title, keys.collect::<Vec<_>>())
        })
        .filter(|(_, keys)| !keys.is_empty())
        .collect()
}

/// Whether a `?` is text here, or an answer to a question.
fn takes_text(app: &App) -> bool {
    match app.screen {
        Screen::Server | Screen::Login | Screen::CharacterBuilder => true,
        Screen::EditCharacter => app.edit_section != EditSection::Multiclass,
        Screen::CharacterList => app.import_prompt.is_some() || app.delete_confirm,
        Screen::CharacterSheet => {
            app.editing_notes || app.picker_mode != PickerMode::None || app.roll_menu.is_some()
        }
    }
}

/// Handle a key that opens the list or is meant for it.
pub fn handle_key(app: &mut App, key: KeyEvent) -> bool {
    let Some(list) = &mut app.shortcuts else {
        let opens = match key.code {
            KeyCode::F(1) => true,
            KeyCode::Char('?') => !takes_text(app),
            _ => false,
        };
        // The picture of the dice would cover it.
        if !opens || app.dice.is_some() {
            return false;
        }
        app.shortcuts = Some(Shortcuts::default());
        return true;
    };
    let end = list.end.get();
    let page = list.page.get().max(1);
    let at = list.scroll.min(end);
    list.scroll = match key.code {
        KeyCode::Esc | KeyCode::Enter | KeyCode::F(1) | KeyCode::Char('?') => {
            app.shortcuts = None;
            return true;
        }
        KeyCode::Up => at.saturating_sub(1),
        KeyCode::Down => (at + 1).min(end),
        KeyCode::PageUp => at.saturating_sub(page),
        KeyCode::PageDown => (at + page).min(end),
        KeyCode::Home => 0,
        KeyCode::End => end,
        KeyCode::Backspace => {
            list.query.pop();
            0
        }
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            list.query.push(c);
            0
        }
        _ => at,
    };
    true
}

/// "? all keys" at the right end of a line of hints, where a long line cannot
/// push it off the screen. Returns what is left of `area`.
pub fn render_hint(app: &App, frame: &mut Frame, area: Rect) -> Rect {
    if app.dice.is_some() {
        return area;
    }
    let (key, code) = match takes_text(app) {
        true => ("F1", KeyCode::F(1)),
        false => ("?", KeyCode::Char('?')),
    };
    let style = Style::new().fg(Color::Yellow);
    let line = Line::from(vec![
        Span::styled(" | ", Style::new().fg(Color::DarkGray)),
        Span::styled(key, style.add_modifier(Modifier::BOLD)),
        Span::styled(" all keys", style),
    ]);
    let [rest, hint] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(line.width() as u16)])
            .areas(area);
    let hint = Rect {
        height: hint.height.min(1),
        ..hint
    };
    frame.render_widget(line, hint);
    app.mouse.add(hint, Click::Key(code));
    rest
}

pub fn render(app: &App, frame: &mut Frame) {
    let Some(list) = &app.shortcuts else { return };
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let dim = Style::new().fg(Color::DarkGray);
    let area = frame.area();
    // Always the same size, so it does not jump while a search is typed.
    let inner = popup(app, frame, area, (72, 40), "All keys");
    let [search, body, keys] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(inner);

    let search_line = match list.query.is_empty() {
        true => Line::styled("  Type to search, such as pdf or rest", dim),
        false => Line::styled(format!("  {}▌", list.query), Style::new().fg(Color::Yellow)),
    };
    frame.render_widget(Paragraph::new(search_line), search);

    let mut lines = Vec::new();
    for (title, keys) in sections(app, &list.query) {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::styled(format!("  {title}"), bold.fg(Color::Cyan)));
        lines.extend(keys.into_iter().map(|(key, what)| {
            Line::from(vec![
                Span::styled(format!("    {key:<16}"), bold.fg(Color::Yellow)),
                Span::styled(what, Style::new().fg(Color::White)),
            ])
        }));
    }
    if lines.is_empty() {
        lines.push(Line::styled("  No key for that", dim));
    }
    let shown = usize::from(body.height);
    let end = lines.len().saturating_sub(shown);
    list.end.set(end);
    list.page.set(shown);
    let scroll = list.scroll.min(end);
    let more = end > scroll;
    frame.render_widget(Paragraph::new(lines).scroll((scroll as u16, 0)), body);

    let hints = Line::from(vec![
        Span::raw("  "),
        Span::styled("Up/Down", bold),
        Span::raw(if more {
            " scroll, more below  "
        } else {
            " scroll  "
        }),
        Span::styled("PgUp/PgDn", bold),
        Span::raw(" page  "),
        Span::styled("Esc", bold),
        Span::raw(" close"),
    ]);
    frame.render_widget(Paragraph::new(hints), keys);
    app.mouse.add_hints(frame.buffer_mut(), keys);
}

#[cfg(test)]
#[path = "shortcuts_tests.rs"]
mod tests;
