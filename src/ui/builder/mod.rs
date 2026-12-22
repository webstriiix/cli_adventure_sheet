use crate::theme;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap},
};

use crate::app::App;
use crate::models::app_state::CharacterCreationStep;

pub mod step_abilities;
pub mod step_background;
pub mod step_class;
pub mod step_equipment;
pub mod step_languages;
pub mod step_race;
pub mod step_spells;
pub mod step_summary;
pub mod widgets;

pub fn render(app: &mut App, frame: &mut Frame) {
    let area = frame.area();

    // Submission-failure screen takes over the whole builder area.
    if app.ui.submission_failure.is_some() {
        render_submission_failure(app, frame, area);
        return;
    }

    // Persistent offline-cache banner (visible, not a fleeting status_msg).
    if let Some(banner) = &app.ui.cache_banner {
        frame.render_widget(
            Paragraph::new(banner.clone())
                .style(theme::warning_text().add_modifier(Modifier::BOLD)),
            area,
        );
    }

    let outer = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(2),
    ])
    .split(area);

    // Stepper header — Summary carries the Name, so it is the last step.
    let steps = [
        "1. Class",
        "2. Background",
        "3. Species",
        "4. Languages",
        "5. Abilities",
        "6. Equipment",
        "7. Spells",
        "8. Summary",
    ];
    let cur_idx = app.builder.step.to_index();
    let edit_mode = app.builder.is_edit_mode();

    let mut spans = Vec::new();
    if edit_mode {
        spans.push(Span::styled("[EDIT] ", theme::warning_text()));
    }
    let labels = stepper_labels(&steps, cur_idx, edit_mode, usize::from(area.width));
    for (i, text) in labels.into_iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" ─ ", theme::muted_text()));
        }
        let style = if i == cur_idx {
            theme::section_title()
        } else if i < cur_idx {
            theme::success_text()
        } else {
            theme::muted_text()
        };
        spans.push(Span::styled(text, style));
    }

    let stepper_p = Paragraph::new(Line::from(spans))
        .alignment(ratatui::layout::Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::BOTTOM)
                .border_style(theme::muted_text()),
        );
    frame.render_widget(stepper_p, outer[0]);

    // Step content. Locked origin steps in Edit mode get a banner on top.
    let mut content = outer[1];
    if edit_mode && is_locked_step(cur_idx) {
        let parts = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(outer[1]);
        frame.render_widget(
            Paragraph::new(if app.builder.step == CharacterCreationStep::Spells {
                SPELLS_LOCKED_BANNER
            } else {
                LOCKED_BANNER
            })
            .style(theme::warning_text().add_modifier(Modifier::BOLD)),
            parts[0],
        );
        content = parts[1];
    }
    match app.builder.step {
        CharacterCreationStep::Class => step_class::render(app, frame, content),
        CharacterCreationStep::Background => step_background::render(app, frame, content),
        CharacterCreationStep::Species => step_race::render(app, frame, content),
        CharacterCreationStep::Languages => step_languages::render(app, frame, content),
        CharacterCreationStep::Abilities => step_abilities::render(app, frame, content),
        CharacterCreationStep::Equipment => step_equipment::render(app, frame, content),
        CharacterCreationStep::Spells => step_spells::render(app, frame, content),
        CharacterCreationStep::Summary => step_summary::render(app, frame, content),
    }

    // Modals (rendered on top)
    if app.builder.active_grant_picker.is_some() {
        render_grant_picker_modal(app, frame, area);
    } else if app.builder.show_skill_choice_modal {
        render_skill_choice_modal(app, frame, area);
    } else if app.builder.show_expertise_modal {
        render_expertise_modal(app, frame, area);
    } else if app.builder.show_subclass_modal {
        render_subclass_modal(app, frame, area);
    } else if app.builder.show_origin_asi_modal {
        step_background::render_origin_asi_modal(app, frame, area);
    } else if app.builder.show_feat_modal {
        render_feat_modal(app, frame, area);
    } else if app.builder.show_progression_asi_modal {
        render_progression_asi_modal(app, frame, area);
    } else if app.builder.show_progression_wm_modal {
        render_progression_wm_modal(app, frame, area);
    } else if app.builder.feature_detail_modal.is_some() {
        render_feature_detail_modal(app, frame, area);
    }

    // Footer
    let class_help = step_class::class_step_help(app);
    let help_text: &str = if app.builder.active_grant_picker.is_some() {
        "↑↓ navigate   Space/Enter pick   Type to search   Backspace clear   Esc close"
    } else if app.builder.show_skill_choice_modal {
        "↑↓/JK navigate   Type to search   Enter pick   Backspace clear   Esc close"
    } else if app.builder.show_expertise_modal {
        "↑↓/JK navigate   Enter pick   Esc close"
    } else if app.builder.show_subclass_modal {
        "↑↓ select subclass   Enter confirm   Esc close"
    } else if app.builder.show_origin_asi_modal {
        "↑↓ select   Enter confirm   Esc back / close"
    } else if app.builder.show_feat_modal {
        "↑↓ select feat   Enter confirm   Esc close"
    } else if app.builder.show_progression_asi_modal {
        use crate::models::app_state::AsiModalStage;
        match app.builder.asi_modal_stage {
            AsiModalStage::Mode => "↑↓ select mode   A/B or Enter choose   Esc close",
            AsiModalStage::Stats => {
                if app.builder.asi_stat_picker_open {
                    "↑↓ pick stat   Enter confirm   Esc close picker"
                } else {
                    "↑↓ switch slot   Space/Enter open picker   D clear   Enter submit   Esc back"
                }
            }
            AsiModalStage::Feat => "↑↓ navigate   Type to search   Enter confirm   Esc back",
        }
    } else if app.builder.show_progression_wm_modal {
        "↑↓ select weapon   Enter confirm   Esc close"
    } else if app.builder.feature_detail_modal.is_some() {
        "Esc / Enter close modal   ↑↓ scroll"
    } else if edit_mode && is_locked_step(cur_idx) {
        "Enter/Tab next   Esc back   (origin choices are locked in Edit Mode)"
    } else {
        match app.builder.step {
            CharacterCreationStep::Class => class_help.as_str(),
            CharacterCreationStep::Background => {
                "Tab: focus list  a: Origin ASI  f: Origin Feat  r: Replace skill  x: XPHB  Enter proceed  Esc back"
            }
            CharacterCreationStep::Species => "↑↓ navigate   Enter select/expand   Esc back",
            CharacterCreationStep::Languages => {
                "↑↓ select   Space toggle   Enter confirm   Esc back"
            }
            CharacterCreationStep::Abilities => {
                "↑↓ navigate   +/- change score   Tab method   Enter proceed   Esc back"
            }
            CharacterCreationStep::Equipment => {
                "↑↓ navigate   Space/Enter choose   Tab next   S skip equipment   Esc back"
            }
            CharacterCreationStep::Spells => {
                "↑↓ navigate   Space take   ←→ level   Type to search   Tab switch list   Enter next   Esc back"
            }
            CharacterCreationStep::Summary => {
                "Tab fields   Type name/personality   Enter save (name required)   Esc back"
            }
        }
    };

    let mut footer_lines = vec![Line::from(Span::styled(help_text, theme::muted_text()))];
    if !app.status_msg.is_empty() {
        footer_lines.push(Line::from(Span::styled(
            app.status_msg.as_str(),
            theme::warning_text(),
        )));
    }
    frame.render_widget(Paragraph::new(footer_lines), outer[2]);
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    if app.builder.active_grant_picker.is_some() {
        handle_grant_picker_key(app, key);
        return;
    }
    if app.builder.show_skill_choice_modal {
        handle_skill_choice_modal_key(app, key);
        return;
    }
    if app.builder.show_expertise_modal {
        handle_expertise_modal_key(app, key);
        return;
    }
    if app.builder.show_subclass_modal {
        handle_subclass_modal_key(app, key);
        return;
    }
    if app.builder.show_origin_asi_modal {
        step_background::handle_origin_asi_modal_key(app, key);
        return;
    }
    if app.builder.show_feat_modal {
        handle_feat_modal_key(app, key);
        return;
    }
    if app.builder.show_progression_asi_modal {
        handle_progression_asi_modal_key(app, key);
        return;
    }
    if app.builder.show_progression_wm_modal {
        handle_progression_wm_modal_key(app, key);
        return;
    }
    if app.builder.feature_detail_modal.is_some() {
        handle_feature_detail_modal_key(app, key);
        return;
    }

    // Submission-failure screen: D = delete partial, R = retry from Summary.
    if app.ui.submission_failure.is_some() {
        match key.code {
            KeyCode::Char('d') | KeyCode::Char('D') => {
                crate::app::events::builder::delete_partial_character(app);
            }
            KeyCode::Char('r') | KeyCode::Char('R') => {
                crate::app::events::builder::retry_from_summary(app);
            }
            KeyCode::Esc => {
                app.ui.submission_failure = None;
                app.builder.step = CharacterCreationStep::Summary;
                app.builder.focus_index = 0;
            }
            _ => {}
        }
        return;
    }

    // Edit mode: origin steps are read-only. Enter/Tab advance, Esc goes back,
    // every other key is ignored, so no step's own handler can mutate them.
    if app.builder.is_edit_mode() && is_locked_step(app.builder.step.to_index()) {
        handle_locked_origin_key(app, key);
        return;
    }

    match app.builder.step {
        CharacterCreationStep::Class => {
            step_class::handle_key(app, key);
        }
        CharacterCreationStep::Background => {
            step_background::handle_key(app, key);
        }
        CharacterCreationStep::Species => {
            step_race::handle_key(app, key);
        }
        CharacterCreationStep::Abilities => {
            step_abilities::handle_key(app, key);
        }
        CharacterCreationStep::Equipment => {
            step_equipment::handle_key(app, key);
        }
        CharacterCreationStep::Spells => {
            step_spells::handle_key(app, key);
        }
        CharacterCreationStep::Languages => {
            step_languages::handle_key(app, key);
        }
        CharacterCreationStep::Summary => {
            step_summary::handle_key(app, key);
        }
    }
}

