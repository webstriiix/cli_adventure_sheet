use crate::app::App;
use crate::models::app_state::CharacterCreationStep;
use crate::models::compendium::source_id_label;
use crate::theme;
use crate::ui::builder::step_class::ALL_SKILLS;
use crate::ui::builder::widgets::{
    LEFT_ACCENT, RIGHT_ACCENT, list_highlight_style_accent, pane_border,
};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BgFocus {
    Name,
    Personality,
    BackgroundSearch,
    BackgroundList,
    BackgroundDetails,
}

fn get_focus(app: &App) -> BgFocus {
    match app.builder.focus_index % 5 {
        0 => BgFocus::Name,
        1 => BgFocus::Personality,
        2 => BgFocus::BackgroundSearch,
        3 => BgFocus::BackgroundList,
        _ => BgFocus::BackgroundDetails,
    }
}

fn normalize_key(key: &str) -> String {
    let s = key.replace('_', " ");
    let mut c = s.chars();
    match c.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
    }
}

fn format_mechanic_list(values: &Option<Vec<Value>>) -> Vec<String> {
    let mut results = Vec::new();
    if let Some(list) = values {
        for val in list {
            match val {
                Value::String(s) => results.push(normalize_key(s)),
                Value::Object(map) => {
                    for (k, v) in map {
                        if v.as_bool().unwrap_or(false) {
                            results.push(normalize_key(k));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    results
}

/// Detects skill name conflicts between the character's existing skills
/// and the skills granted by a background.
///
/// Returns the list of background skill names (in display form) that already
/// exist in `existing_skills`.  Comparison is case-insensitive and tolerant
/// of minor spacing differences so that e.g. `"arcana"` matches `"Arcana"`.
fn detect_skill_conflicts(existing_skills: &[String], bg_skills: &[String]) -> Vec<String> {
    // Helper: normalize for comparison (case-insensitive, space/underscore/hyphen agnostic)
    let normalize_cmp = |s: &str| -> String { s.to_lowercase().replace([' ', '-', '_'], "_") };
    // Helper: find canonical display name from ALL_SKILLS (case-insensitive, hyphen/space tolerant)
    let canonical = |s: &str| -> String {
        let cmp = normalize_cmp(s);
        for &skill in ALL_SKILLS.iter() {
            if normalize_cmp(skill) == cmp {
                return skill.to_string();
            }
        }
        // Fallback: normalize_key for unknown skills
        normalize_key(s)
    };

    let existing_keys: std::collections::HashSet<String> =
        existing_skills.iter().map(|s| normalize_cmp(s)).collect();

    let mut conflicts = Vec::new();
    for bg in bg_skills {
        let key = normalize_cmp(bg);
        if existing_keys.contains(&key)
            && !conflicts.iter().any(|c: &String| normalize_cmp(c) == key)
        {
            conflicts.push(canonical(bg));
        }
    }
    conflicts
}

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let cols =
        Layout::horizontal([Constraint::Percentage(40), Constraint::Percentage(60)]).split(area);

    render_left_panel(app, frame, cols[0]);
    render_right_panel(app, frame, cols[1]);
}

fn render_left_panel(app: &mut App, frame: &mut Frame, area: Rect) {
    let split = Layout::vertical([
        Constraint::Length(15), // Form top
        Constraint::Min(0),     // Search + list bottom
    ])
    .split(area);

    let form = Layout::vertical([
        Constraint::Length(3), // Character Name
        Constraint::Length(5), // Personality
        Constraint::Length(4), // Feat status
    ])
    .margin(1)
    .split(split[0]);

    let focus = get_focus(app);

    // Name field
    let name_focused = focus == BgFocus::Name;
    let name_display = if name_focused {
        app.builder.name.display_with_cursor()
    } else if app.builder.name.is_empty() {
        "✗ Required".to_string()
    } else {
        app.builder.name.value().to_owned()
    };
    let name_p = Paragraph::new(name_display)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Character Name * ")
                .border_style(pane_border(name_focused, LEFT_ACCENT)),
        )
        .style(if name_focused {
            theme::normal_text()
        } else {
            theme::input_inactive()
        });
    frame.render_widget(name_p, form[0]);

    // Personality field
    let per_focused = focus == BgFocus::Personality;
    let per_display = if per_focused {
        app.builder.trait_text.display_with_cursor()
    } else if app.builder.trait_text.is_empty() {
        "(personality trait, ideal, bond or flaw)".to_string()
    } else {
        app.builder.trait_text.value().to_owned()
    };
    let per_p = Paragraph::new(per_display)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Personality ")
                .border_style(pane_border(per_focused, LEFT_ACCENT)),
        )
        .style(if per_focused {
            theme::normal_text()
        } else {
            theme::muted_text()
        })
        .wrap(Wrap { trim: true });
    frame.render_widget(per_p, form[1]);

    // Feat chosen indicator
    let feat_text = if let Some(feat_id) = app.builder.background_feat_id {
        let feat_name = app
            .all_feats
            .iter()
            .find(|f| f.id == feat_id)
            .map(|f| f.name.as_str())
            .unwrap_or("Unknown");
        format!("Origin Feat: {} ✓\nPress 'F' to change", feat_name)
    } else {
        let bg_grants_feat = app
            .builder
            .bg_id
            .and_then(|id| app.backgrounds.iter().find(|b| b.id == id))
            .map(|b| b.grants_bonus_feat)
            .unwrap_or(false);
        if bg_grants_feat {
            "Background grants an Origin Feat!\nPress 'F' to choose it.".to_string()
        } else {
            "No Origin Feat from this background.".to_string()
        }
    };
    let feat_p = Paragraph::new(feat_text)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Origin Feat ")
                .border_style(theme::muted_text()),
        )
        .style(theme::muted_text())
        .wrap(Wrap { trim: true });
    frame.render_widget(feat_p, form[2]);

    // Search + list below form (use split[1])
    let bottom = Layout::vertical([
        Constraint::Length(3), // Search
        Constraint::Min(0),    // List
    ])
    .split(split[1]);

    let focus = get_focus(app);
    let bg_search_focused = focus == BgFocus::BackgroundSearch;
    let bg_list_focused = focus == BgFocus::BackgroundList;

    let query = app.builder.background_search.value().to_lowercase();
    let filtered_ids: Vec<i32> = app
        .backgrounds
        .iter()
        .filter(|bg| query.is_empty() || bg.name.to_lowercase().contains(&query))
        .map(|bg| bg.id)
        .collect();

    // Clamp selection
    let selected_idx = app
        .builder
        .list_state
        .selected()
        .map(|i| i.min(filtered_ids.len().saturating_sub(1)));
    if selected_idx != app.builder.list_state.selected() {
        app.builder.list_state.select(selected_idx);
    }

    // Search bar
    let search_text = if bg_search_focused {
        app.builder.background_search.display_with_cursor()
    } else if app.builder.background_search.is_empty() {
        "(type to search...)".to_string()
    } else {
        app.builder.background_search.value().to_owned()
    };

    let search_p = Paragraph::new(search_text)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Search Background (Tab) ")
                .border_style(pane_border(bg_search_focused, LEFT_ACCENT)),
        )
        .style(if bg_search_focused {
            theme::normal_text()
        } else {
            theme::muted_text()
        });
    frame.render_widget(search_p, bottom[0]);

    // Background list
    let items: Vec<ListItem> = filtered_ids
        .iter()
        .filter_map(|&id| app.backgrounds.iter().find(|b| b.id == id))
        .map(|bg| {
            let source_lbl = source_id_label(bg.source_id);
            let name_with_source = format!("{} ({})", bg.name, source_lbl);
            let mut spans = vec![Span::styled(name_with_source, theme::normal_text())];
            if bg.grants_bonus_feat {
                spans.push(Span::styled(" [+Feat]", theme::warning_text()));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Select Background (Tab to focus) ")
                .border_style(pane_border(bg_list_focused, LEFT_ACCENT)),
        )
        .highlight_style(list_highlight_style_accent(LEFT_ACCENT))
        .highlight_symbol(">> ");
    frame.render_stateful_widget(list, bottom[1], &mut app.builder.list_state);
}

fn render_right_panel(app: &App, frame: &mut Frame, area: Rect) {
    let details_focused = get_focus(app) == BgFocus::BackgroundDetails;

    let outer = Block::default()
        .borders(Borders::ALL)
        .title(" Hero Lore Card ")
        .border_style(pane_border(details_focused, RIGHT_ACCENT));
    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    let bg = app
        .backgrounds
        .iter()
        .find(|b| app.builder.bg_id == Some(b.id));

    if let Some(bg) = bg {
        render_hero_card(app, frame, inner, bg, details_focused);
    } else {
        frame.render_widget(
            Paragraph::new("← Select a background to view details").style(theme::muted_text()),
            inner,
        );
    }
}

fn render_hero_card(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    bg: &crate::models::compendium::Background,
    details_focused: bool,
) {
    let chunks = Layout::vertical([
        Constraint::Length(2), // Title
        Constraint::Length(8), // Lore
        Constraint::Min(0),    // Mechanics
    ])
    .split(area);

    // Title
    let source_lbl = source_id_label(bg.source_id);
    let feat_marker = if bg.grants_bonus_feat { " [+Feat]" } else { "" };
    let title = format!("{} ({}){}", bg.name, source_lbl, feat_marker);
    let title_p = Paragraph::new(title).style(theme::section_title());
    frame.render_widget(title_p, chunks[0]);

    // Lore
    let lore_text = bg
        .fluff_text
        .as_deref()
        .unwrap_or("No background text available.");
    let lore_p = Paragraph::new(lore_text)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Lore ")
                .border_style(pane_border(details_focused, RIGHT_ACCENT)),
        )
        .wrap(Wrap { trim: true })
        .scroll((app.builder.bg_detail_scroll, 0));
    frame.render_widget(lore_p, chunks[1]);

    // Mechanics
    let mechanics_block = Block::default()
        .borders(Borders::ALL)
        .title(" Granted Traits & Proficiencies ")
        .border_style(pane_border(details_focused, RIGHT_ACCENT));
    render_mechanics(
        app,
        frame,
        mechanics_block.inner(chunks[2]),
        bg,
        mechanics_block,
    );
}

fn render_mechanics(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    bg: &crate::models::compendium::Background,
    block: Block,
) {
    // Collect mechanics lines
    let mut lines = Vec::new();

    // Conflict detection (XPHB 2024: fixed background skills may duplicate class/feat skills)
    let bg_skills_raw: Vec<String> = format_mechanic_list(&bg.skill_proficiencies);
    let existing_skills: Vec<String> = app
        .builder
        .skill_choices
        .iter()
        .cloned()
        .chain(app.builder.feat_skill_choices.iter().cloned())
        .collect();
    let conflicts = detect_skill_conflicts(&existing_skills, &bg_skills_raw);
    if !conflicts.is_empty() {
        if app.builder.background_skill_replacements.is_empty() {
            lines.push(format!(
                "[!] Skill Conflict Detected: {} — press F in Details to choose replacement",
                conflicts.join(", ")
            ));
        } else {
            lines.push(format!(
                "✓ Replaces {} with: {}",
                conflicts.join(", "),
                app.builder.background_skill_replacements.join(", ")
            ));
        }
    }

    // Skills
    let skills = format_mechanic_list(&bg.skill_proficiencies);
    if !skills.is_empty() {
        lines.push(format!("✓ Skills: {}", skills.join(", ")));
    }

    // Tools
    let tools = format_mechanic_list(&bg.tool_proficiencies);
    if !tools.is_empty() {
        lines.push(format!("✓ Tools: {}", tools.join(", ")));
    }

    // Origin Feat
    if let Some(feat_id) = bg.granted_feat_id {
        let feat_name = app
            .all_feats
            .iter()
            .find(|f| f.id == feat_id)
            .map(|f| f.name.clone())
            .unwrap_or_else(|| "Unknown Feat".to_string());
        lines.push(format!("+ Origin Feat: {}", feat_name));
    }

    // Ability bonuses
    if let Some(ability_bonuses) = &bg.ability_bonuses {
        let mut ability_desc = String::from("+ Ability: ");
        for (idx, bonus_val) in ability_bonuses.iter().enumerate() {
            if let Value::Object(map) = bonus_val
                && let Some(choose_val) = map.get("choose")
                && let Value::Object(choose_map) = choose_val
                && let Some(weighted_val) = choose_map.get("weighted")
                && let Value::Object(weighted_map) = weighted_val
                && let (Some(from_val), Some(weights_val)) =
                    (weighted_map.get("from"), weighted_map.get("weights"))
                && let (Value::Array(from_arr), Value::Array(weights_arr)) = (from_val, weights_val)
            {
                let from_strs: Vec<String> = from_arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(|s| {
                        s.chars()
                            .next()
                            .unwrap_or('?')
                            .to_uppercase()
                            .collect::<String>()
                            + &s[1..]
                    })
                    .collect();
                let weights_strs: Vec<String> = weights_arr
                    .iter()
                    .filter_map(|v| v.as_i64())
                    .map(|w| format!("+{}", w))
                    .collect();

                if !weights_strs.is_empty() && !from_strs.is_empty() {
                    let weight_desc = weights_strs.first().map(|w| w.as_str()).unwrap_or("+0");
                    ability_desc.push_str(&format!(
                        "{} one of [{}]",
                        weight_desc,
                        from_strs.join("/")
                    ));
                    if idx + 1 < ability_bonuses.len() {
                        ability_desc.push_str(" / ");
                    }
                }
            }
        }
        if ability_desc != "+ Ability: " {
            lines.push(ability_desc);
        }
    }

    let content = lines.join("\n");
    let p = Paragraph::new(content)
        .block(block)
        .wrap(Wrap { trim: true });
    frame.render_widget(p, area);
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    let focus = get_focus(app);

    match key.code {
        KeyCode::Esc => {
            if focus == BgFocus::BackgroundSearch && !app.builder.background_search.is_empty() {
                app.builder.background_search.clear();
                app.builder.list_state.select(Some(0));
                let query = app.builder.background_search.value().to_lowercase();
                let first_id = app
                    .backgrounds
                    .iter()
                    .find(|bg| query.is_empty() || bg.name.to_lowercase().contains(&query))
                    .map(|b| b.id);
                app.builder.bg_id = first_id;
            } else {
                app.builder.step = CharacterCreationStep::Class;
                let saved_class_id = app.builder.class_id;
                let restore_idx =
                    saved_class_id.and_then(|id| app.classes.iter().position(|c| c.id == id));
                app.builder
                    .list_state
                    .select(Some(restore_idx.unwrap_or(0)));
                crate::ui::builder::step_class::load_class_detail_for_current(app);
                app.builder.focus_index = 0;
                app.status_msg.clear();
            }
        }
        KeyCode::Tab => {
            app.builder.focus_index = (app.builder.focus_index + 1) % 5;
        }
        KeyCode::BackTab => {
            if app.builder.focus_index == 0 {
                app.builder.focus_index = 4;
            } else {
                app.builder.focus_index -= 1;
            }
        }
        KeyCode::Char('f') | KeyCode::Char('F') => {
            let bg_grants_feat = app
                .builder
                .bg_id
                .and_then(|id| app.backgrounds.iter().find(|b| b.id == id))
                .map(|b| b.grants_bonus_feat)
                .unwrap_or(false);
            if bg_grants_feat {
                app.builder.show_feat_modal = true;
                app.builder.feat_list_state.select(Some(0));
                app.builder.feat_picker_search.clear();
            } else {
                app.status_msg =
                    "Select a background that grants an Origin Feat first.".to_string();
            }
        }
        KeyCode::Enter => match focus {
            BgFocus::Name => {
                app.builder.focus_index = 1;
            }
            BgFocus::Personality => {
                app.builder.focus_index = 2;
            }
            BgFocus::BackgroundSearch => {
                app.builder.focus_index = 3;
            }
            BgFocus::BackgroundList => {
                if app.builder.name.value().trim().is_empty() {
                    app.status_msg = "Character Name is required!".to_string();
                    app.builder.focus_index = 0;
                    return;
                }

                let bg_grants_feat = app
                    .builder
                    .bg_id
                    .and_then(|id| app.backgrounds.iter().find(|b| b.id == id))
                    .map(|b| b.grants_bonus_feat)
                    .unwrap_or(false);
                if bg_grants_feat && app.builder.background_feat_id.is_none() {
                    app.status_msg =
                        "This background grants an Origin Feat — press 'F' to choose it!"
                            .to_string();
                    app.builder.show_feat_modal = true;
                    app.builder.feat_list_state.select(Some(0));
                    return;
                }

                if !app.save_draft() {
                    return;
                }
                app.builder.step = CharacterCreationStep::Species;
                app.builder.list_state.select(Some(0));
                app.builder.focus_index = 0;
                app.status_msg.clear();
            }
            BgFocus::BackgroundDetails => {}
        },
        KeyCode::Char(c) => match focus {
            BgFocus::Name => {
                app.builder.name.insert(c);
            }
            BgFocus::Personality => {
                app.builder.trait_text.insert(c);
            }
            BgFocus::BackgroundSearch => {
                app.builder.background_search.insert(c);
                app.builder.list_state.select(Some(0));
                let query = app.builder.background_search.value().to_lowercase();
                let first_id = app
                    .backgrounds
                    .iter()
                    .find(|bg| query.is_empty() || bg.name.to_lowercase().contains(&query))
                    .map(|b| b.id);
                app.builder.bg_id = first_id;
            }
            BgFocus::BackgroundList => {
                if c == 'j' || c == 'k' {
                    let query = app.builder.background_search.value().to_lowercase();
                    let filtered_ids: Vec<i32> = app
                        .backgrounds
                        .iter()
                        .filter(|bg| query.is_empty() || bg.name.to_lowercase().contains(&query))
                        .map(|bg| bg.id)
                        .collect();
                    let len = filtered_ids.len();
                    if len > 0 {
                        if c == 'j' {
                            let i = app
                                .builder
                                .list_state
                                .selected()
                                .map(|i| if i + 1 < len { i + 1 } else { 0 })
                                .unwrap_or(0);
                            app.builder.list_state.select(Some(i));
                            if let Some(&id) = filtered_ids.get(i) {
                                app.builder.bg_id = Some(id);
                                app.builder.bg_detail_scroll = 0;
                            }
                        } else if c == 'k' {
                            let i = app
                                .builder
                                .list_state
                                .selected()
                                .map(|i| if i > 0 { i - 1 } else { len - 1 })
                                .unwrap_or(0);
                            app.builder.list_state.select(Some(i));
                            if let Some(&id) = filtered_ids.get(i) {
                                app.builder.bg_id = Some(id);
                                app.builder.bg_detail_scroll = 0;
                            }
                        }
                    }
                }
            }
            BgFocus::BackgroundDetails => {
                if c == 'j' {
                    app.builder.bg_detail_scroll += 1;
                } else if c == 'k' {
                    app.builder.bg_detail_scroll = app.builder.bg_detail_scroll.saturating_sub(1);
                }
            }
        },
        KeyCode::Up => {
            if focus == BgFocus::BackgroundList {
                let query = app.builder.background_search.value().to_lowercase();
                let filtered_ids: Vec<i32> = app
                    .backgrounds
                    .iter()
                    .filter(|bg| query.is_empty() || bg.name.to_lowercase().contains(&query))
                    .map(|bg| bg.id)
                    .collect();
                let len = filtered_ids.len();
                if len > 0 {
                    let i = app
                        .builder
                        .list_state
                        .selected()
                        .map(|i| if i > 0 { i - 1 } else { len - 1 })
                        .unwrap_or(0);
                    app.builder.list_state.select(Some(i));
                    if let Some(&id) = filtered_ids.get(i) {
                        app.builder.bg_id = Some(id);
                        app.builder.bg_detail_scroll = 0;
                    }
                }
            } else if focus == BgFocus::BackgroundDetails {
                app.builder.bg_detail_scroll = app.builder.bg_detail_scroll.saturating_sub(1);
            }
        }
        KeyCode::Down => {
            if focus == BgFocus::BackgroundList {
                let query = app.builder.background_search.value().to_lowercase();
                let filtered_ids: Vec<i32> = app
                    .backgrounds
                    .iter()
                    .filter(|bg| query.is_empty() || bg.name.to_lowercase().contains(&query))
                    .map(|bg| bg.id)
                    .collect();
                let len = filtered_ids.len();
                if len > 0 {
                    let i = app
                        .builder
                        .list_state
                        .selected()
                        .map(|i| if i + 1 < len { i + 1 } else { 0 })
                        .unwrap_or(0);
                    app.builder.list_state.select(Some(i));
                    if let Some(&id) = filtered_ids.get(i) {
                        app.builder.bg_id = Some(id);
                        app.builder.bg_detail_scroll = 0;
                    }
                }
            } else if focus == BgFocus::BackgroundDetails {
                app.builder.bg_detail_scroll += 1;
            }
        }
        KeyCode::Backspace => match focus {
            BgFocus::Name => {
                app.builder.name.delete_before();
            }
            BgFocus::Personality => {
                app.builder.trait_text.delete_before();
            }
            BgFocus::BackgroundSearch => {
                app.builder.background_search.delete_before();
                app.builder.list_state.select(Some(0));
                let query = app.builder.background_search.value().to_lowercase();
                let first_id = app
                    .backgrounds
                    .iter()
                    .find(|bg| query.is_empty() || bg.name.to_lowercase().contains(&query))
                    .map(|b| b.id);
                app.builder.bg_id = first_id;
            }
            _ => {}
        },
        KeyCode::Delete => match focus {
            BgFocus::Name => {
                app.builder.name.delete_at();
            }
            BgFocus::Personality => {
                app.builder.trait_text.delete_at();
            }
            BgFocus::BackgroundSearch => {
                app.builder.background_search.delete_at();
                app.builder.list_state.select(Some(0));
                let query = app.builder.background_search.value().to_lowercase();
                let first_id = app
                    .backgrounds
                    .iter()
                    .find(|bg| query.is_empty() || bg.name.to_lowercase().contains(&query))
                    .map(|b| b.id);
                app.builder.bg_id = first_id;
            }
            _ => {}
        },
        KeyCode::Left => match focus {
            BgFocus::Name => {
                app.builder.name.move_left();
            }
            BgFocus::Personality => {
                app.builder.trait_text.move_left();
            }
            BgFocus::BackgroundSearch => {
                app.builder.background_search.move_left();
            }
            _ => {}
        },
        KeyCode::Right => match focus {
            BgFocus::Name => {
                app.builder.name.move_right();
            }
            BgFocus::Personality => {
                app.builder.trait_text.move_right();
            }
            BgFocus::BackgroundSearch => {
                app.builder.background_search.move_right();
            }
            _ => {}
        },
        _ => {}
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_skill_conflicts_none() {
        let existing = vec!["Arcana".to_string(), "Athletics".to_string()];
        let bg = vec!["History".to_string(), "Stealth".to_string()];
        let conflicts = detect_skill_conflicts(&existing, &bg);
        assert!(
            conflicts.is_empty(),
            "expected no conflicts, got {:?}",
            conflicts
        );
    }

    #[test]
    fn test_detect_skill_conflicts_case_insensitive() {
        let existing = vec!["arcana".to_string()];
        let bg = vec!["Arcana".to_string()];
        let conflicts = detect_skill_conflicts(&existing, &bg);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0], "Arcana");
    }

    #[test]
    fn test_detect_skill_conflicts_multi_word_name() {
        let existing = vec!["Sleight of Hand".to_string()];
        let bg = vec!["sleight-of-hand".to_string()];
        let conflicts = detect_skill_conflicts(&existing, &bg);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0], "Sleight of Hand");
    }

    #[test]
    fn test_detect_skill_conflicts_two_at_once() {
        let existing = vec!["Arcana".to_string(), "History".to_string()];
        let bg = vec!["Arcana".to_string(), "History".to_string()];
        let conflicts = detect_skill_conflicts(&existing, &bg);
        assert_eq!(conflicts.len(), 2);
    }

    #[test]
    fn test_detect_skill_conflicts_ignores_repeats() {
        let existing = vec!["Arcana".to_string()];
        let bg = vec!["Arcana".to_string(), "Arcana".to_string()];
        let conflicts = detect_skill_conflicts(&existing, &bg);
        assert_eq!(conflicts.len(), 1);
    }
}
