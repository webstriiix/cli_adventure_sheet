//! Builder Step: Summary — the final step.
//!
//! The Name and Personality fields live HERE (they are no longer a separate
//! first step). The rest of the pane is a read-only recap of every choice.
//! Save is blocked (with a visible error) while the name is empty.

use crate::app::App;
use crate::app::ui_state::Screen;
use crate::models::rules::ABILITY_NAMES;
use crate::theme;
use crate::widgets::text_input::{TextInputState, handle_text_input_key};
use adventure_sheet_core::builder::state::CharacterCreationStep;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};

/// Focus slots on this step (stored in `builder_ui.focus_index`).
const F_NAME: usize = 0;
const F_PERSONALITY: usize = 1;
/// HP-method choice row (Average / Auto) — not a text field.
const F_HP: usize = 2;
const FOCUS_COUNT: usize = 3;

fn focused_field_mut(app: &mut App) -> &mut TextInputState {
    if app.builder_ui.focus_index == F_PERSONALITY {
        &mut app.builder.trait_text
    } else {
        &mut app.builder.name
    }
}

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let outer = Layout::vertical([
        Constraint::Length(3), // Identity inputs
        Constraint::Length(3), // HP method
        Constraint::Min(0),    // Recap
        Constraint::Length(2), // Footer
    ])
    .split(area);

    render_identity_inputs(app, frame, outer[0]);
    render_hp_choice(app, frame, outer[1]);

    // Recap: left = identity/combat, right = details/equipment
    let body = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(outer[2]);
    render_recap(app, frame, body[0], body[1]);

    // Footer
    let saving = app.core.saving().is_some();
    let footer_text = if saving {
        "Saving. The other keys work again when it is done.".to_string()
    } else if !app.status_msg.is_empty() {
        app.status_msg.clone()
    } else {
        "Tab: Name/Personality/HP   ←→ toggle HP   Type to edit   Enter save   Esc back".to_string()
    };
    let footer_style = if saving {
        theme::warning_text().add_modifier(Modifier::BOLD)
    } else if !app.status_msg.is_empty() {
        theme::error_text().add_modifier(Modifier::BOLD)
    } else {
        theme::warning_text().add_modifier(Modifier::BOLD)
    };
    frame.render_widget(Paragraph::new(footer_text).style(footer_style), outer[3]);
}

fn render_identity_inputs(app: &App, frame: &mut Frame, area: Rect) {
    let cols =
        Layout::horizontal([Constraint::Percentage(40), Constraint::Percentage(60)]).split(area);

    let name_focused = app.builder_ui.focus_index == F_NAME;
    crate::widgets::text_input::render_text_input(
        frame,
        cols[0],
        &app.builder.name,
        "Character Name *",
        "(required)",
        name_focused,
    );

    let per_focused = app.builder_ui.focus_index == F_PERSONALITY;
    crate::widgets::text_input::render_text_input(
        frame,
        cols[1],
        &app.builder.trait_text,
        "Personality (optional)",
        "(trait, ideal, bond or flaw)",
        per_focused,
    );
}

fn render_hp_choice(app: &App, frame: &mut Frame, area: Rect) {
    use adventure_sheet_core::builder::submission::HpMethod;
    let focused = app.builder_ui.focus_index == F_HP;
    let selected = app.builder.hp_method;
    let avg_style = if selected == HpMethod::Average {
        theme::success_text().add_modifier(Modifier::BOLD)
    } else {
        theme::muted_text()
    };
    let auto_style = if selected == HpMethod::Auto {
        theme::success_text().add_modifier(Modifier::BOLD)
    } else {
        theme::muted_text()
    };
    let mark = |on: bool| if on { "(•)" } else { "( )" };
    let line = Line::from(vec![
        Span::styled("HP on level-up:  ", theme::muted_text()),
        Span::styled(
            format!("{} Average", mark(selected == HpMethod::Average)),
            avg_style,
        ),
        Span::styled("    ", theme::muted_text()),
        Span::styled(
            format!("{} Auto (server rolls)", mark(selected == HpMethod::Auto)),
            auto_style,
        ),
    ]);
    frame.render_widget(
        Paragraph::new(line).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Hit Points ")
                .border_style(theme::pane_border(focused)),
        ),
        area,
    );
}