/// Stepper texts. When they do not fit in `width`, the steps farthest from the
/// current one shrink to their number.
fn stepper_labels(steps: &[&str], current: usize, edit_mode: bool, width: usize) -> Vec<String> {
    let label = |i: usize, short: bool| {
        let mut text = steps[i].to_string();
        if short && i != current {
            text.truncate(1);
        }
        // Origin steps are fixed once the character exists.
        if edit_mode && is_locked_step(i) {
            text.push_str(if short { "🔒" } else { " 🔒" });
        }
        if i == current {
            format!("[{text}]")
        } else if i < current {
            format!("{text}✓")
        } else {
            text
        }
    };
    let mut labels: Vec<String> = (0..steps.len()).map(|i| label(i, false)).collect();
    let mut far_first: Vec<usize> = (0..steps.len()).collect();
    far_first.sort_by_key(|&i| std::cmp::Reverse(i.abs_diff(current)));
    let prefix = if edit_mode { 7 } else { 0 };
    for i in far_first {
        let used: usize = labels.iter().map(|l| Span::raw(l.as_str()).width()).sum();
        if prefix + used + 3 * (steps.len() - 1) <= width {
            break;
        }
        labels[i] = label(i, true);
    }
    labels
}

/// Banner shown above the locked origin steps in Edit mode.
pub const LOCKED_BANNER: &str = "Locked in Edit Mode — Origin choices cannot be changed after creation (Enter/Tab: Next, Esc: Back)";

/// Banner of the Spells step in Edit mode.
pub const SPELLS_LOCKED_BANNER: &str =
    "Manage spells in the Spells tab of the character sheet (Enter/Tab: Next, Esc: Back)";

/// Stepper indices (`CharacterCreationStep::to_index`) of the steps that are
/// read-only in Edit mode: Background, Species, Languages, Abilities, Equipment,
/// Spells.
pub fn is_locked_step(index: usize) -> bool {
    (1..=6).contains(&index)
}

/// Next/previous step in stepper order, clamped to the ends.
fn step_at_offset(step: CharacterCreationStep, delta: isize) -> CharacterCreationStep {
    let idx = step.to_index() as isize + delta;
    CharacterCreationStep::from_index(idx.clamp(0, 7) as usize)
}

/// Locked-step keys in Edit mode: Enter/Tab go to the next step, Esc to the
/// previous one (Class leaves the builder, handled by the Class step itself).
fn handle_locked_origin_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Enter | KeyCode::Tab => {
            app.builder.step = step_at_offset(app.builder.step, 1);
            app.builder.focus_index = 0;
            app.status_msg.clear();
        }
        KeyCode::Esc => {
            app.builder.step = step_at_offset(app.builder.step, -1);
            app.builder.focus_index = 0;
            app.status_msg.clear();
        }
        _ => {}
    }
}

/// Key handling for the generic grant picker. Enter completes the pick and
/// commits once the required count is reached; Esc closes without saving.
fn handle_grant_picker_key(app: &mut App, key: KeyEvent) {
    let Some(picker) = app.builder.active_grant_picker.as_mut() else {
        return;
    };
    match key.code {
        KeyCode::Esc => {
            app.builder.active_grant_picker = None;
            return;
        }
        KeyCode::Up => picker.cursor = picker.cursor.saturating_sub(1),
        KeyCode::Down => {
            let len = picker.filtered_options().len();
            if picker.cursor + 1 < len {
                picker.cursor += 1;
            }
        }
        // Space marks the option, unless it continues a name being typed
        // ("pact" -> "pact of the chain").
        KeyCode::Char(' ') if picker.search_continues_with_space() => {
            picker.search.push(' ');
            picker.cursor = 0;
            return;
        }
        KeyCode::Char(' ') => {
            if !picker.toggle_current() {
                picker.replace_single();
            }
        }
        KeyCode::Enter => {
            if picker.is_complete() {
                picker.replace_single();
            } else {
                picker.toggle_current();
            }
            if !picker.is_complete() {
                return;
            }
        }
        KeyCode::Backspace => {
            picker.search.pop();
            picker.cursor = 0;
            return;
        }
        KeyCode::Char(c) => {
            picker.search.push(c);
            picker.cursor = 0;
            return;
        }
        _ => return,
    }
    // Commit only on Enter, once the required count is met.
    if key.code == KeyCode::Enter
        && let Some(picker) = app.builder.active_grant_picker.take()
    {
        commit_grant_picker(app, picker);
    }
}

fn commit_grant_picker(app: &mut App, picker: crate::models::grant_picker::GrantPicker) {
    match picker.grant_key.as_deref() {
        Some(BG_SKILL_REPLACEMENT_KEY) => {
            app.builder.background_skill_replacements = picker.selected;
        }
        Some(gk) => {
            let plain = picker
                .selected
                .iter()
                .map(|s| step_class::plain_grant_name(s).to_string())
                .collect();
            app.builder.grant_choices.insert(gk.to_string(), plain);
            app.mirror_tool_pick(gk);
            if gk == crate::app::species_options::FEAT_KEY {
                app.sync_species_feat();
            }
            // Point at the next species choice still to be made.
            if let Some(next) = app.species_choices().iter().position(|c| !c.is_complete()) {
                app.builder.lineage_choice_index = next;
            }
            // Swapping one pick can break the prerequisite of another.
            app.prune_class_options();
        }
        None => {}
    }
    // Keep the legacy fields in step so existing readers (expertise modal,
    // weapon mastery summary, submission) see grant-driven picks too.
    app.builder.expertise_choice = app
        .builder
        .grant_choices
        .iter()
        .find(|(k, _)| k.ends_with(":expertise"))
        .and_then(|(_, v)| v.first().cloned());
    app.builder.weapon_mastery_choices = app
        .builder
        .grant_choices
        .iter()
        .filter(|(k, _)| k.ends_with(":weapon_mastery"))
        .flat_map(|(_, v)| v.iter().cloned())
        .collect();
    app.save_draft();
}

/// Centered modal listing the picker's filtered options with `[X]` marks.
fn render_grant_picker_modal(app: &App, frame: &mut Frame, area: Rect) {
    let Some(picker) = app.builder.active_grant_picker.as_ref() else {
        return;
    };
    let filtered = picker.filtered_options();
    let len = filtered.len();
    let items: Vec<ListItem> = filtered
        .iter()
        .map(|opt| {
            let mark = if picker.selected.iter().any(|s| s == opt) {
                "[X]"
            } else {
                "[ ]"
            };
            ListItem::new(format!("{mark} {opt}"))
        })
        .collect();
    let title = format!(
        " {} — choose {} ({}/{})   Search: {}▌ ",
        picker.title,
        picker.required_count,
        picker.selected.len(),
        picker.required_count,
        picker.search
    );
    let selected = (len > 0).then(|| picker.cursor.min(len - 1));
    let description = selected
        .and_then(|i| filtered.get(i))
        .zip(picker.grant_key.as_deref())
        .and_then(|(name, key)| {
            if key == crate::app::species_options::FEAT_KEY {
                app.species_feat_description(name)
            } else {
                app.option_description(key, name)
            }
        });
    // Rules text of the highlighted option below the list, when there is one.
    let text_height = match &description {
        Some(_) => (area.height / 2).min(12),
        None => 0,
    };
    let height = (len as u16 + 2)
        .max(5)
        .min(area.height.saturating_sub(text_height + 4));
    let width_pct = if description.is_some() { 80 } else { 60 };
    let width = (area.width * width_pct / 100).max(44).min(area.width);
    let popup = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height + text_height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, popup);
    if let Some(text) = description {
        let below = Rect {
            y: popup.y + popup.height,
            height: text_height,
            ..popup
        };
        frame.render_widget(Clear, below);
        frame.render_widget(
            Paragraph::new(text).wrap(Wrap { trim: true }).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(theme::muted_text()),
            ),
            below,
        );
    }
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .border_style(theme::section_title()),
        )
        .highlight_symbol(">> ")
        .highlight_style(theme::list_highlight().add_modifier(Modifier::BOLD));
    let mut state = ratatui::widgets::ListState::default().with_selected(selected);
    frame.render_stateful_widget(list, popup, &mut state);
}

/// `grant_key` used by the duplicate-background-skill replacement picker.
pub const BG_SKILL_REPLACEMENT_KEY: &str = "__bg_skill_replacement__";

fn centered_popup(area: Rect, width_pct: u16, height: u16) -> Rect {
    let popup_w = area.width * width_pct / 100;
    let popup_x = area.x + (area.width.saturating_sub(popup_w)) / 2;
    let popup_y = area.y + (area.height.saturating_sub(height)) / 2;
    Rect::new(popup_x, popup_y, popup_w, height)
}

fn get_available_subclasses(app: &App) -> Vec<crate::models::compendium::Subclass> {
    if let Some(ref detail) = app.class_detail {
        detail
            .subclasses
            .iter()
            .map(|sc| sc.subclass.clone())
            .collect()
    } else {
        Vec::new()
    }
}

fn render_subclass_modal(app: &mut App, frame: &mut Frame, area: Rect) {
    let popup_area = centered_popup(area, 65, 14);
    frame.render_widget(Clear, popup_area);

    let subclasses = get_available_subclasses(app);
    let class_name = app
        .builder
        .active_class_id()
        .and_then(|id| app.classes.iter().find(|c| c.id == id))
        .and_then(|c| c.subclass_title.as_deref())
        .unwrap_or("Subclass");

    let items: Vec<ListItem> = subclasses
        .iter()
        .map(|sc| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    sc.name.clone(),
                    Style::default()
                        .fg(theme::NORMAL_TEXT_COLOR)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("  ({})", sc.short_name), theme::muted_text()),
            ]))
        })
        .collect();

    let title = format!(
        " Choose {} (Level {}) ",
        class_name,
        app.builder.active_class_level()
    );
    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(theme::section_title()),
        )
        .highlight_style(theme::list_highlight().add_modifier(Modifier::BOLD))
        .highlight_symbol(">> ");

    frame.render_stateful_widget(list, popup_area, &mut app.builder.subclass_list_state);
}

