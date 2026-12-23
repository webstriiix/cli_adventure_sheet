//! Builder step: spells, one tab per class, subclass or feat that grants them.

use crate::app::App;
use crate::models::compendium::Spell;
use crate::theme;
use adventure_sheet_core::builder::spells::{FEAT_ABILITY_KEY, FEAT_LIST_KEY, SpellSource};
use adventure_sheet_core::builder::state::CharacterCreationStep;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
};

/// Open the step.
pub fn enter(app: &mut App) {
    app.prune_builder_spells();
    app.builder.step = CharacterCreationStep::Spells;
    let b = &mut app.builder_ui;
    b.spell_source_idx = 0;
    b.spell_cursor = 0;
    b.spell_level_filter = None;
    b.spell_search.clear();
    b.spell_skip_armed = false;
    b.focus_index = 0;
}

/// A row the cursor can stop on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Row {
    /// Magic Initiate: which class list.
    SpellList,
    /// Magic Initiate: which spellcasting ability.
    Ability,
    Spell(i32),
}

fn current_source(app: &App) -> Option<SpellSource> {
    let mut sources = app.builder_spell_sources();
    if sources.is_empty() {
        return None;
    }
    let idx = app.builder_ui.spell_source_idx.min(sources.len() - 1);
    Some(sources.swap_remove(idx))
}

fn rows(app: &App, source: &SpellSource) -> Vec<Row> {
    let b = &app.builder_ui;
    let query = b.spell_search.value().trim().to_lowercase();
    let mut out = Vec::new();
    if query.is_empty() && b.spell_level_filter.is_none() {
        if !source.list_options.is_empty() {
            out.push(Row::SpellList);
        }
        if !source.ability_options.is_empty() {
            out.push(Row::Ability);
        }
    }
    out.extend(
        app.builder_available_spells(source)
            .into_iter()
            .filter(|s| b.spell_level_filter.is_none_or(|l| s.level == l))
            .filter(|s| query.is_empty() || s.name.to_lowercase().contains(&query))
            .map(|s| Row::Spell(s.id)),
    );
    out
}

fn level_label(level: i32) -> String {
    if level == 0 {
        "Cantrip".to_string()
    } else {
        format!("Level {level}")
    }
}

fn ability_name(code: &str) -> &'static str {
    match code {
        "wis" => "Wisdom",
        "cha" => "Charisma",
        _ => "Intelligence",
    }
}

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let sources = app.builder_spell_sources();
    let Some(source) = current_source(app) else {
        frame.render_widget(
            Paragraph::new("Nothing on this character lets you choose spells. Enter continues.")
                .style(theme::muted_text())
                .block(Block::default().borders(Borders::ALL).title(" Spells ")),
            area,
        );
        return;
    };
    let outer = Layout::vertical([Constraint::Length(4), Constraint::Min(0)]).split(area);
    render_header(app, frame, outer[0], &sources, &source);
    let panes = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(outer[1]);

    if !app.has_class_spell_lists() {
        frame.render_widget(
            Paragraph::new(
                "The backend did not send the class spell lists. Restart the updated backend, \
                 or continue and add spells later from the Spells tab.",
            )
            .style(theme::warning_text())
            .wrap(Wrap { trim: true })
            .block(Block::default().borders(Borders::ALL).title(" Spells ")),
            outer[1],
        );
        return;
    }

    let rows = rows(app, &source);
    app.builder_ui.spell_cursor = app
        .builder_ui
        .spell_cursor
        .min(rows.len().saturating_sub(1));
    render_list(app, frame, panes[0], &source, &rows);
    render_detail(app, frame, panes[1], rows.get(app.builder_ui.spell_cursor));
}

fn render_header(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    sources: &[SpellSource],
    source: &SpellSource,
) {
    let mut tabs: Vec<Span> = Vec::new();
    for s in sources {
        if !tabs.is_empty() {
            tabs.push(Span::styled("  |  ", theme::muted_text()));
        }
        if s.key == source.key {
            tabs.push(Span::styled(
                format!("[{}]", s.label),
                theme::section_title(),
            ));
        } else {
            tabs.push(Span::styled(s.label.clone(), theme::muted_text()));
        }
    }
    if sources.len() > 1 {
        tabs.push(Span::styled("  (Tab to switch)", theme::muted_text()));
    }

    let (cantrips, prepared, book) = app.builder_spell_counts(source);
    let mut counts: Vec<Span> = Vec::new();
    for (label, have, want) in [
        ("Cantrips", cantrips, source.cantrips),
        ("Spellbook", book, source.spellbook.unwrap_or(0)),
        ("Prepared", prepared, source.prepared),
    ] {
        if want == 0 {
            continue;
        }
        let style = if have >= want {
            theme::success_text()
        } else {
            theme::warning_text()
        };
        counts.push(Span::styled(format!("{label} {have}/{want}"), style));
        counts.push(Span::raw("   "));
    }
    counts.push(Span::styled(
        format!("Up to spell level {}", source.max_level),
        theme::muted_text(),
    ));
    frame.render_widget(
        Paragraph::new(vec![Line::from(tabs), Line::from(counts)]).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(theme::muted_text()),
        ),
        area,
    );
}

