//! Builder step: starting equipment.
//!
//! Class and background packages are chosen separately, and items such as
//! "any gaming set" are picked from a list.

use crate::app::App;
use crate::theme;
use adventure_sheet_core::builder::equipment::{EquipEntry, EquipOption, format_money};
use adventure_sheet_core::builder::state::CharacterCreationStep;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
    text::{Line, Span, Text},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
};

/// Open the step.
pub fn enter(app: &mut App) {
    app.prune_equipment_picks();
    app.builder.step = CharacterCreationStep::Equipment;
    app.builder_ui.equipment_cursor = 0;
    app.builder_ui.focus_index = 0;
}

/// A row the cursor can stop on.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    Option {
        group: String,
        index: usize,
    },
    Pick {
        key: String,
        label: String,
        kinds: Vec<String>,
    },
}

/// Break text into lines of at most `width` characters, between words.
fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.last_mut().expect("starts with one line");
        if last.is_empty() {
            last.push_str(word);
        } else if last.chars().count() + 1 + word.chars().count() <= width {
            last.push(' ');
            last.push_str(word);
        } else {
            lines.push(word.to_string());
        }
    }
    lines
}

/// One entry of the list: its row, or `None` for a heading.
fn build_lines(app: &App, width: usize) -> Vec<(Option<Row>, Text<'static>)> {
    let mut out: Vec<(Option<Row>, Text<'static>)> = Vec::new();
    let picks = app.equipment_item_picks();
    let pick_line = |key: &str| {
        let (key, label, kinds) = picks.iter().find(|(k, ..)| k == key)?.clone();
        let (value, style) = match app.equipment_pick(&key) {
            Some(name) => (name.to_string(), theme::success_text()),
            None => ("choose (Enter)".to_string(), theme::warning_text()),
        };
        let line = Line::from(vec![
            Span::styled(format!("     ╰─ {label}: "), theme::muted_text()),
            Span::styled(value, style),
        ]);
        Some((Some(Row::Pick { key, label, kinds }), Text::from(line)))
    };

    let mut heading = String::new();
    let groups = if app.builder.equipment_skipped {
        Vec::new()
    } else {
        app.equipment_groups()
    };
    for group in &groups {
        if heading != group.owner {
            heading = group.owner.clone();
            out.push((
                None,
                Text::from(Span::styled(
                    format!("── {heading} ──"),
                    theme::warning_text().add_modifier(Modifier::BOLD),
                )),
            ));
        }
        let chosen = app.chosen_equipment(group);
        for (index, option) in group.options.iter().enumerate() {
            let on = option == chosen;
            let label = if option.label == "_" {
                String::new()
            } else {
                format!("{}: ", option.label)
            };
            let mark = if on { "(•) " } else { "( ) " };
            let style = if on {
                theme::success_text()
            } else {
                theme::muted_text()
            };
            // Long packages wrap, indented under their mark.
            let text = format!("{label}{}", option_summary(option));
            let lines = wrap_words(&text, width.saturating_sub(4))
                .into_iter()
                .enumerate()
                .map(|(i, part)| {
                    Line::from(vec![
                        Span::styled(if i == 0 { mark } else { "    " }, style),
                        Span::styled(part, theme::normal_text()),
                    ])
                })
                .collect::<Vec<_>>();
            out.push((
                Some(Row::Option {
                    group: group.key.clone(),
                    index,
                }),
                Text::from(lines),
            ));
            if on {
                for entry in &option.entries {
                    if let EquipEntry::Pick { key, .. } = entry {
                        out.extend(pick_line(key));
                    }
                }
            }
        }
    }
    if let Some(line) = pick_line(adventure_sheet_core::builder::equipment::BG_TOOL_KEY) {
        out.push((
            None,
            Text::from(Span::styled(
                "── Background tool ──",
                theme::warning_text().add_modifier(Modifier::BOLD),
            )),
        ));
        out.push(line);
    }
    out
}

fn entry_text(entry: &EquipEntry) -> String {
    let counted = |qty: i32, name: &str| {
        let name = crate::utils::proficiency::title_case(name);
        if qty > 1 {
            format!("{qty}x {name}")
        } else {
            name
        }
    };
    match entry {
        EquipEntry::Item { name, qty, .. } => counted(*qty, name),
        EquipEntry::Special { text, qty } => counted(*qty, text),
        EquipEntry::Money(cp) => format_money(*cp),
        EquipEntry::Pick { label, qty, .. } => counted(*qty, &format!("any {label}")),
    }
}

fn option_summary(option: &EquipOption) -> String {
    if option.entries.is_empty() {
        return "take the packages below".to_string();
    }
    option
        .entries
        .iter()
        .map(entry_text)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The rows, and the one under the cursor.
fn rows(app: &App) -> Vec<Row> {
    build_lines(app, usize::MAX)
        .into_iter()
        .filter_map(|(r, _)| r)
        .collect()
}

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let panes =
        Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).split(area);

    // Borders and the cursor mark take five columns.
    let lines = build_lines(app, usize::from(panes[0].width.saturating_sub(5)));
    let row_count = lines.iter().filter(|(r, _)| r.is_some()).count();
    app.builder_ui.equipment_cursor = app
        .builder_ui
        .equipment_cursor
        .min(row_count.saturating_sub(1));
    let selected = lines
        .iter()
        .enumerate()
        .filter(|(_, (r, _))| r.is_some())
        .nth(app.builder_ui.equipment_cursor)
        .map(|(i, _)| i);
    let items: Vec<ListItem> = if app.builder.equipment_skipped && lines.is_empty() {
        vec![ListItem::new("Starting equipment skipped (S to undo).")]
    } else {
        lines.into_iter().map(|(_, l)| ListItem::new(l)).collect()
    };
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Starting Equipment ")
                .border_style(theme::section_title()),
        )
        .highlight_style(theme::list_highlight().add_modifier(Modifier::BOLD))
        .highlight_symbol(">> ");
    let mut state = ListState::default().with_selected(selected);
    frame.render_stateful_widget(list, panes[0], &mut state);

    render_result(app, frame, panes[1]);
}