fn handle_subclass_modal_key(app: &mut App, key: KeyEvent) {
    let subclasses = get_available_subclasses(app);
    if subclasses.is_empty() {
        app.builder.show_subclass_modal = false;
        return;
    }
    match key.code {
        KeyCode::Esc => {
            app.builder.show_subclass_modal = false;
        }
        KeyCode::Up => {
            let cur = app.builder.subclass_list_state.selected().unwrap_or(0);
            let next = if cur > 0 {
                cur - 1
            } else {
                subclasses.len() - 1
            };
            app.builder.subclass_list_state.select(Some(next));
        }
        KeyCode::Down => {
            let cur = app.builder.subclass_list_state.selected().unwrap_or(0);
            let next = if cur + 1 < subclasses.len() {
                cur + 1
            } else {
                0
            };
            app.builder.subclass_list_state.select(Some(next));
        }
        KeyCode::Enter => {
            let selected = app.builder.subclass_list_state.selected().unwrap_or(0);
            if let Some(sc) = subclasses.get(selected) {
                let idx = app.builder.active_multiclass_index;
                if let Some(entry) = app.builder.multiclass_entries.get_mut(idx) {
                    entry.subclass_id = Some(sc.id);
                    entry.subclass_short_name = Some(sc.short_name.clone());
                }
                if app.builder.multiclass_entries.is_empty() || idx == 0 {
                    app.builder.subclass_id = Some(sc.id);
                }
                app.status_msg = format!("Subclass '{}' selected.", sc.name);
                step_class::refresh_progression_manifest(app);
            }
            app.builder.show_subclass_modal = false;
        }
        _ => {}
    }
}

fn get_origin_feats(app: &App) -> Vec<crate::models::Feat> {
    app.all_feats
        .iter()
        .filter(|f| f.prerequisite.is_none())
        .cloned()
        .collect()
}

fn render_feat_modal(app: &mut App, frame: &mut Frame, area: Rect) {
    let popup_area = centered_popup(area, 65, 16);
    frame.render_widget(Clear, popup_area);

    let lvl = app.builder.progression_slot_level.unwrap_or(1);
    let filtered = get_valid_asi_feats(&app.all_feats, lvl, app.builder.feat_picker_search.value());

    // Clamp cursor to the filtered result set.
    let len = filtered.len();
    let cursor = app
        .builder
        .feat_list_state
        .selected()
        .unwrap_or(0)
        .min(len.saturating_sub(1));
    app.builder
        .feat_list_state
        .select(if len == 0 { None } else { Some(cursor) });

    let items: Vec<ListItem> = filtered
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let is_cur = i == cursor;
            let prefix = if is_cur { ">> " } else { "   " };
            let style = if is_cur {
                theme::list_highlight().add_modifier(Modifier::BOLD)
            } else {
                theme::normal_text()
            };
            let source_label = f.source_slug_str();
            let display_name = if source_label.is_empty() {
                f.name.clone()
            } else {
                format!("{} [{}]", f.name, source_label.to_uppercase())
            };
            ListItem::new(Line::from(vec![
                Span::styled(prefix, theme::section_title()),
                Span::styled(display_name, style),
            ]))
        })
        .collect();

    let title = format!(
        " Choose Origin Feat — {} feat(s) — Search: {} ",
        len,
        app.builder.feat_picker_search.display_with_cursor()
    );
    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(theme::section_title()),
        )
        .highlight_style(theme::list_highlight().add_modifier(Modifier::BOLD));

    frame.render_stateful_widget(list, popup_area, &mut app.builder.feat_list_state);
}

fn handle_feat_modal_key(app: &mut App, key: KeyEvent) {
    let lvl = app.builder.progression_slot_level.unwrap_or(1);
    let feats = get_origin_feats(app);
    let filtered = get_valid_asi_feats(&feats, lvl, app.builder.feat_picker_search.value());
    let len = filtered.len();

    match key.code {
        KeyCode::Esc => {
            app.builder.show_feat_modal = false;
            app.builder.feat_picker_search.clear();
            app.builder.feat_list_state.select(None);
        }
        KeyCode::Up => {
            let cur = app.builder.feat_list_state.selected().unwrap_or(0);
            let next = if cur > 0 {
                cur - 1
            } else {
                len.saturating_sub(1)
            };
            app.builder.feat_list_state.select(Some(next));
        }
        KeyCode::Down => {
            let cur = app.builder.feat_list_state.selected().unwrap_or(0);
            let next = if cur + 1 < len { cur + 1 } else { 0 };
            app.builder.feat_list_state.select(Some(next));
        }
        KeyCode::Enter => {
            let selected = app.builder.feat_list_state.selected().unwrap_or(0);
            if let Some(f) = filtered.get(selected.min(len.saturating_sub(1))) {
                app.builder.background_feat_id = Some(f.id);
                app.status_msg = format!("Origin Feat '{}' selected.", f.name);
            }
            app.builder.show_feat_modal = false;
            app.builder.feat_picker_search.clear();
            app.builder.feat_list_state.select(None);
        }
        KeyCode::Backspace => {
            app.builder.feat_picker_search.delete_before();
            app.builder.feat_list_state.select(Some(0));
        }
        KeyCode::Char(c) => {
            app.builder.feat_picker_search.insert(c);
            app.builder.feat_list_state.select(Some(0));
        }
        _ => {}
    }
}

// ── Skill Choice Modal ────────────────────────────────────────────────────────
//
// Shown when the user presses Enter on a "skill_proficiency:N" DecisionSlot in
// the Level 1 progression tree. Displays only the skills listed in the class's
// `skill_choices.from` array, filtered by a live search string. Skills already
// chosen in other slots are shown dimmed and cannot be selected again.

/// Collect the skill option list for the currently highlighted class.
/// Returns (choose_count, allowed_skill_names).
/// Index (into `ids`) of the class whose skill options the picker shows: the
/// confirmed class first, then the highlighted list row. The highlight alone
/// is wrong in Edit mode, where the left list is a search list.
pub(crate) fn pick_skill_class_index(
    ids: &[i32],
    class_id: Option<i32>,
    highlighted: Option<usize>,
) -> Option<usize> {
    class_id
        .and_then(|id| ids.iter().position(|&c| c == id))
        .or(highlighted)
}

/// Skills taken by the *other* slots (the slot's own pick is never "taken").
pub(crate) fn taken_skills_for_slot(
    skill_choices: &[String],
    slot: usize,
) -> std::collections::HashSet<String> {
    skill_choices
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != slot)
        .filter(|(_, s)| !s.is_empty())
        .map(|(_, s)| s.clone())
        .collect()
}

fn get_class_skill_options(app: &App) -> (usize, Vec<String>) {
    let q = app.builder.class_search.value().to_lowercase();
    let filtered: Vec<&crate::models::Class> = app
        .classes
        .iter()
        .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
        .collect();
    let ids: Vec<i32> = app.classes.iter().map(|c| c.id).collect();
    let highlighted = app
        .builder
        .list_state
        .selected()
        .and_then(|i| filtered.get(i))
        .and_then(|c| ids.iter().position(|&id| id == c.id));
    let maybe_class: Option<crate::models::Class> =
        pick_skill_class_index(&ids, app.builder.class_id, highlighted)
            .map(|idx| app.classes[idx].clone());
    match maybe_class {
        None => (0, Vec::new()),
        Some(class) => step_class::parse_skill_choices_pub(&class),
    }
}