fn render_list(app: &App, frame: &mut Frame, area: Rect, source: &SpellSource, rows: &[Row]) {
    let items: Vec<ListItem> = rows
        .iter()
        .map(|row| {
            let setting = |name: &str, value: &str| {
                ListItem::new(Line::from(vec![
                    Span::styled(format!("{name}: "), theme::muted_text()),
                    Span::styled(value.to_string(), theme::success_text()),
                    Span::styled("  (Space to change)", theme::muted_text()),
                ]))
            };
            match row {
                Row::SpellList => setting("Spell list", list_name(app, source)),
                Row::Ability => setting(
                    "Spellcasting ability",
                    ability_name(app.magic_initiate_ability().as_deref().unwrap_or("int")),
                ),
                Row::Spell(id) => spell_item(app, source, *id),
            }
        })
        .collect();
    let filter = match app.builder_ui.spell_level_filter {
        None => "All levels".to_string(),
        Some(l) => level_label(l),
    };
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(
                    " ◀ {filter} ▶   Search: {} ",
                    app.builder_ui.spell_search.display_with_cursor()
                ))
                .border_style(theme::section_title()),
        )
        .highlight_style(theme::list_highlight().add_modifier(Modifier::BOLD))
        .highlight_symbol(">> ");
    let mut state = ListState::default()
        .with_selected((!rows.is_empty()).then_some(app.builder_ui.spell_cursor));
    frame.render_stateful_widget(list, area, &mut state);
}

fn list_name<'a>(app: &'a App, source: &SpellSource) -> &'a str {
    app.classes
        .iter()
        .find(|c| c.id == source.list_class_id)
        .map_or("?", |c| c.name.as_str())
}

fn spell_item(app: &App, source: &SpellSource, id: i32) -> ListItem<'static> {
    let Some(spell) = app.all_spells.iter().find(|s| s.id == id) else {
        return ListItem::new("?");
    };
    let pick = app
        .builder
        .spell_picks
        .iter()
        .find(|p| p.source == source.key && p.spell_id == id);
    let (mark, style) = match pick {
        _ if source.always.contains(&id) => ("[A]", theme::muted_text()),
        Some(p) if !p.prepared => ("[B]", theme::warning_text()),
        Some(p) if p.in_spellbook => ("[P]", theme::success_text()),
        Some(_) => ("[X]", theme::success_text()),
        None => ("[ ]", theme::normal_text()),
    };
    // The same spell can come from another tab, which wastes a choice.
    let elsewhere = app
        .builder
        .spell_picks
        .iter()
        .any(|p| p.source != source.key && p.spell_id == id);
    let mut tags = level_label(spell.level);
    if spell.concentration == Some(true) {
        tags.push_str(" C");
    }
    if spell.ritual == Some(true) {
        tags.push_str(" R");
    }
    if elsewhere {
        tags.push_str(", also in another tab");
    }
    ListItem::new(Line::from(vec![
        Span::styled(format!("{mark} {}", spell.name), style),
        Span::styled(format!("  {tags}"), theme::muted_text()),
    ]))
}

fn render_detail(app: &App, frame: &mut Frame, area: Rect, row: Option<&Row>) {
    let spell = match row {
        Some(Row::Spell(id)) => app.all_spells.iter().find(|s| s.id == *id),
        _ => None,
    };
    let (title, lines) = match spell {
        Some(spell) => (format!(" {} ", spell.name), detail_lines(spell)),
        None => (" Spell ".to_string(), Vec::new()),
    };
    frame.render_widget(
        Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(title)
                    .border_style(theme::muted_text()),
            )
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn detail_lines(spell: &Spell) -> Vec<Line<'static>> {
    use crate::ui::sheet::spells::{format_casting_time, format_notes, format_range};
    let mut lines = vec![
        Line::from(Span::styled(
            format!(
                "{} · {} · {}",
                level_label(spell.level),
                format_casting_time(spell),
                format_range(spell)
            ),
            theme::section_title(),
        )),
        Line::from(Span::styled(format_notes(spell), theme::muted_text())),
        Line::from(""),
    ];
    for entry in spell.entries.iter().flatten() {
        lines.extend(
            crate::utils::clean_entry_to_lines(entry)
                .into_iter()
                .map(Line::from),
        );
    }
    lines
}