fn render_recap(app: &App, frame: &mut Frame, left: Rect, right: Rect) {
    let b = &app.builder;

    // ── Left: identity, abilities, combat ──
    let mut left_lines = Vec::new();
    let race_name = b
        .race_id
        .and_then(|id| app.races.iter().find(|r| r.id == id))
        .map(|r| r.name.clone())
        .unwrap_or_else(|| "Unknown".to_string());
    let class_name = b
        .class_id
        .and_then(|id| app.classes.iter().find(|c| c.id == id))
        .map(|c| c.name.clone())
        .unwrap_or_else(|| "Unknown".to_string());
    let bg_name = b
        .bg_id
        .and_then(|id| app.backgrounds.iter().find(|x| x.id == id))
        .map(|x| x.name.clone())
        .unwrap_or_else(|| "Unknown".to_string());

    left_lines.push(Line::from(format!(
        "Class:      {} (Level {})",
        class_name, b.level
    )));
    left_lines.push(Line::from(format!("Species:    {}", race_name)));
    left_lines.push(Line::from(format!("Background: {}", bg_name)));
    if !b.skill_choices.is_empty() {
        left_lines.push(Line::from(format!(
            "Skills:     {}",
            b.skill_choices.join(", ")
        )));
    }
    left_lines.push(Line::from(""));
    left_lines.push(Line::from(Span::styled("Ability Scores:", the_bold())));
    for i in 0..6 {
        // Final preview: base + background bonus + structured ASI bumps
        // (the backend applies the bumps after the create call).
        let asi_bump: i32 = b
            .structured_asi_choices
            .iter()
            .filter(|c| Some(c.class_id) == b.class_id && c.level <= b.level && c.feat_id.is_none())
            .map(|c| c.bumps[i])
            .sum();
        let total = b.abilities[i] + b.bg_ability_bonuses[i] + asi_bump;
        let modifier = (total - 10) / 2;
        let sign = if modifier >= 0 { "+" } else { "" };
        left_lines.push(Line::from(format!(
            "  {}: {:<2} [{}{}]",
            ABILITY_NAMES[i], total, sign, modifier
        )));
    }

    // ── Right: details, spells/languages, equipment ──
    let mut right_lines = Vec::new();
    for source in &app.builder_spell_sources() {
        let (cantrips, prepared, book) = app.builder_spell_counts(source);
        let mut text = format!("cantrips {cantrips}, prepared {prepared}");
        if source.spellbook.is_some() {
            text.push_str(&format!(", spellbook {book}"));
        }
        right_lines.push(Line::from(format!("{}: {text}", source.label)));
    }
    if !b.chosen_languages.is_empty() {
        right_lines.push(Line::from(format!(
            "Languages:  {}",
            b.chosen_languages.join(", ")
        )));
    }
    if !b.weapon_mastery_choices.is_empty() {
        right_lines.push(Line::from(format!(
            "Masteries:  {}",
            b.weapon_mastery_choices.join(", ")
        )));
    }
    for (label, picks) in app.class_option_summary() {
        right_lines.push(Line::from(format!("{label}: {}", picks.join(", "))));
    }
    for choice in app.species_choices().iter().filter(|c| c.is_complete()) {
        let picks = choice.picks.join(", ");
        right_lines.push(Line::from(format!("Species {}: {picks}", choice.label)));
    }
    right_lines.push(Line::from(""));
    right_lines.push(Line::from(Span::styled("Equipment:", the_bold())));
    if b.is_edit_mode() {
        right_lines.push(Line::from("  unchanged"));
    } else {
        let equipment = app.resolve_equipment();
        let mut parts = Vec::new();
        for (id, qty) in &equipment.items {
            if let Some(item) = app.all_items.iter().find(|i| i.id == *id) {
                parts.push(if *qty > 1 {
                    format!("{qty}x {}", item.name)
                } else {
                    item.name.clone()
                });
            }
        }
        parts.extend(equipment.notes);
        parts.push(adventure_sheet_core::builder::equipment::format_money(
            equipment.copper,
        ));
        right_lines.push(Line::from(format!("  {}", parts.join(", "))));
    }

    frame.render_widget(
        Paragraph::new(left_lines)
            .block(Block::default().borders(Borders::ALL).title(" Core "))
            .wrap(Wrap { trim: true }),
        left,
    );
    frame.render_widget(
        Paragraph::new(right_lines)
            .block(Block::default().borders(Borders::ALL).title(" Details "))
            .wrap(Wrap { trim: true }),
        right,
    );
}

fn the_bold() -> ratatui::style::Style {
    ratatui::style::Style::default().add_modifier(Modifier::BOLD)
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Tab => {
            app.builder_ui.focus_index = (app.builder_ui.focus_index + 1) % FOCUS_COUNT;
            app.status_msg.clear();
        }
        KeyCode::BackTab => {
            // Forward cycle is 0->1->2->0; BackTab is the same set, reversed.
            app.builder_ui.focus_index =
                (app.builder_ui.focus_index + FOCUS_COUNT - 1) % FOCUS_COUNT;
            app.status_msg.clear();
        }
        // HP row: Left/Right (or h/l) toggle Average <-> Auto.
        KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('H')
            if app.builder_ui.focus_index == F_HP =>
        {
            use adventure_sheet_core::builder::submission::HpMethod;
            app.builder.hp_method = HpMethod::Average;
        }
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('L')
            if app.builder_ui.focus_index == F_HP =>
        {
            use adventure_sheet_core::builder::submission::HpMethod;
            app.builder.hp_method = HpMethod::Auto;
        }
        KeyCode::Char(' ') if app.builder_ui.focus_index == F_HP => {
            use adventure_sheet_core::builder::submission::HpMethod;
            app.builder.hp_method = match app.builder.hp_method {
                HpMethod::Average => HpMethod::Auto,
                HpMethod::Auto => HpMethod::Average,
            };
        }
        KeyCode::Esc => {
            app.status_msg.clear();
            if app.builder.is_edit_mode() {
                app.builder.step = CharacterCreationStep::Spells;
            } else {
                super::step_spells::enter(app);
            }
        }
        KeyCode::Char('q') | KeyCode::Char('Q')
            if key.modifiers.is_empty() && app.builder.name.is_empty() =>
        {
            // Cancel only when nothing has been typed into the identity fields,
            // so a stray 'q' does not discard a real character.
            app.reset_builder();
            app.screen = Screen::CharacterList;
            app.status_msg.clear();
        }
        KeyCode::Enter => {
            if app.builder.name.value().trim().is_empty() {
                app.status_msg =
                    "Character name is required — type it above before saving.".to_string();
                app.builder_ui.focus_index = F_NAME;
                return;
            }
            app.status_msg.clear();
            crate::app::events::builder::submit_character_from_builder(app);
        }
        _ => {
            // Everything else edits the focused field.
            let field = focused_field_mut(app);
            handle_text_input_key(field, key);
        }
    }
}