fn render_skill_choice_modal(app: &mut App, frame: &mut Frame, area: Rect) {
    let slot = app.builder.skill_choice_slot;
    let (choose_count, all_options) = get_class_skill_options(app);

    // Skills already committed to *other* slots must be greyed out and
    // excluded from selection to prevent duplicates.
    let taken = taken_skills_for_slot(&app.builder.skill_choices, slot);

    // Skills from higher priority sources (Species, Feat) that may trigger replacement
    let reserved_skills: std::collections::HashSet<String> = {
        let mut set = std::collections::HashSet::new();
        // Species skill
        if let Some(ref s) = app.builder.race_skill_choice {
            set.insert(s.to_lowercase());
        }
        // Feat skills
        for s in &app.builder.feat_skill_choices {
            set.insert(s.to_lowercase());
        }
        set
    };

    let search = app.builder.skill_choice_search.value().to_lowercase();
    let visible: Vec<(String, bool, bool)> = all_options
        .iter()
        .filter(|s| search.is_empty() || s.to_lowercase().contains(&search))
        .map(|s| {
            let is_taken = taken.contains(s);
            let is_reserved = reserved_skills.contains(&s.to_lowercase());
            (s.clone(), is_taken, is_reserved)
        })
        .collect();

    let len = visible.len();
    let cursor = app.builder.skill_choice_cursor.min(len.saturating_sub(1));
    app.builder.skill_choice_cursor = cursor;
    app.builder
        .skill_choice_list_state
        .select(if len == 0 { None } else { Some(cursor) });

    let popup_area = centered_popup(area, 60, 18);
    frame.render_widget(Clear, popup_area);

    let count_hint = if search.is_empty() {
        format!("{} skills", len)
    } else {
        format!("{}/{} skills", len, all_options.len())
    };

    let title = format!(
        " Skill Proficiency — Slot {}/{}   {}   Search: {}▌ ",
        slot + 1,
        choose_count,
        count_hint,
        app.builder.skill_choice_search,
    );

    let items: Vec<ListItem> = visible
        .iter()
        .enumerate()
        .map(|(i, (name, is_taken, is_reserved))| {
            let is_cursor = i == cursor;
            let prefix = if is_cursor { ">> " } else { "   " };
            if *is_taken {
                // Already chosen in another slot — dim, unselectable visually
                ListItem::new(Line::from(vec![
                    Span::styled(prefix, theme::muted_text()),
                    Span::styled(format!("{} (already chosen)", name), theme::muted_text()),
                ]))
            } else if *is_reserved {
                // Already from Species/BG — show replacement indicator
                let (pre, color, suffix) = (
                    "⚠ ",
                    theme::WARNING_COLOR,
                    " (Already from Species/BG — Replacement)",
                );
                ListItem::new(Line::from(vec![
                    Span::styled(prefix, theme::muted_text()),
                    Span::styled(pre, Style::default().fg(color)),
                    Span::styled(name.clone(), Style::default().fg(color)),
                    Span::styled(suffix, theme::muted_text()),
                ]))
            } else if is_cursor {
                ListItem::new(Line::from(vec![
                    Span::styled(prefix, theme::section_title()),
                    Span::styled(
                        name.clone(),
                        theme::list_highlight().add_modifier(Modifier::BOLD),
                    ),
                ]))
            } else {
                ListItem::new(Line::from(vec![
                    Span::styled(prefix, theme::muted_text()),
                    Span::styled(name.clone(), theme::normal_text()),
                ]))
            }
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(theme::section_title()),
        )
        .highlight_style(theme::list_highlight());

    frame.render_stateful_widget(list, popup_area, &mut app.builder.skill_choice_list_state);
}

fn handle_skill_choice_modal_key(app: &mut App, key: KeyEvent) {
    use crossterm::event::KeyModifiers;

    let (_, all_options) = get_class_skill_options(app);
    let slot = app.builder.skill_choice_slot;

    let taken = taken_skills_for_slot(&app.builder.skill_choices, slot);

    // Skills from higher priority sources (Species, Feat) that may trigger replacement
    let reserved_skills: std::collections::HashSet<String> = {
        let mut set = std::collections::HashSet::new();
        // Species skill
        if let Some(ref s) = app.builder.race_skill_choice {
            set.insert(s.to_lowercase());
        }
        // Feat skills
        for s in &app.builder.feat_skill_choices {
            set.insert(s.to_lowercase());
        }
        set
    };

    let search = app.builder.skill_choice_search.value().to_lowercase();
    let visible: Vec<(String, bool, bool)> = all_options
        .iter()
        .filter(|s| search.is_empty() || s.to_lowercase().contains(&search))
        .map(|s| {
            let is_taken = taken.contains(s);
            let is_reserved = reserved_skills.contains(&s.to_lowercase());
            (s.clone(), is_taken, is_reserved)
        })
        .collect();

    let len = visible.len();

    match key.code {
        KeyCode::Esc => {
            app.builder.show_skill_choice_modal = false;
            app.builder.skill_choice_search.clear();
            app.builder.skill_choice_cursor = 0;
        }

        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('K') => {
            if len > 0 {
                let cur = app.builder.skill_choice_cursor;
                app.builder.skill_choice_cursor = if cur == 0 { len - 1 } else { cur - 1 };
            }
        }

        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('J') => {
            if len > 0 {
                app.builder.skill_choice_cursor = (app.builder.skill_choice_cursor + 1) % len;
            }
        }

        KeyCode::Backspace => {
            app.builder.skill_choice_search.delete_before();
            app.builder.skill_choice_cursor = 0;
        }

        KeyCode::Char(c)
            if !key.modifiers.contains(KeyModifiers::CONTROL)
                && !key.modifiers.contains(KeyModifiers::ALT) =>
        {
            app.builder.skill_choice_search.insert(c);
            app.builder.skill_choice_cursor = 0;
        }

        KeyCode::Enter => {
            let cursor = app.builder.skill_choice_cursor.min(len.saturating_sub(1));
            if let Some((skill_name, is_taken, is_reserved)) = visible.get(cursor) {
                if *is_taken {
                    app.status_msg = format!("{} is already chosen in another slot.", skill_name);
                    return;
                }
                if *is_reserved {
                    // Warn user that this skill will be marked as replacement
                    app.status_msg = format!(
                        "Skill '{}' is already known from Species/BG. This will be selected as a replacement.",
                        skill_name
                    );
                }
                // Grow skill_choices vec to accommodate this slot index
                while app.builder.skill_choices.len() <= slot {
                    app.builder.skill_choices.push(String::new());
                }
                app.builder.skill_choices[slot] = skill_name.clone();
                app.status_msg = format!(
                    "Skill Proficiency '{}' selected for slot {}.",
                    skill_name,
                    slot + 1
                );
            }
            app.builder.show_skill_choice_modal = false;
            app.builder.skill_choice_search.clear();
            app.builder.skill_choice_cursor = 0;
        }

        _ => {}
    }
}

// ── Progression ASI Modal (multi-stage) ──────────────────────────────────────

const STAT_NAMES: [&str; 6] = [
    "Strength",
    "Dexterity",
    "Constitution",
    "Intelligence",
    "Wisdom",
    "Charisma",
];
const STAT_SHORT: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];

fn render_progression_asi_modal(app: &mut App, frame: &mut Frame, area: Rect) {
    use crate::models::app_state::AsiModalStage;
    let lvl = app.builder.progression_slot_level.unwrap_or(4);

    match app.builder.asi_modal_stage {
        AsiModalStage::Mode => render_asi_mode_stage(app, frame, area, lvl),
        AsiModalStage::Stats => render_asi_stats_stage(app, frame, area, lvl),
        AsiModalStage::Feat => render_asi_feat_stage(app, frame, area, lvl),
    }
}

fn render_asi_mode_stage(app: &App, frame: &mut Frame, area: Rect, lvl: i32) {
    let popup_area = centered_popup(area, 55, 10);
    frame.render_widget(Clear, popup_area);

    let block = Block::default()
        .title(format!(" ASI / Feat Choice — Level {} ", lvl))
        .borders(Borders::ALL)
        .border_style(theme::warning_text().add_modifier(Modifier::BOLD));
    let inner = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    let rows = Layout::vertical([
        Constraint::Length(1), // hint
        Constraint::Length(1), // spacer
        Constraint::Length(3), // option A
        Constraint::Length(1), // spacer
        Constraint::Length(3), // option B
    ])
    .split(inner);

    frame.render_widget(
        Paragraph::new(Span::styled("  Choose one:", theme::muted_text())),
        rows[0],
    );

    let (a_style, b_style) = if app.builder.asi_mode_cursor == 0 {
        (
            Style::default()
                .fg(theme::SELECTED_ROW_FG)
                .bg(theme::WARNING_COLOR)
                .add_modifier(Modifier::BOLD),
            theme::normal_text(),
        )
    } else {
        (
            theme::normal_text(),
            theme::list_highlight().add_modifier(Modifier::BOLD),
        )
    };

    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(" [ A ]  Ability Score Improvement ", a_style)),
            Line::from(Span::styled(
                "        +2 to one stat, or +1 to two stats",
                theme::muted_text(),
            )),
        ]),
        rows[2],
    );
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(" [ B ]  Choose a General Feat ", b_style)),
            Line::from(Span::styled(
                "        Pick any feat you qualify for",
                theme::muted_text(),
            )),
        ]),
        rows[4],
    );
}

/// Ability scores shown as the reference for an ASI. Edit mode uses the saved
/// character's scores; Create mode uses the builder values (never the sheet's
/// `active_character`, which may belong to another character).
pub fn asi_reference_scores(app: &App) -> [i32; 6] {
    if let crate::models::app_state::BuilderMode::Edit { baseline, .. } = &app.builder.mode {
        let c = &baseline.character;
        return [
            c.strength,
            c.dexterity,
            c.constitution,
            c.intelligence,
            c.wisdom,
            c.charisma,
        ];
    }
    let b = &app.builder;
    std::array::from_fn(|i| b.abilities[i] + b.bg_ability_bonuses[i])
}

fn render_asi_stats_stage(app: &mut App, frame: &mut Frame, area: Rect, lvl: i32) {
    let popup_area = centered_popup(area, 60, 20);
    frame.render_widget(Clear, popup_area);

    // Gather current ability scores for reference
    let scores = asi_reference_scores(app);

    let block = Block::default()
        .title(format!(" Ability Score Improvement — Level {} ", lvl))
        .borders(Borders::ALL)
        .border_style(theme::warning_text().add_modifier(Modifier::BOLD));
    let inner = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    // Decide total bonus display
    let slot0 = app.builder.asi_stat_slots[0];
    let slot1 = app.builder.asi_stat_slots[1];
    let bonus_hint = match (slot0, slot1) {
        (Some(a), Some(b)) if a == b => format!("+2 {}", STAT_SHORT[a]),
        (Some(a), Some(b)) => format!("+1 {} / +1 {}", STAT_SHORT[a], STAT_SHORT[b]),
        (Some(a), None) => format!("+1 {} / +1 ?", STAT_SHORT[a]),
        _ => "+1 ? / +1 ?".to_string(),
    };

    let sections = Layout::vertical([
        Constraint::Length(1), // hint
        Constraint::Length(1), // bonus summary
        Constraint::Length(1), // spacer
        Constraint::Length(3), // slot 0
        Constraint::Length(1), // spacer
        Constraint::Length(3), // slot 1
        Constraint::Min(0),    // stat picker (shown inline when open)
    ])
    .split(inner);

    frame.render_widget(
        Paragraph::new(Span::styled(
            "  Select two stat slots (same stat = +2, different = +1/+1):",
            theme::muted_text(),
        )),
        sections[0],
    );
    frame.render_widget(
        Paragraph::new(Span::styled(
            format!("  Total bonus: {}", bonus_hint),
            theme::section_title(),
        )),
        sections[1],
    );

    for (slot_idx, section) in [(0usize, sections[3]), (1usize, sections[5])] {
        let is_active = app.builder.asi_active_slot == slot_idx;
        let label = match app.builder.asi_stat_slots[slot_idx] {
            Some(s) => format!(
                "  Slot {}: {} ({}) ",
                slot_idx + 1,
                STAT_NAMES[s],
                scores[s]
            ),
            None => format!("  Slot {}: [ SELECT STAT ] ", slot_idx + 1),
        };
        let style = if is_active {
            Style::default()
                .fg(theme::SELECTED_ROW_FG)
                .bg(theme::WARNING_COLOR)
                .add_modifier(Modifier::BOLD)
        } else {
            theme::normal_text()
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(label, style))).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(if is_active {
                        theme::warning_text()
                    } else {
                        theme::muted_text()
                    }),
            ),
            section,
        );
    }

    // Inline stat picker when open
    if app.builder.asi_stat_picker_open {
        let picker_area = sections[6];
        let items: Vec<ListItem> = STAT_NAMES
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let cursor = if i == app.builder.asi_stat_picker_cursor {
                    ">> "
                } else {
                    "   "
                };
                ListItem::new(Line::from(vec![
                    Span::styled(cursor, theme::warning_text()),
                    Span::styled(
                        format!("{:<14} ({})", name, scores[i]),
                        theme::normal_text(),
                    ),
                ]))
            })
            .collect();
        let picker = List::new(items)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Pick Stat ")
                    .border_style(theme::warning_text().add_modifier(Modifier::BOLD)),
            )
            .highlight_style(
                Style::default()
                    .bg(theme::WARNING_COLOR)
                    .fg(theme::SELECTED_ROW_FG),
            );
        frame.render_widget(picker, picker_area);
    }
}