/// The option after `current`, wrapping around.
fn next_option(options: &[String], current: &str) -> Option<String> {
    let at = options.iter().position(|o| o == current);
    options
        .get(at.map_or(0, |i| (i + 1) % options.len().max(1)))
        .cloned()
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            if !app.builder_ui.spell_search.is_empty() {
                app.builder_ui.spell_search.clear();
                app.builder_ui.spell_cursor = 0;
                return;
            }
            app.status_msg.clear();
            super::step_equipment::enter(app);
            return;
        }
        KeyCode::Enter => {
            advance(app);
            return;
        }
        _ => {}
    }
    app.builder_ui.spell_skip_armed = false;
    let Some(source) = current_source(app) else {
        return;
    };
    let rows = rows(app, &source);
    let cursor = app
        .builder_ui
        .spell_cursor
        .min(rows.len().saturating_sub(1));
    match key.code {
        KeyCode::Tab | KeyCode::BackTab => {
            let count = app.builder_spell_sources().len();
            let step = if key.code == KeyCode::Tab {
                1
            } else {
                count - 1
            };
            app.builder_ui.spell_source_idx = (app.builder_ui.spell_source_idx + step) % count;
            app.builder_ui.spell_cursor = 0;
            app.builder_ui.spell_level_filter = None;
            app.builder_ui.spell_search.clear();
            app.status_msg.clear();
        }
        KeyCode::Up if !rows.is_empty() => {
            app.builder_ui.spell_cursor = cursor.checked_sub(1).unwrap_or(rows.len() - 1);
        }
        KeyCode::Down if !rows.is_empty() => {
            app.builder_ui.spell_cursor = (cursor + 1) % rows.len();
        }
        KeyCode::Left | KeyCode::Right => {
            // All, then every level from cantrips (if any) up.
            let first = i32::from(source.cantrips == 0);
            let filter = app.builder_ui.spell_level_filter;
            app.builder_ui.spell_level_filter = match (key.code, filter) {
                (KeyCode::Right, None) => Some(first),
                (KeyCode::Right, Some(l)) => (l < source.max_level).then_some(l + 1),
                (_, None) => Some(source.max_level),
                (_, Some(l)) => (l > first).then_some(l - 1),
            };
            app.builder_ui.spell_cursor = 0;
        }
        // A space inside a search ("magic missile") is typed by its words;
        // Space always acts on the highlighted row.
        KeyCode::Char(' ') => match rows.get(cursor) {
            Some(Row::Spell(id)) => app.toggle_builder_spell(&source, *id),
            Some(Row::SpellList) => {
                let next = next_option(&source.list_options, list_name(app, &source));
                app.builder
                    .grant_choices
                    .insert(FEAT_LIST_KEY.into(), next.into_iter().collect());
                app.prune_builder_spells();
            }
            Some(Row::Ability) => {
                let current = app.magic_initiate_ability().unwrap_or_default();
                let next = next_option(&source.ability_options, &current);
                app.builder
                    .grant_choices
                    .insert(FEAT_ABILITY_KEY.into(), next.into_iter().collect());
            }
            None => {}
        },
        KeyCode::Backspace => {
            app.builder_ui.spell_search.delete_before();
            app.builder_ui.spell_cursor = 0;
        }
        KeyCode::Char(c) => {
            app.builder_ui.spell_search.insert(c);
            app.builder_ui.spell_cursor = 0;
        }
        _ => {}
    }
}

/// Go to Summary. With spells still to choose, the first Enter says which.
fn advance(app: &mut App) {
    let missing = if app.has_class_spell_lists() {
        app.builder_missing_spells()
    } else {
        Vec::new()
    };
    if !missing.is_empty() && !app.builder_ui.spell_skip_armed {
        app.builder_ui.spell_skip_armed = true;
        app.status_msg = format!(
            "Still to choose: {}. Enter again to skip.",
            missing.join(", ")
        );
        return;
    }
    app.status_msg.clear();
    app.builder.step = CharacterCreationStep::Summary;
    app.builder_ui.focus_index = 0;
    let _ = app.save_draft();
}