fn render_result(app: &App, frame: &mut Frame, area: Rect) {
    let result = app.resolve_equipment();
    let mut lines = vec![
        Line::from(vec![
            Span::styled("Gold: ", theme::muted_text()),
            Span::styled(
                format_money(result.copper),
                theme::warning_text().add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled("Inventory", theme::section_title())),
    ];
    for (id, qty) in &result.items {
        if let Some(item) = app.all_items.iter().find(|i| i.id == *id) {
            lines.push(Line::from(format!("  {qty}x {}", item.name)));
        }
    }
    if result.items.is_empty() {
        lines.push(Line::from(Span::styled("  nothing", theme::muted_text())));
    }
    if !result.notes.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Saved in Notes",
            theme::section_title(),
        )));
        lines.extend(result.notes.iter().map(|n| Line::from(format!("  {n}"))));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" You will get ")
                    .border_style(theme::muted_text()),
            )
            .wrap(Wrap { trim: false }),
        area,
    );
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    let rows = rows(app);
    let cursor = app
        .builder_ui
        .equipment_cursor
        .min(rows.len().saturating_sub(1));
    match key.code {
        KeyCode::Esc => {
            app.builder.step = CharacterCreationStep::Abilities;
            app.builder_ui.focus_index = 0;
            app.status_msg.clear();
        }
        KeyCode::Up if !rows.is_empty() => {
            app.builder_ui.equipment_cursor = cursor.checked_sub(1).unwrap_or(rows.len() - 1);
        }
        KeyCode::Down if !rows.is_empty() => {
            app.builder_ui.equipment_cursor = (cursor + 1) % rows.len();
        }
        KeyCode::Char('s') | KeyCode::Char('S') => {
            app.builder.equipment_skipped = !app.builder.equipment_skipped;
            app.builder_ui.equipment_cursor = 0;
            app.status_msg.clear();
        }
        KeyCode::Char(' ') | KeyCode::Enter => match rows.get(cursor) {
            Some(Row::Option { group, index }) => {
                let current = app.builder.equipment_picks.get(group).copied().unwrap_or(0);
                if current != *index {
                    app.builder.equipment_picks.insert(group.clone(), *index);
                    app.status_msg.clear();
                } else if key.code == KeyCode::Enter {
                    advance(app);
                }
            }
            Some(Row::Pick {
                key: pick,
                label,
                kinds,
            }) if key.code == KeyCode::Char(' ') || app.equipment_pick(pick).is_none() => {
                app.status_msg.clear();
                app.open_equipment_picker(pick, label, kinds);
            }
            _ if key.code == KeyCode::Enter => advance(app),
            _ => {}
        },
        KeyCode::Tab => advance(app),
        _ => {}
    }
}

/// Go to Spells, unless an item still has to be picked.
fn advance(app: &mut App) {
    let missing = rows(app)
        .into_iter()
        .enumerate()
        .find_map(|(i, r)| match r {
            Row::Pick { key, label, .. } if app.equipment_pick(&key).is_none() => Some((i, label)),
            _ => None,
        });
    if let Some((row, label)) = missing {
        app.builder_ui.equipment_cursor = row;
        app.status_msg = format!("Choose your {label} first (Enter opens the list).");
        return;
    }
    app.status_msg.clear();
    super::step_spells::enter(app);
    let _ = app.save_draft();
}