pub fn get_valid_asi_feats<'a>(
    feats: &'a [crate::models::Feat],
    lvl: i32,
    search: &str,
) -> Vec<&'a crate::models::Feat> {
    let search = search.to_lowercase();
    let mut valid_feats: std::collections::HashMap<String, &'a crate::models::Feat> =
        std::collections::HashMap::new();

    for f in feats.iter() {
        // Step 1: Minimum level constraint (can only be taken if max requirement <= character level)
        if f.min_level() > lvl {
            continue;
        }

        // Step 2: Pencarian
        if !search.is_empty() && !f.name.to_lowercase().contains(&search) {
            continue;
        }

        // Step 3: De-duplicate by Feat Name
        // Prioritize the "xphb" source (2024 rules) or the latest edition.
        let lower_name = f.name.to_lowercase();
        let current_source = f.source_slug_str().to_lowercase();

        if let Some(existing) = valid_feats.get(&lower_name) {
            let existing_source = existing.source_slug_str().to_lowercase();
            // Override/replace the old entry if the new one is XPHB.
            if current_source == "xphb" && existing_source != "xphb" {
                valid_feats.insert(lower_name, f);
            }
        } else {
            valid_feats.insert(lower_name, f);
        }
    }

    let mut filtered: Vec<&'a crate::models::Feat> = valid_feats.into_values().collect();
    filtered.sort_by(|a, b| a.name.cmp(&b.name));
    filtered
}

fn render_asi_feat_stage(app: &mut App, frame: &mut Frame, area: Rect, lvl: i32) {
    let popup_area = centered_popup(area, 65, 22);
    frame.render_widget(Clear, popup_area);

    let search = app.builder.asi_feat_search.value();
    let filtered = get_valid_asi_feats(&app.all_feats, lvl, search);

    let len = filtered.len();
    // Clamp cursor and keep list_state in sync so Ratatui scrolls the viewport.
    let cursor = app.builder.asi_feat_cursor.min(len.saturating_sub(1));
    app.builder.asi_feat_cursor = cursor;
    app.builder
        .feat_list_state
        .select(if len == 0 { None } else { Some(cursor) });

    let items: Vec<ListItem> = filtered
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let is_cur = i == cursor;
            let prefix = if is_cur { ">> " } else { "   " };
            let style = if is_cur {
                theme::list_highlight().add_modifier(Modifier::BOLD)
            } else {
                theme::normal_text()
            };
            let source_label = f.source_slug_str();
            let display_name = if source_label.is_empty() {
                f.name.clone()
            } else {
                format!("{} [{}]", f.name, source_label.to_uppercase())
            };

            ListItem::new(Line::from(vec![
                Span::styled(prefix, theme::section_title()),
                Span::styled(display_name, style),
            ]))
        })
        .collect();

    let count_hint = if search.is_empty() {
        format!("{} feats", len)
    } else {
        format!("{}/{} feats", len, app.all_feats.len())
    };

    let title = format!(
        " Choose Feat — Level {}   {}   Search: {}▌ ",
        lvl,
        count_hint,
        app.builder.asi_feat_search.value(),
    );

    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(theme::section_title()),
        )
        // highlight_style applies to the selected item's background via ListState;
        // the baked prefix gives a clear visual indicator on top of that.
        .highlight_style(theme::list_highlight());

    frame.render_stateful_widget(list, popup_area, &mut app.builder.feat_list_state);
}

fn handle_progression_asi_modal_key(app: &mut App, key: KeyEvent) {
    use crate::models::app_state::AsiModalStage;

    match app.builder.asi_modal_stage {
        AsiModalStage::Mode => handle_asi_mode_key(app, key),
        AsiModalStage::Stats => handle_asi_stats_key(app, key),
        AsiModalStage::Feat => handle_asi_feat_key(app, key),
    }
}

fn handle_asi_mode_key(app: &mut App, key: KeyEvent) {
    use crate::models::app_state::AsiModalStage;
    match key.code {
        KeyCode::Esc => {
            app.builder.show_progression_asi_modal = false;
            app.builder.asi_modal_stage = AsiModalStage::Mode;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            app.builder.asi_mode_cursor = 0;
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.builder.asi_mode_cursor = 1;
        }
        KeyCode::Char('a') | KeyCode::Char('A') => {
            app.builder.asi_modal_stage = AsiModalStage::Stats;
            app.builder.asi_stat_slots = [None, None];
            app.builder.asi_active_slot = 0;
            app.builder.asi_stat_picker_open = false;
        }
        KeyCode::Char('b') | KeyCode::Char('B') => {
            app.builder.asi_modal_stage = AsiModalStage::Feat;
            app.builder.asi_feat_cursor = 0;
            app.builder.asi_feat_search.clear();
        }
        KeyCode::Enter => {
            if app.builder.asi_mode_cursor == 0 {
                app.builder.asi_modal_stage = AsiModalStage::Stats;
                app.builder.asi_stat_slots = [None, None];
                app.builder.asi_active_slot = 0;
                app.builder.asi_stat_picker_open = false;
            } else {
                app.builder.asi_modal_stage = AsiModalStage::Feat;
                app.builder.asi_feat_cursor = 0;
                app.builder.asi_feat_search.clear();
            }
        }
        _ => {}
    }
}

fn handle_asi_stats_key(app: &mut App, key: KeyEvent) {
    use crate::models::app_state::AsiModalStage;

    if app.builder.asi_stat_picker_open {
        // ── Stat picker is open: navigate within the 6-stat list ────────────
        match key.code {
            KeyCode::Esc => {
                app.builder.asi_stat_picker_open = false;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if app.builder.asi_stat_picker_cursor > 0 {
                    app.builder.asi_stat_picker_cursor -= 1;
                } else {
                    app.builder.asi_stat_picker_cursor = 5;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                app.builder.asi_stat_picker_cursor = (app.builder.asi_stat_picker_cursor + 1) % 6;
            }
            KeyCode::Enter => {
                let chosen = app.builder.asi_stat_picker_cursor;
                app.builder.asi_stat_slots[app.builder.asi_active_slot] = Some(chosen);
                app.builder.asi_stat_picker_open = false;
                // Auto-advance to the other slot if it is still empty
                let other = 1 - app.builder.asi_active_slot;
                if app.builder.asi_stat_slots[other].is_none() {
                    app.builder.asi_active_slot = other;
                }
            }
            _ => {}
        }
        return;
    }

    // ── Picker closed: navigate the two slots ────────────────────────────────
    match key.code {
        KeyCode::Esc => {
            // Step back to mode selection
            app.builder.asi_modal_stage = AsiModalStage::Mode;
            app.builder.asi_stat_slots = [None, None];
            app.builder.asi_stat_picker_open = false;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            app.builder.asi_active_slot = 0;
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.builder.asi_active_slot = 1;
        }
        KeyCode::Enter => {
            // If both slots are filled → submit
            if app.builder.asi_stat_slots[0].is_some() && app.builder.asi_stat_slots[1].is_some() {
                submit_asi_stats(app);
            } else {
                // Open the picker for the active slot
                app.builder.asi_stat_picker_open = true;
                app.builder.asi_stat_picker_cursor =
                    app.builder.asi_stat_slots[app.builder.asi_active_slot].unwrap_or(0);
            }
        }
        KeyCode::Char(' ') => {
            // Space opens picker for active slot
            app.builder.asi_stat_picker_open = true;
            app.builder.asi_stat_picker_cursor =
                app.builder.asi_stat_slots[app.builder.asi_active_slot].unwrap_or(0);
        }
        KeyCode::Char('d') | KeyCode::Delete => {
            // Clear active slot
            app.builder.asi_stat_slots[app.builder.asi_active_slot] = None;
        }
        _ => {}
    }
}

fn handle_asi_feat_key(app: &mut App, key: KeyEvent) {
    use crate::models::app_state::AsiModalStage;
    use crossterm::event::KeyModifiers;

    let lvl = app.builder.progression_slot_level.unwrap_or(4);
    let search = app.builder.asi_feat_search.value();
    let filtered_len = get_valid_asi_feats(&app.all_feats, lvl, search).len();

    match key.code {
        KeyCode::Esc => {
            // Step back to mode selection
            app.builder.asi_modal_stage = AsiModalStage::Mode;
            app.builder.asi_feat_search.clear();
        }
        KeyCode::Up | KeyCode::Char('k') => {
            if app.builder.asi_feat_cursor > 0 {
                app.builder.asi_feat_cursor -= 1;
            } else {
                app.builder.asi_feat_cursor = filtered_len.saturating_sub(1);
            }
        }
        KeyCode::Down | KeyCode::Char('j') => {
            if filtered_len > 0 {
                app.builder.asi_feat_cursor = (app.builder.asi_feat_cursor + 1) % filtered_len;
            }
        }
        KeyCode::Backspace => {
            app.builder.asi_feat_search.delete_before();
            app.builder.asi_feat_cursor = 0;
        }
        KeyCode::Char(c)
            if !key.modifiers.contains(KeyModifiers::CONTROL)
                && !key.modifiers.contains(KeyModifiers::ALT) =>
        {
            app.builder.asi_feat_search.insert(c);
            app.builder.asi_feat_cursor = 0;
        }
        KeyCode::Enter => {
            submit_asi_feat(app);
        }
        _ => {}
    }
}

// ── Submit helpers ─────────────────────────────────────────────────────────────

/// Class that owns the ASI/feat slot currently being filled.
///
/// Single place to change when multiclass lands: it will switch to the
/// active multiclass entry. For now it is the primary class.
fn asi_target_class_id(app: &App) -> Option<i32> {
    app.builder.active_class_id()
}

/// Insert or replace the structured choice for `(class_id, level)`.
fn upsert_structured_asi(app: &mut App, choice: crate::models::app_state::BuilderAsiChoice) {
    let list = &mut app.builder.structured_asi_choices;
    match list
        .iter_mut()
        .find(|c| c.class_id == choice.class_id && c.level == choice.level)
    {
        Some(existing) => *existing = choice,
        None => list.push(choice),
    }
}

/// Build bumps array from the two stat slots and post to the API.
fn submit_asi_stats(app: &mut App) {
    use crate::models::app_state::AsiModalStage;

    let slot0 = match app.builder.asi_stat_slots[0] {
        Some(s) => s,
        None => {
            app.status_msg = "Please fill both stat slots.".to_string();
            return;
        }
    };
    let slot1 = match app.builder.asi_stat_slots[1] {
        Some(s) => s,
        None => {
            app.status_msg = "Please fill both stat slots.".to_string();
            return;
        }
    };

    // Build bumps: same stat twice → +2; different → +1/+1
    let mut bumps = [0i32; 6];
    bumps[slot0] += 1;
    bumps[slot1] += 1;

    let label = if slot0 == slot1 {
        format!("+2 {}", STAT_NAMES[slot0])
    } else {
        format!("+1 {} / +1 {}", STAT_NAMES[slot0], STAT_NAMES[slot1])
    };

    let lvl = app.builder.progression_slot_level.unwrap_or(4);

    // Save choice to local builder state
    app.builder.asi_choices.insert(lvl, label.clone());
    if let Some(class_id) = asi_target_class_id(app) {
        upsert_structured_asi(
            app,
            crate::models::app_state::BuilderAsiChoice {
                class_id,
                level: lvl,
                bumps,
                feat_id: None,
                label: label.clone(),
            },
        );
    }

    // Update local progression manifest if present
    if let Some(ref mut manifest) = app.builder.progression_manifest
        && let Some(dp) = manifest
            .decision_points
            .iter_mut()
            .find(|dp| dp.level == lvl && dp.choice_type == "asi")
    {
        dp.status = crate::models::DecisionStatus::Complete;
        dp.current_choices = vec![crate::models::DecisionPointChoice {
            id: "asi".to_string(),
            description: label.clone(),
        }];
    }

    // The save plan (`build_submission_plan` / `build_edit_plan`) posts the choice.
    app.status_msg = format!("ASI '{}' chosen.", label);

    app.builder.show_progression_asi_modal = false;
    app.builder.asi_modal_stage = AsiModalStage::Mode;
    app.builder.asi_stat_slots = [None, None];
}

/// Pick the currently highlighted feat and post to the API.
fn submit_asi_feat(app: &mut App) {
    use crate::models::app_state::AsiModalStage;

    let lvl = app.builder.progression_slot_level.unwrap_or(4);
    let search_val = app.builder.asi_feat_search.value().to_owned();
    let search = search_val.as_str();
    let filtered = get_valid_asi_feats(&app.all_feats, lvl, search);

    let cursor = app
        .builder
        .asi_feat_cursor
        .min(filtered.len().saturating_sub(1));
    let feat = match filtered.get(cursor) {
        Some(f) => (*f).clone(),
        None => {
            app.status_msg = "No feat selected.".to_string();
            return;
        }
    };

    let lvl = app.builder.progression_slot_level.unwrap_or(4);

    // Save choice to local builder state
    app.builder.asi_choices.insert(lvl, feat.name.clone());
    if let Some(class_id) = asi_target_class_id(app) {
        upsert_structured_asi(
            app,
            crate::models::app_state::BuilderAsiChoice {
                class_id,
                level: lvl,
                bumps: [0; 6],
                feat_id: Some(feat.id),
                label: feat.name.clone(),
            },
        );
    }

    // Update local progression manifest if present
    if let Some(ref mut manifest) = app.builder.progression_manifest
        && let Some(dp) = manifest
            .decision_points
            .iter_mut()
            .find(|dp| dp.level == lvl && dp.choice_type == "asi")
    {
        dp.status = crate::models::DecisionStatus::Complete;
        dp.current_choices = vec![crate::models::DecisionPointChoice {
            id: feat.id.to_string(),
            description: feat.name.clone(),
        }];
    }

    // The save plan (`build_submission_plan` / `build_edit_plan`) posts the choice.
    app.status_msg = format!("Feat '{}' chosen.", feat.name);

    app.builder.show_progression_asi_modal = false;
    app.builder.asi_modal_stage = AsiModalStage::Mode;
    app.builder.asi_feat_search.clear();
    app.builder.asi_feat_cursor = 0;
}

// ── Weapon Mastery Modal ──

fn render_progression_wm_modal(app: &mut App, frame: &mut Frame, area: Rect) {
    let popup_area = centered_popup(area, 65, 16);
    frame.render_widget(Clear, popup_area);

    let weapons = app.filtered_mastery_weapons();
    let lvl = app.builder.progression_slot_level.unwrap_or(1);

    let items: Vec<ListItem> = weapons
        .iter()
        .map(|w| {
            let mastery_prop = crate::utils::weapon_mastery::get_mastery_property(&w.name);
            ListItem::new(Line::from(vec![
                Span::styled(
                    w.name.clone(),
                    Style::default()
                        .fg(theme::NORMAL_TEXT_COLOR)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("  [{}]", mastery_prop), theme::section_title()),
            ]))
        })
        .collect();

    let title = format!(" Choose Weapon Mastery (Level {}) ", lvl);
    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(theme::section_title()),
        )
        .highlight_style(theme::list_highlight().add_modifier(Modifier::BOLD))
        .highlight_symbol(">> ");

    frame.render_stateful_widget(list, popup_area, &mut app.builder.feat_list_state);
}

fn handle_progression_wm_modal_key(app: &mut App, key: KeyEvent) {
    let weapons = app.filtered_mastery_weapons();
    if weapons.is_empty() {
        app.builder.show_progression_wm_modal = false;
        return;
    }

    match key.code {
        KeyCode::Esc => {
            app.builder.show_progression_wm_modal = false;
        }
        KeyCode::Up => {
            let cur = app.builder.feat_list_state.selected().unwrap_or(0);
            let next = if cur > 0 { cur - 1 } else { weapons.len() - 1 };
            app.builder.feat_list_state.select(Some(next));
        }
        KeyCode::Down => {
            let cur = app.builder.feat_list_state.selected().unwrap_or(0);
            let next = if cur + 1 < weapons.len() { cur + 1 } else { 0 };
            app.builder.feat_list_state.select(Some(next));
        }
        KeyCode::Enter => {
            let selected = app.builder.feat_list_state.selected().unwrap_or(0);
            let weapon_name = app
                .filtered_mastery_weapons()
                .get(selected)
                .map(|w| w.name.clone());
            if let Some(wname) = weapon_name {
                if !app.builder.weapon_mastery_choices.contains(&wname) {
                    app.builder.weapon_mastery_choices.push(wname.clone());
                }
                let lvl = app.builder.progression_slot_level.unwrap_or(1);
                if let Some(ref mut manifest) = app.builder.progression_manifest
                    && let Some(dp) = manifest
                        .decision_points
                        .iter_mut()
                        .find(|dp| dp.level == lvl && dp.choice_type == "weapon_mastery")
                {
                    dp.status = crate::models::DecisionStatus::Complete;
                    if !dp.current_choices.iter().any(|c| c.description == wname) {
                        dp.current_choices.push(crate::models::DecisionPointChoice {
                            id: wname.clone(),
                            description: wname.clone(),
                        });
                    }
                }
                app.status_msg = format!("Weapon Mastery '{}' selected.", wname);
                step_class::refresh_progression_manifest(app);
            }
            app.builder.show_progression_wm_modal = false;
        }
        _ => {}
    }
}

// ── Feature Detail Modal (Ctrl+K) ──

fn render_feature_detail_modal(app: &mut App, frame: &mut Frame, area: Rect) {
    if let Some((title, body)) = &app.builder.feature_detail_modal {
        let popup_area = centered_popup(area, 75, 18);
        frame.render_widget(Clear, popup_area);

        let p = Paragraph::new(body.as_str())
            .block(
                Block::default()
                    .title(format!(" {} ", title))
                    .borders(Borders::ALL)
                    .border_style(theme::warning_text().add_modifier(Modifier::BOLD)),
            )
            .wrap(Wrap { trim: true })
            .scroll((app.builder.feature_modal_scroll, 0));

        frame.render_widget(p, popup_area);
    }
}

fn handle_feature_detail_modal_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc | KeyCode::Enter => {
            app.builder.feature_detail_modal = None;
            app.builder.feature_modal_scroll = 0;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            app.builder.feature_modal_scroll = app.builder.feature_modal_scroll.saturating_sub(1);
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.builder.feature_modal_scroll = app.builder.feature_modal_scroll.saturating_add(1);
        }
        _ => {}
    }
}

/// Full-area failure screen shown after a partial submission.
fn render_submission_failure(app: &App, frame: &mut Frame, area: Rect) {
    let Some(f) = &app.ui.submission_failure else {
        return;
    };
    frame.render_widget(Clear, area);
    let mut lines = vec![
        Line::from(Span::styled(
            " Character creation failed ",
            theme::error_text().add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(f.message.clone(), theme::error_text())),
        Line::from(""),
    ];
    if let Some(id) = &f.character_id {
        lines.push(Line::from(vec![
            Span::styled("A partial character was created: ", theme::muted_text()),
            Span::styled(id.clone(), theme::warning_text()),
        ]));
        lines.push(Line::from(Span::styled(
            "  [D] Delete the partial character",
            theme::normal_text(),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "No character was created — nothing to delete.",
            theme::muted_text(),
        )));
    }
    lines.push(Line::from(Span::styled(
        "  [R] Go back to Summary and try again",
        theme::normal_text(),
    )));
    lines.push(Line::from(Span::styled(
        "  [Esc] Back to Summary (keep the draft)",
        theme::muted_text(),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Your draft is kept so nothing is lost.",
        theme::muted_text(),
    )));

    frame.render_widget(
        Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Submission Failed ")
                    .border_style(theme::error_text()),
            )
            .wrap(Wrap { trim: true }),
        area,
    );
}

// ── Expertise modal (Wizard Scholar) ─────────────────────────────────────────

/// Skills offered for expertise: allowed list ∩ already proficient.
/// Duplicated here rather than exported so the modal stays self-contained;
/// both call sites use `models::expertise::eligible_skills` as the rule.
fn expertise_options(app: &App) -> Vec<String> {
    // Same class resolution as the tree and the slot status (highlighted row
    // first, `class_id` fallback) and the same canonical proficient set —
    // one source of truth for all three (A2 fix).
    let Some(class) = crate::ui::builder::step_class::viewed_class(app) else {
        return Vec::new();
    };
    let level = app.builder.active_class_level();
    let Some(grant) = crate::models::expertise::grant_for(&class.name, level) else {
        return Vec::new();
    };
    crate::models::expertise::eligible_skills(
        grant,
        &crate::ui::builder::step_class::proficient_skill_names_pub(app),
    )
}

fn render_expertise_modal(app: &mut App, frame: &mut Frame, area: Rect) {
    let all = expertise_options(app);
    let search = app.builder.expertise_search.value().to_lowercase();
    let visible: Vec<String> = all
        .iter()
        .filter(|s| search.is_empty() || s.contains(&search))
        .cloned()
        .collect();

    let len = visible.len();
    let cursor = app.builder.expertise_cursor.min(len.saturating_sub(1));
    app.builder.expertise_cursor = cursor;

    let popup_area = centered_popup(area, 60, 18);
    frame.render_widget(Clear, popup_area);

    let title = if all.is_empty() {
        " Expertise — nothing available: pick a Scholar skill first ".to_string()
    } else {
        format!(" Expertise — choose 1 of {} ", all.len())
    };

    let items: Vec<ListItem> = visible
        .iter()
        .map(|s| {
            let chosen = app.builder.expertise_choice.as_deref() == Some(s.as_str());
            let prefix = if chosen { "[X]" } else { "[ ]" };
            ListItem::new(format!(
                "{} {}",
                prefix,
                crate::models::compendium::title_case_word(s)
            ))
        })
        .collect();

    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(theme::section_title());

    if items.is_empty() {
        let list = List::new(vec![ListItem::new(if all.is_empty() {
            "No proficient skill from the allowed list yet."
        } else {
            "No match for the search."
        })]);
        frame.render_widget(list.block(block).style(theme::normal_text()), popup_area);
    } else {
        let list = List::new(items)
            .highlight_style(theme::list_highlight().add_modifier(Modifier::BOLD))
            .highlight_symbol(">> ");
        let mut list_state = ratatui::widgets::ListState::default().with_selected(Some(cursor));
        frame.render_stateful_widget(
            list.block(block).style(theme::normal_text()),
            popup_area,
            &mut list_state,
        );
    }
}

fn handle_expertise_modal_key(app: &mut App, key: KeyEvent) {
    let options = expertise_options(app);
    match key.code {
        KeyCode::Esc => {
            app.builder.show_expertise_modal = false;
        }
        KeyCode::Up => {
            app.builder.expertise_cursor = app.builder.expertise_cursor.saturating_sub(1);
        }
        KeyCode::Down => {
            if app.builder.expertise_cursor + 1 < options.len() {
                app.builder.expertise_cursor += 1;
            }
        }
        KeyCode::Enter => {
            if let Some(skill) = options.get(app.builder.expertise_cursor) {
                app.builder.expertise_choice = Some(skill.clone());
                app.builder.show_expertise_modal = false;
                app.status_msg = format!(
                    "Expertise: {} (upgrades the existing proficiency).",
                    crate::models::compendium::title_case_word(skill)
                );
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make_test_feat(
        id: i32,
        name: &str,
        source_slug: Option<&str>,
        prereq: Option<serde_json::Value>,
    ) -> crate::models::Feat {
        crate::models::Feat {
            id,
            name: name.to_string(),
            source_id: 1,
            source_slug: source_slug.map(|s| s.to_string()),
            prerequisite: prereq,
            ability: None,
            entries: json!([]),
            has_uses: false,
        }
    }

    #[test]
    fn test_get_valid_asi_feats_level_filtering() {
        let feats = vec![
            make_test_feat(1, "Alert", Some("xphb"), None), // min_level = 1
            make_test_feat(2, "Actor", Some("xphb"), Some(json!([{"level": 4}]))), // min_level = 4
            make_test_feat(
                3,
                "Boon of Combat Prowess",
                Some("xphb"),
                Some(json!([{"level": {"level": 19}}])),
            ), // min_level = 19
        ];

        let filtered_lvl4 = get_valid_asi_feats(&feats, 4, "");
        assert_eq!(filtered_lvl4.len(), 2);
        assert!(filtered_lvl4.iter().any(|f| f.name == "Alert"));
        assert!(filtered_lvl4.iter().any(|f| f.name == "Actor"));
        assert!(
            !filtered_lvl4
                .iter()
                .any(|f| f.name == "Boon of Combat Prowess")
        );

        let filtered_lvl19 = get_valid_asi_feats(&feats, 19, "");
        assert_eq!(filtered_lvl19.len(), 3);
    }

    #[test]
    fn test_get_valid_asi_feats_deduplication_prefers_xphb() {
        let feats = vec![
            make_test_feat(1, "Alert", Some("phb"), None),
            make_test_feat(2, "Alert", Some("xphb"), None),
            make_test_feat(3, "Actor", Some("phb"), None),
        ];

        let filtered = get_valid_asi_feats(&feats, 4, "");
        assert_eq!(filtered.len(), 2);

        let alert = filtered.iter().find(|f| f.name == "Alert").unwrap();
        assert_eq!(alert.id, 2);
        assert_eq!(alert.source_slug.as_deref(), Some("xphb"));
    }

    #[test]
    fn test_get_valid_asi_feats_search_filter() {
        let feats = vec![
            make_test_feat(1, "Alert", Some("xphb"), None),
            make_test_feat(2, "Actor", Some("xphb"), None),
            make_test_feat(3, "Tough", Some("xphb"), None),
        ];

        let filtered = get_valid_asi_feats(&feats, 4, "act");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "Actor");
    }

    #[test]
    fn expertise_modal_renders_hover_indicator_on_cursor_row() {
        use ratatui::{Terminal, backend::TestBackend};

        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut app = App::new(
            crate::client::ApiClient::with_base_url("http://127.0.0.1:0".into()),
            rt.handle().clone(),
        );
        app.classes.push(
            serde_json::from_value(serde_json::json!({
                "id": 1,
                "name": "Wizard",
                "hit_die": 6,
                "source_slug": "XPHB",
                "skill_choices": null,
                "proficiency_saves": [],
                "starting_equipment": null,
                "class_table": null,
                "spell_slots": null
            }))
            .unwrap(),
        );
        app.builder.class_id = Some(1);
        app.builder.level = 2;
        app.builder.skill_choices = vec!["Arcana".into(), "History".into()];
        app.builder.expertise_cursor = 1;

        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                render_expertise_modal(&mut app, frame, area);
            })
            .unwrap();

        let buf = terminal.backend().buffer();
        let rows: Vec<String> = (0..24)
            .map(|y| (0..80).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect();
        let arcana_row = rows
            .iter()
            .find(|r| r.contains("Arcana"))
            .expect("Arcana row");
        let history_row = rows
            .iter()
            .find(|r| r.contains("History"))
            .expect("History row");
        assert!(!arcana_row.contains(">> "));
        assert!(history_row.contains(">> "));
    }

    fn grant_app() -> App {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _g = rt.enter();
        let mut app = App::new(crate::client::ApiClient::new(), rt.handle().clone());
        app.builder.step = CharacterCreationStep::Class;
        app
    }

    fn open_test_picker(app: &mut App, required: usize) {
        app.builder.active_grant_picker = Some(crate::models::grant_picker::GrantPicker {
            grant_key: Some("class:test:skill".to_string()),
            choice_type: "skill".to_string(),
            title: "Test grant".to_string(),
            required_count: required,
            options: vec!["Abyssal".into(), "Celestial".into(), "Draconic".into()],
            selected: Vec::new(),
            cursor: 0,
            search: String::new(),
        });
    }

    fn press_key(app: &mut App, code: KeyCode) {
        handle_key(app, KeyEvent::from(code));
    }

    #[test]
    fn grant_picker_enter_commits_required_picks_and_closes() {
        let mut app = grant_app();
        open_test_picker(&mut app, 2);
        press_key(&mut app, KeyCode::Enter); // Abyssal, still incomplete
        assert!(app.builder.active_grant_picker.is_some());
        press_key(&mut app, KeyCode::Down);
        press_key(&mut app, KeyCode::Enter); // Celestial completes -> commit
        assert!(app.builder.active_grant_picker.is_none());
        assert_eq!(
            app.builder.grant_choices.get("class:test:skill"),
            Some(&vec!["Abyssal".to_string(), "Celestial".to_string()])
        );
    }

    #[test]
    fn grant_picker_esc_closes_without_saving() {
        let mut app = grant_app();
        open_test_picker(&mut app, 2);
        press_key(&mut app, KeyCode::Enter);
        press_key(&mut app, KeyCode::Esc);
        assert!(app.builder.active_grant_picker.is_none());
        assert!(app.builder.grant_choices.is_empty());
    }

    #[test]
    fn grant_picker_cannot_select_more_than_required() {
        let mut app = grant_app();
        open_test_picker(&mut app, 2);
        press_key(&mut app, KeyCode::Char(' ')); // Abyssal
        press_key(&mut app, KeyCode::Down);
        press_key(&mut app, KeyCode::Char(' ')); // Celestial
        press_key(&mut app, KeyCode::Down);
        press_key(&mut app, KeyCode::Char(' ')); // Draconic refused
        let picker = app.builder.active_grant_picker.as_ref().expect("open");
        assert_eq!(picker.selected, vec!["Abyssal", "Celestial"]);
    }

    #[test]
    fn grant_picker_search_filters_and_resets_cursor() {
        let mut app = grant_app();
        open_test_picker(&mut app, 1);
        press_key(&mut app, KeyCode::Down);
        press_key(&mut app, KeyCode::Char('d'));
        let picker = app.builder.active_grant_picker.as_ref().expect("open");
        assert_eq!(picker.search, "d");
        assert_eq!(picker.cursor, 0);
        assert_eq!(picker.filtered_options(), vec!["Draconic"]);
    }

    #[test]
    fn grant_picker_modal_renders_marks_and_marker() {
        let mut app = grant_app();
        open_test_picker(&mut app, 2);
        press_key(&mut app, KeyCode::Char(' ')); // select Abyssal
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        terminal
            .draw(|f| render_grant_picker_modal(&app, f, f.area()))
            .unwrap();
        let buf = terminal.backend().buffer();
        let mut text = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                text.push_str(buf[(x, y)].symbol());
            }
            text.push('\n');
        }
        assert!(text.contains(">> [X] Abyssal"), "marker missing: {text}");
        assert!(
            text.contains("[ ] Celestial"),
            "unselected row missing: {text}"
        );
        assert!(text.contains("(1/2)"), "count missing: {text}");
    }

    fn asi_test_app() -> (App, tokio::runtime::Runtime) {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let app = App::new(crate::client::ApiClient::new(), rt.handle().clone());
        (app, rt)
    }

    #[test]
    fn asi_stats_in_create_mode_upserts_structured_choice_without_network() {
        let (mut app, _rt) = asi_test_app();
        app.builder.class_id = Some(7);
        app.builder.progression_slot_level = Some(4);
        let base = app.builder.abilities;

        app.builder.asi_stat_slots = [Some(3), Some(3)];
        submit_asi_stats(&mut app);
        assert_eq!(app.builder.structured_asi_choices.len(), 1);
        let first = &app.builder.structured_asi_choices[0];
        assert_eq!((first.class_id, first.level), (7, 4));
        assert_eq!(first.bumps, [0, 0, 0, 2, 0, 0]);
        assert_eq!(first.feat_id, None);

        // Same (class, level) again replaces rather than appends.
        app.builder.asi_stat_slots = [Some(1), Some(4)];
        submit_asi_stats(&mut app);
        assert_eq!(app.builder.structured_asi_choices.len(), 1);
        assert_eq!(
            app.builder.structured_asi_choices[0].bumps,
            [0, 1, 0, 0, 1, 0]
        );

        // Legacy display map still updated; abilities never mutated.
        assert!(app.builder.asi_choices.contains_key(&4));
        assert_eq!(app.builder.abilities, base);
    }

    #[test]
    fn asi_feat_in_create_mode_upserts_feat_choice() {
        let (mut app, _rt) = asi_test_app();
        app.builder.class_id = Some(7);
        app.builder.progression_slot_level = Some(8);
        app.all_feats = vec![make_test_feat(42, "Alert", None, None)];
        submit_asi_feat(&mut app);
        assert_eq!(app.builder.structured_asi_choices.len(), 1);
        let c = &app.builder.structured_asi_choices[0];
        assert_eq!((c.class_id, c.level, c.feat_id), (7, 8, Some(42)));
        assert_eq!(c.bumps, [0; 6]);
    }
}

#[cfg(test)]
mod edit_mode_tests {
    use super::*;
    use crate::app::submission::EditBaseline;
    use crate::models::app_state::BuilderMode;
    use crossterm::event::{KeyEvent, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};

    fn test_app() -> App {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        App::new(crate::client::ApiClient::new(), rt.handle().clone())
    }

    fn edit_mode(app: &mut App) {
        app.builder.mode = BuilderMode::Edit {
            character_id: uuid::Uuid::nil(),
            baseline: Box::new(EditBaseline {
                character_id: uuid::Uuid::nil(),
                character: crate::models::character::Character::default(),
                name: "Biru".into(),
                class_id: None,
                level: 1,
                subclass_id: None,
                classes: Vec::new(),
                proficiencies: Vec::new(),
                completed_points: Vec::new(),
                weapon_mastery_choices: Vec::new(),
                known_spells: Vec::new(),
            }),
        };
    }

    fn press(app: &mut App, code: KeyCode) {
        handle_key(app, KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn edit_mode_locked_background_ignores_typing_and_moves_on_enter_and_esc() {
        let mut app = test_app();
        edit_mode(&mut app);
        app.builder.step = CharacterCreationStep::Background;
        app.builder.bg_id = Some(7);

        press(&mut app, KeyCode::Char('z'));
        press(&mut app, KeyCode::Char('q'));
        assert_eq!(app.builder.bg_picker.search.value(), "");
        assert_eq!(app.builder.bg_id, Some(7));
        assert_eq!(app.builder.step, CharacterCreationStep::Background);

        press(&mut app, KeyCode::Enter);
        assert_eq!(app.builder.step, CharacterCreationStep::Species);

        app.builder.step = CharacterCreationStep::Background;
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.builder.step, CharacterCreationStep::Class);
    }

    #[test]
    fn edit_mode_stepper_shows_edit_tag_and_locks() {
        let mut app = test_app();
        edit_mode(&mut app);
        app.builder.step = CharacterCreationStep::Species;
        let backend = TestBackend::new(160, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render(&mut app, f)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("[EDIT]"), "stepper missing [EDIT]");
        assert!(text.contains("🔒"), "stepper missing lock icon");
        assert!(text.contains("Locked in Edit Mode"), "banner missing");
    }

    #[test]
    fn edit_mode_class_esc_returns_to_sheet_or_list() {
        use crate::models::app_state::Screen;
        let mut app = test_app();
        edit_mode(&mut app);
        app.builder.step = CharacterCreationStep::Class;
        app.screen = Screen::CharacterBuilder;
        app.edit_return_to_sheet = true;
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.screen, Screen::CharacterSheet);
        assert!(!app.builder.is_edit_mode());

        edit_mode(&mut app);
        app.screen = Screen::CharacterBuilder;
        app.edit_return_to_sheet = false;
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.screen, Screen::CharacterList);
    }

    #[test]
    fn create_mode_stepper_has_no_edit_tag() {
        let mut app = test_app();
        app.builder.step = CharacterCreationStep::Species;
        let backend = TestBackend::new(160, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render(&mut app, f)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(!text.contains("[EDIT]"));
        assert!(!text.contains("🔒"));
    }
}

#[cfg(test)]
mod skill_picker_tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn picker_class_prefers_the_confirmed_class_over_the_list_highlight() {
        // ids: [Wizard=28, Artificer=1]; the highlight sits on index 1.
        assert_eq!(pick_skill_class_index(&[28, 1], Some(28), Some(1)), Some(0));
        assert_eq!(pick_skill_class_index(&[28, 1], None, Some(1)), Some(1));
        assert_eq!(pick_skill_class_index(&[28, 1], Some(99), None), None);
    }

    #[test]
    fn own_slot_pick_is_never_reported_as_taken() {
        let picks = vec!["Investigation".to_string(), "Religion".to_string()];
        let taken = taken_skills_for_slot(&picks, 1);
        assert!(taken.contains("Investigation"));
        assert!(!taken.contains("Religion"));
        let expected: HashSet<String> = ["Investigation".to_string()].into_iter().collect();
        assert_eq!(taken, expected);
    }
}

#[cfg(test)]
mod stepper_tests {
    use super::*;

    #[test]
    fn current_step_stays_readable_on_a_narrow_screen() {
        let steps = ["1. Class", "2. Background", "3. Species", "4. Languages"];
        let full = stepper_labels(&steps, 1, false, 100);
        assert_eq!(
            full,
            ["1. Class✓", "[2. Background]", "3. Species", "4. Languages"]
        );
        let narrow = stepper_labels(&steps, 1, false, 46);
        assert_eq!(narrow, ["1. Class✓", "[2. Background]", "3. Species", "4"]);
        let edit = stepper_labels(&steps, 3, true, 10);
        assert_eq!(edit, ["1✓", "2🔒✓", "3🔒✓", "[4. Languages🔒]"]);
    }
}
