use crate::app::App;
use crate::models::RaceLineage;
use crate::models::app_state::CharacterCreationStep;
use crate::models::compendium::Race;
use crate::utils::clean_5etools_markup;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
};

const WIZARD_CANTRIPS: &[&str] = &[
    "Acid Splash",
    "Chill Touch",
    "Dancing Lights",
    "Fire Bolt",
    "Light",
    "Mage Hand",
    "Mending",
    "Message",
    "Minor Illusion",
    "Poison Spray",
    "Prestidigitation",
    "Ray of Frost",
    "Shocking Grasp",
    "True Strike",
];

/// Focus zones within the Species step.
#[derive(Debug, Clone, Copy, PartialEq)]
enum RaceFocus {
    Search,
    List,
    Info,
}

fn get_focus(app: &App) -> RaceFocus {
    match app.builder.focus_index {
        0 => RaceFocus::Search,
        1 => RaceFocus::List,
        _ => RaceFocus::Info,
    }
}

/// The Info panel is reachable as soon as any race is selected, so the player
/// can read base racial traits, size, speed and lineage details even before
/// picking a lineage or subrace.
fn can_focus_info(app: &App) -> bool {
    app.builder.race_id.is_some()
}

/// Footer help text, derived from the current focus zone and picker state.
fn help_text(app: &App) -> &'static str {
    match get_focus(app) {
        RaceFocus::Search => "[Tab] Focus List  [↓/↑] Navigate  [Enter] Select",
        RaceFocus::List => {
            "[Tab] Switch Panel  [↓/↑] Select Species/Lineage  [Enter] Confirm  [Esc] Back"
        }
        RaceFocus::Info => {
            if app.builder.species_picker_expanded_choice_idx != usize::MAX {
                "[↑/↓] Choose Option  [Enter] Save Choice  [Esc] Cancel"
            } else {
                "[Tab] Switch Panel  [↑/↓] Select Choice  [PgUp/PgDn] Scroll  [Enter] Expand/Next  [Esc] Back to List"
            }
        }
    }
}

fn reset_lineage_choices(app: &mut App) {
    app.builder.lineage_spellcasting_ability = None;
    app.builder.lineage_chosen_cantrip = None;
    app.builder.keen_senses_choice = None;
    app.builder.lineage_choice_index = 0;
    app.builder.species_picker_expanded_choice_idx = usize::MAX;
    app.builder.species_picker_scroll = 0;
    app.builder.lineage_list_state.select(Some(0));
}

/// Detection helper: whether this race needs Keen Senses choice.
fn needs_keen_senses(race: &Race) -> bool {
    fn contains_choice(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(map) => {
                let has_choice = map
                    .get("choose")
                    .and_then(|choice| choice.get("from"))
                    .and_then(|from| from.as_array())
                    .map(|from| {
                        from.iter().any(|entry| {
                            entry.as_str().map_or(false, |name| {
                                matches!(
                                    name.to_ascii_lowercase().as_str(),
                                    "insight" | "perception" | "survival"
                                )
                            })
                        })
                    })
                    .unwrap_or(false);
                has_choice || map.values().any(contains_choice)
            }
            serde_json::Value::Array(values) => values.iter().any(contains_choice),
            _ => false,
        }
    }

    race.skill_proficiencies
        .as_ref()
        .map_or(false, contains_choice)
}

fn is_ability_code(value: &str) -> bool {
    matches!(value.to_ascii_lowercase().as_str(), "int" | "wis" | "cha")
}

/// Detection helper: whether this lineage needs Spellcasting Ability choice.
/// In 2024 rules (XPHB), all Elven lineages (High Elf, Wood Elf, Drow), Gnome lineages,
/// and Tiefling lineages allow choosing INT, WIS, or CHA as the spellcasting ability.
fn needs_spellcasting_ability(lineage: &RaceLineage) -> bool {
    let name = lineage.lineage_name.to_lowercase();
    let ltype = lineage.lineage_type.to_lowercase();
    if ltype.contains("elven")
        || ltype.contains("elf")
        || name.contains("elf")
        || name.contains("tiefling")
        || name.contains("gnome")
    {
        return true;
    }

    if lineage.level_1_benefit.is_some()
        || lineage.level_3_benefit.is_some()
        || lineage.level_5_benefit.is_some()
        || lineage.spell_data.is_some()
    {
        return true;
    }

    fn contains_ability(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::String(text) => is_ability_code(text),
            serde_json::Value::Array(values) => values.iter().any(contains_ability),
            serde_json::Value::Object(values) => values.values().any(contains_ability),
            _ => false,
        }
    }

    lineage
        .ability_data
        .as_ref()
        .map_or(false, contains_ability)
}

/// Recursively search for a `choose` string mentioning the `level=0` + `Wizard` filter.
///
/// The XPHB 2024 format nests the filter at `known.1._[0].choose` (nested array),
/// while the legacy format uses `known.1.choose` (plain string). The recursive
/// search handles both without depending on the exact JSON shape.
fn has_high_elf_wizard_cantrip_choice(spell: &serde_json::Value) -> bool {
    fn find_choose(value: &serde_json::Value) -> Option<String> {
        match value {
            serde_json::Value::Object(map) => {
                if let Some(choose) = map.get("choose").and_then(|v| v.as_str()) {
                    return Some(choose.to_string());
                }
                map.values().find_map(find_choose)
            }
            serde_json::Value::Array(items) => items.iter().find_map(find_choose),
            _ => None,
        }
    }

    let Some(choose) = find_choose(spell) else {
        return false;
    };
    choose.contains("level=0") && choose.contains("Wizard")
}

/// Detection helper: whether this High Elf lineage needs Wizard Cantrip choice.
fn needs_high_elf_cantrip(lineage: &RaceLineage) -> bool {
    let name = lineage.lineage_name.to_lowercase();
    if name.contains("high elf") {
        return true;
    }

    let spell = lineage.spell_data.as_ref();
    spell.map_or(false, has_high_elf_wizard_cantrip_choice)
}

fn current_lineage(app: &App) -> Option<&RaceLineage> {
    app.builder
        .race_lineage_id
        .and_then(|id| app.builder.race_lineages.iter().find(|l| l.id == id))
}

fn current_race(app: &App) -> Option<&Race> {
    app.builder
        .race_id
        .and_then(|id| app.races.iter().find(|r| r.id == id))
}

/// Internal picker modal state for Species step choices
#[derive(Debug, Clone, Copy, PartialEq)]
enum SpeciesSubMode {
    PickSpellcastingAbility,
    PickHighElfCantrip,
    PickKeenSenses,
}

/// Returns the active submodal that needs user input, if any
fn active_submode(app: &App) -> Option<SpeciesSubMode> {
    // Get currently selected lineage (if any)
    let lineage_id = app.builder.race_lineage_id?;
    let lineage = app
        .builder
        .race_lineages
        .iter()
        .find(|l| l.id == lineage_id)?;

    // Get current race (if any)
    let race_id = app.builder.race_id?;
    let race = app.races.iter().find(|r| r.id == race_id)?;

    // Check in priority order: spellcasting ability -> cantrip -> keen senses
    if needs_spellcasting_ability(lineage) && app.builder.lineage_spellcasting_ability.is_none() {
        return Some(SpeciesSubMode::PickSpellcastingAbility);
    }

    if needs_high_elf_cantrip(lineage) && app.builder.lineage_chosen_cantrip.is_none() {
        return Some(SpeciesSubMode::PickHighElfCantrip);
    }

    if needs_keen_senses(race) && app.builder.keen_senses_choice.is_none() {
        return Some(SpeciesSubMode::PickKeenSenses);
    }

    None
}

/// Select a race in the Species step: clears the legacy subrace / XPHB lineage
/// choices and fetches the race's lineage list from the compendium API.
/// No-op when the race is already selected (avoids a fetch per keystroke
/// while searching).
fn select_race(app: &mut App, race_id: i32) {
    app.builder.species_info_scroll = 0;
    app.builder.lineage_choice_index = 0;
    app.builder.species_picker_expanded_choice_idx = usize::MAX;
    app.builder.species_picker_scroll = 0;
    app.builder.focus_index = 0;
    if app.builder.race_id == Some(race_id) {
        return;
    }
    app.builder.race_id = Some(race_id);
    app.builder.subrace_id = None;
    app.builder.lineage_id = None;
    app.builder.race_lineage_id = None;
    reset_lineage_choices(app);
    let rt = app.rt.clone();
    match rt.block_on(app.client.get_race_lineages(race_id)) {
        Ok(lineages) => app.builder.race_lineages = lineages,
        Err(e) => {
            tracing::error!("Failed to fetch lineages for race {race_id}: {e}");
            app.builder.race_lineages = Vec::new();
        }
    }
}

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let outer = Layout::vertical([Constraint::Min(0), Constraint::Length(2)]).split(area);
    let body = Layout::horizontal([Constraint::Percentage(40), Constraint::Percentage(60)])
        .split(outer[0]);

    // ── Left: Search bar + Species/Subrace nested list ──
    let left_layout = Layout::vertical([
        Constraint::Length(3), // Search box
        Constraint::Min(0),    // List
    ])
    .split(body[0]);

    let focus = get_focus(app);
    let search_focused = focus == RaceFocus::Search;
    let list_focused = focus == RaceFocus::List;

    // Search bar
    let search_border_style = if search_focused {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let search_text = if search_focused {
        format!("{}█", app.builder.race_search)
    } else if app.builder.race_search.is_empty() {
        "(type to search...)".to_string()
    } else {
        app.builder.race_search.clone()
    };
    let search_p = Paragraph::new(search_text)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Search Species (Tab) ")
                .border_style(search_border_style),
        )
        .style(if search_focused {
            Style::default().fg(Color::White)
        } else {
            Style::default().fg(Color::Gray)
        });
    frame.render_widget(search_p, left_layout[0]);

    // Filtered race list
    let query = app.builder.race_search.to_lowercase();
    let filtered_races: Vec<crate::models::compendium::Race> = app
        .races
        .iter()
        .filter(|r| query.is_empty() || r.name.to_lowercase().contains(&query))
        .cloned()
        .collect();

    // Clamp list selection to filtered length
    let filtered_len = count_filtered_items(app, &filtered_races);
    let selected_idx = app
        .builder
        .list_state
        .selected()
        .map(|i| i.min(filtered_len.saturating_sub(1)));
    if selected_idx != app.builder.list_state.selected() {
        app.builder.list_state.select(selected_idx);
    }

    let items: Vec<ListItem> = filtered_races
        .iter()
        .flat_map(|race| {
            let is_cur = Some(race.id) == app.builder.race_id;
            let name_style = if is_cur {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };

            let src = crate::models::compendium::source_id_label(race.source_id);
            let race_item = ListItem::new(Line::from(vec![
                Span::styled(race.name.clone(), name_style),
                Span::styled(format!(" [{}]", src), Style::default().fg(Color::DarkGray)),
            ]));

            // If this race is expanded, show subraces underneath
            let sub_items: Vec<ListItem> = if is_cur {
                app.subraces
                    .iter()
                    .filter(|sr| sr.race_id == race.id)
                    .map(|sr| {
                        let is_sel = Some(sr.id) == app.builder.subrace_id;
                        let sub_style = if is_sel {
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::Gray)
                        };
                        ListItem::new(Line::from(vec![
                            Span::styled("  ├─ ", Style::default().fg(Color::DarkGray)),
                            Span::styled(sr.name.clone(), sub_style),
                        ]))
                    })
                    .collect()
            } else {
                Vec::new()
            };

            // XPHB lineages (2024 rules) nested under the selected race
            let lineage_items: Vec<ListItem> = if is_cur {
                app.builder
                    .race_lineages
                    .iter()
                    .map(|l| {
                        let is_sel = Some(l.id) == app.builder.race_lineage_id;
                        let lin_style = if is_sel {
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::LightCyan)
                        };
                        ListItem::new(Line::from(vec![
                            Span::styled("  ├≡ ", Style::default().fg(Color::DarkGray)),
                            Span::styled(l.lineage_name.clone(), lin_style),
                        ]))
                    })
                    .collect()
            } else {
                Vec::new()
            };

            let mut all = vec![race_item];
            all.extend(sub_items);
            all.extend(lineage_items);
            all
        })
        .collect();

    let list_border_style = if list_focused {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Select Species (Tab to focus) ")
                .border_style(list_border_style),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Cyan)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol(">> ");
    frame.render_stateful_widget(list, left_layout[1], &mut app.builder.list_state);

    // ── Right: Info panel ──
    if let Some(race_id) = app.builder.race_id {
        if let Some(race) = app.races.iter().find(|r| r.id == race_id).cloned() {
            // Dynamic right-panel layout based on whether the detail picker is expanded.
            // When the picker is closed, Species Info fills the space down to the traits
            // (no unused 30% dead slot).
            let is_picker_expanded = app.builder.species_picker_expanded_choice_idx != usize::MAX;

            let (info_area, picker_area, traits_area) = if is_picker_expanded {
                let right_chunks = Layout::vertical([
                    Constraint::Percentage(50), // Species Info + Choices
                    Constraint::Percentage(32), // Detail picker inline
                    Constraint::Length(6),      // Racial Traits at the very bottom
                ])
                .split(body[1]);
                (right_chunks[0], Some(right_chunks[1]), right_chunks[2])
            } else {
                let right_chunks = Layout::vertical([
                    Constraint::Min(0),    // Species Info fills the space down to the traits
                    Constraint::Length(6), // Racial Traits at the bottom
                ])
                .split(body[1]);
                (right_chunks[0], None, right_chunks[1])
            };

            let info_border_style = if get_focus(app) == RaceFocus::Info {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::DarkGray)
            };

            let src = crate::models::compendium::source_id_label(race.source_id);
            let mut info_lines = vec![
                Line::from(vec![
                    Span::styled(
                        race.name.clone(),
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!("  [{}]", src), Style::default().fg(Color::DarkGray)),
                ]),
                Line::from(""),
            ];

            if !race.size.is_empty() {
                info_lines.push(Line::from(vec![
                    Span::styled("Size:    ", Style::default().add_modifier(Modifier::BOLD)),
                    Span::raw(race.size.join(", ")),
                ]));
            }

            // Speed: could be integer or object
            let speed_str = match &race.speed {
                serde_json::Value::Number(n) => format!("{} ft.", n),
                serde_json::Value::Object(map) => map
                    .iter()
                    .map(|(k, v)| format!("{}: {} ft.", k, v))
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => String::from("—"),
            };
            info_lines.push(Line::from(vec![
                Span::styled("Speed:   ", Style::default().add_modifier(Modifier::BOLD)),
                Span::raw(speed_str),
            ]));

            // XPHB lineage detail
            if let Some(lineage_id) = app.builder.race_lineage_id {
                if let Some(lin) = app
                    .builder
                    .race_lineages
                    .iter()
                    .find(|l| l.id == lineage_id)
                {
                    info_lines.push(Line::from(""));
                    info_lines.push(Line::from(vec![
                        Span::styled(
                            lin.lineage_name.clone(),
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            format!("  ({})", lin.lineage_type),
                            Style::default().fg(Color::DarkGray),
                        ),
                    ]));
                    if let Some(desc) = &lin.description {
                        let clean_desc = clean_5etools_markup(desc);
                        if !clean_desc.trim().is_empty() {
                            info_lines.push(Line::from(Span::styled(
                                clean_desc,
                                Style::default().fg(Color::Gray),
                            )));
                        }
                    }
                    let spell = lin.spell_data.as_ref();
                    let cantrip = lin.level_1_benefit.as_deref().or_else(|| {
                        spell
                            .and_then(|s| s.get("cantrip"))
                            .and_then(|v| v.as_str())
                    });
                    let l3 = lin.level_3_benefit.as_deref().or_else(|| {
                        spell
                            .and_then(|s| s.get("level_3_spell"))
                            .and_then(|v| v.as_str())
                    });
                    let l5 = lin.level_5_benefit.as_deref().or_else(|| {
                        spell
                            .and_then(|s| s.get("level_5_spell"))
                            .and_then(|v| v.as_str())
                    });
                    let benefit_row = |label: &str, val: Option<&str>| -> Option<Line> {
                        val.map(|v| {
                            let clean_v = clean_5etools_markup(v);
                            Line::from(vec![
                                Span::styled(
                                    format!("{}: ", label),
                                    Style::default().add_modifier(Modifier::BOLD),
                                ),
                                Span::raw(clean_v),
                            ])
                        })
                    };
                    if let Some(l) = benefit_row("Level 1 (Cantrip)", cantrip) {
                        info_lines.push(l);
                    }
                    if let Some(l) = benefit_row("Level 3", l3) {
                        info_lines.push(l);
                    }
                    if let Some(l) = benefit_row("Level 5", l5) {
                        info_lines.push(l);
                    }
                    if let Some(ab) = &lin.ability_data {
                        if let Some(dt) = ab.get("damage_type").and_then(|v| v.as_str()) {
                            info_lines.push(Line::from(vec![
                                Span::styled(
                                    "Damage Type: ",
                                    Style::default().add_modifier(Modifier::BOLD),
                                ),
                                Span::raw(dt.to_string()),
                            ]));
                        }
                    }

                    // NEW: Render pending lineage choices inline
                    let pending = pending_choice_labels(app);
                    if !pending.is_empty() {
                        info_lines.push(Line::from(""));
                        info_lines.push(Line::from(Span::styled(
                            "── Your Lineage Choices ──",
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD),
                        )));
                        for (idx, (label, hint)) in pending.iter().enumerate() {
                            let selected = get_focus(app) == RaceFocus::Info
                                && idx == app.builder.lineage_choice_index;
                            let marker = if selected { "▶ " } else { "  " };
                            let style = if selected {
                                Style::default()
                                    .fg(Color::Yellow)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default().fg(Color::White)
                            };
                            info_lines.push(Line::from(vec![
                                Span::styled(format!("{marker}{label}: "), style),
                                Span::styled(
                                    format!("<{hint}>"),
                                    Style::default().fg(Color::DarkGray),
                                ),
                            ]));
                        }
                        if get_focus(app) == RaceFocus::Info {
                            let expanded =
                                app.builder.species_picker_expanded_choice_idx != usize::MAX;
                            let hint = if expanded {
                                "  Enter confirm   Esc/Tab closes the picker"
                            } else {
                                "  Enter to pick   ↑↓ to switch choice"
                            };
                            info_lines.push(Line::from(Span::styled(
                                hint,
                                Style::default().fg(Color::DarkGray),
                            )));
                        }
                    }

                    if app.builder.lineage_spellcasting_ability.is_some()
                        || app.builder.lineage_chosen_cantrip.is_some()
                        || app.builder.keen_senses_choice.is_some()
                    {
                        info_lines.push(Line::from(""));
                        info_lines.push(Line::from(Span::styled(
                            "── Your Lineage & Trait Choices ──",
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD),
                        )));
                        if let Some(ability) = &app.builder.lineage_spellcasting_ability {
                            info_lines.push(Line::from(vec![
                                Span::styled(
                                    "  • Spellcasting Ability: ",
                                    Style::default()
                                        .fg(Color::White)
                                        .add_modifier(Modifier::BOLD),
                                ),
                                Span::styled(
                                    ability_label(ability),
                                    Style::default()
                                        .fg(Color::Cyan)
                                        .add_modifier(Modifier::BOLD),
                                ),
                            ]));
                        }
                        if let Some(cantrip) = &app.builder.lineage_chosen_cantrip {
                            info_lines.push(Line::from(vec![
                                Span::styled(
                                    "  • Wizard Cantrip: ",
                                    Style::default()
                                        .fg(Color::White)
                                        .add_modifier(Modifier::BOLD),
                                ),
                                Span::styled(
                                    cantrip.clone(),
                                    Style::default()
                                        .fg(Color::Cyan)
                                        .add_modifier(Modifier::BOLD),
                                ),
                            ]));
                        }
                        if let Some(skill) = &app.builder.keen_senses_choice {
                            info_lines.push(Line::from(vec![
                                Span::styled(
                                    "  • Keen Senses Skill: ",
                                    Style::default()
                                        .fg(Color::White)
                                        .add_modifier(Modifier::BOLD),
                                ),
                                Span::styled(
                                    skill_label(skill),
                                    Style::default()
                                        .fg(Color::Cyan)
                                        .add_modifier(Modifier::BOLD),
                                ),
                            ]));
                        }
                    }
                }
            }

            // Subrace detail
            if let Some(subrace_id) = app.builder.subrace_id {
                if let Some(sr) = app.subraces.iter().find(|s| s.id == subrace_id) {
                    info_lines.push(Line::from(""));
                    info_lines.push(Line::from(vec![
                        Span::styled(
                            "Lineage: ",
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(sr.name.clone(), Style::default().fg(Color::Yellow)),
                    ]));
                }
            }

            let info_p = Paragraph::new(info_lines)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" Species Info (PageUp/Down to scroll) ")
                        .border_style(info_border_style),
                )
                .wrap(Wrap { trim: true })
                .scroll((app.builder.species_info_scroll, 0));
            frame.render_widget(info_p, info_area);

            // Inline detail picker below the choices list (only when a
            // choice is expanded).
            if let Some(p_area) = picker_area {
                render_species_detail_picker(app, frame, p_area);
            }

            // Trait tags panel
            let tags: Vec<Line> = race
                .trait_tags
                .iter()
                .map(|t| {
                    Line::from(vec![Span::styled(
                        format!("  • {}", t),
                        Style::default().fg(Color::Gray),
                    )])
                })
                .collect();

            let traits_panel = Paragraph::new(if tags.is_empty() {
                vec![Line::from(Span::styled(
                    "No trait tags listed.",
                    Style::default().fg(Color::DarkGray),
                ))]
            } else {
                tags
            })
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Racial Traits ")
                    .border_style(Style::default().fg(Color::DarkGray)),
            )
            .wrap(Wrap { trim: true });
            frame.render_widget(traits_panel, traits_area);
        }
    } else {
        let placeholder = Paragraph::new("← Select a species to preview traits")
            .style(Style::default().fg(Color::DarkGray))
            .block(Block::default().borders(Borders::ALL));
        frame.render_widget(placeholder, body[1]);
    }

    let help = help_text(app);
    let help_p = Paragraph::new(help).style(Style::default().fg(Color::DarkGray));
    frame.render_widget(help_p, outer[1]);
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    let focus = get_focus(app);

    match key.code {
        KeyCode::Tab => {
            // Collapse the expanded picker before switching focus.
            if app.builder.species_picker_expanded_choice_idx != usize::MAX {
                app.builder.species_picker_expanded_choice_idx = usize::MAX;
                app.builder.species_picker_scroll = 0;
                return;
            }
            let can_info = can_focus_info(app);
            app.builder.focus_index = match (app.builder.focus_index, can_info) {
                (0, _) => 1,
                (1, true) => 2,
                (1, false) => 0,
                (_, _) => 0,
            };
        }
        KeyCode::BackTab => {
            // Collapse the expanded picker before switching focus.
            if app.builder.species_picker_expanded_choice_idx != usize::MAX {
                app.builder.species_picker_expanded_choice_idx = usize::MAX;
                app.builder.species_picker_scroll = 0;
                return;
            }
            let can_info = can_focus_info(app);
            app.builder.focus_index = match (app.builder.focus_index, can_info) {
                (0, true) => 2,
                (0, false) => 1,
                (1, _) => 0,
                (_, _) => 1,
            };
        }
        KeyCode::Esc => {
            // Collapse the expanded picker first.
            if app.builder.species_picker_expanded_choice_idx != usize::MAX {
                app.builder.species_picker_expanded_choice_idx = usize::MAX;
                app.builder.species_picker_scroll = 0;
                app.status_msg.clear();
                return;
            }
            if focus == RaceFocus::Info {
                // Back to the species list.
                app.builder.focus_index = 1;
                app.status_msg.clear();
            } else if focus == RaceFocus::Search && !app.builder.race_search.is_empty() {
                // Clear search and reset list
                app.builder.race_search.clear();
                app.builder.list_state.select(Some(0));
                // Re-select first visible race
                if let Some(first) = app.races.first() {
                    select_race(app, first.id);
                }
            } else if app.builder.race_lineage_id.is_some() {
                app.builder.race_lineage_id = None;
                app.builder.lineage_id = None;
                reset_lineage_choices(app);
                app.builder.focus_index = 1;
            } else if app.builder.subrace_id.is_some() {
                app.builder.subrace_id = None;
            } else {
                app.builder.step = CharacterCreationStep::Background;
                app.builder.list_state.select(Some(0));
                app.builder.race_search.clear();
                app.builder.focus_index = 0;
                app.status_msg.clear();
            }
        }
        KeyCode::Char(c) if focus == RaceFocus::Search => {
            app.builder.race_search.push(c);
            app.builder.list_state.select(Some(0));
            // Auto-select first result
            let query = app.builder.race_search.to_lowercase();
            if let Some(first) = app
                .races
                .iter()
                .find(|r| r.name.to_lowercase().contains(&query))
            {
                select_race(app, first.id);
            } else {
                app.builder.race_id = None;
                app.builder.subrace_id = None;
                app.builder.lineage_id = None;
                app.builder.race_lineage_id = None;
                app.builder.race_lineages = Vec::new();
                reset_lineage_choices(app);
            }
        }
        KeyCode::Backspace if focus == RaceFocus::Search => {
            app.builder.race_search.pop();
            app.builder.list_state.select(Some(0));
            let query = app.builder.race_search.to_lowercase();
            if let Some(first) = app
                .races
                .iter()
                .find(|r| query.is_empty() || r.name.to_lowercase().contains(&query))
            {
                select_race(app, first.id);
            } else {
                app.builder.race_id = None;
                app.builder.subrace_id = None;
                app.builder.lineage_id = None;
                app.builder.race_lineage_id = None;
                app.builder.race_lineages = Vec::new();
                reset_lineage_choices(app);
            }
        }
        KeyCode::PageUp | KeyCode::Char('u') => {
            if app.builder.species_picker_expanded_choice_idx != usize::MAX {
                // The detail picker list overflows: page through its options.
                app.builder.species_picker_scroll =
                    app.builder.species_picker_scroll.saturating_sub(3);
            } else if focus == RaceFocus::List || focus == RaceFocus::Info {
                // Scrolls the Species Info text only (including Elven Lineage Spells).
                app.builder.species_info_scroll = app.builder.species_info_scroll.saturating_sub(3);
            }
        }
        KeyCode::PageDown | KeyCode::Char('d') => {
            if app.builder.species_picker_expanded_choice_idx != usize::MAX {
                // The detail picker list overflows: page through its options.
                app.builder.species_picker_scroll =
                    app.builder.species_picker_scroll.saturating_add(3);
            } else if focus == RaceFocus::List || focus == RaceFocus::Info {
                // Scrolls the Species Info text only (including Elven Lineage Spells).
                app.builder.species_info_scroll = app.builder.species_info_scroll.saturating_add(3);
            }
        }
        KeyCode::Up if focus == RaceFocus::Info => {
            if app.builder.species_picker_expanded_choice_idx != usize::MAX {
                // Navigate the detail picker list.
                let cur = app.builder.lineage_list_state.selected().unwrap_or(0);
                app.builder
                    .lineage_list_state
                    .select(Some(cur.saturating_sub(1)));
            } else if app.builder.lineage_choice_index > 0 {
                // Move to the previous choice.
                app.builder.lineage_choice_index -= 1;
            } else {
                // At the topmost choice (or no choices) → scroll info text up.
                app.builder.species_info_scroll = app.builder.species_info_scroll.saturating_sub(2);
            }
        }
        KeyCode::Down if focus == RaceFocus::Info => {
            if app.builder.species_picker_expanded_choice_idx != usize::MAX {
                // Navigate the detail picker list.
                let Some(mode) = species_picker_expanded_mode(app) else {
                    app.builder.species_picker_expanded_choice_idx = usize::MAX;
                    return;
                };
                let options = picker_options(mode);
                let cur = app.builder.lineage_list_state.selected().unwrap_or(0);
                if cur + 1 < options.len() {
                    app.builder.lineage_list_state.select(Some(cur + 1));
                }
            } else {
                let total = pending_choice_count(app);
                if app.builder.lineage_choice_index + 1 < total {
                    app.builder.lineage_choice_index += 1;
                } else {
                    // At the bottommost choice (or no choices) → scroll info text down.
                    app.builder.species_info_scroll =
                        app.builder.species_info_scroll.saturating_add(2);
                }
            }
        }
        KeyCode::Enter if focus == RaceFocus::Search => {
            // Move into the species list without changing the selection.
            app.builder.focus_index = 1;
        }
        KeyCode::Enter if focus == RaceFocus::Info => {
            // Guard: a lineage must already be selected.
            let has_subraces = app
                .builder
                .race_id
                .map(|id| app.subraces.iter().any(|sr| sr.race_id == id))
                .unwrap_or(false);
            let has_lineages = !app.builder.race_lineages.is_empty();
            if (has_lineages || has_subraces)
                && app.builder.race_lineage_id.is_none()
                && app.builder.subrace_id.is_none()
            {
                app.builder.focus_index = 1; // balik ke List
                app.status_msg = "Please select a Lineage first.".to_string();
                return;
            }

            // Already expanded: save the selection, close the picker.
            if app.builder.species_picker_expanded_choice_idx != usize::MAX {
                let Some(mode) = species_picker_expanded_mode(app) else {
                    app.builder.species_picker_expanded_choice_idx = usize::MAX;
                    app.builder.species_picker_scroll = 0;
                    return;
                };
                let idx = app.builder.lineage_list_state.selected().unwrap_or(0);
                let options = picker_options(mode);
                if idx < options.len() {
                    match mode {
                        SpeciesSubMode::PickSpellcastingAbility => {
                            app.builder.lineage_spellcasting_ability =
                                Some(options[idx].to_string());
                        }
                        SpeciesSubMode::PickHighElfCantrip => {
                            app.builder.lineage_chosen_cantrip = Some(options[idx].to_string());
                        }
                        SpeciesSubMode::PickKeenSenses => {
                            app.builder.keen_senses_choice = Some(options[idx].to_string());
                        }
                    }
                }
                app.status_msg = "Choice saved.".to_string();
                app.builder.species_picker_expanded_choice_idx = usize::MAX;
                app.builder.species_picker_scroll = 0;
                app.builder.lineage_list_state.select(Some(0));
                // The saved choice leaves the pending list, so the entry that was
                // just resolved is now the next pending one. Clamp when the list
                // has shrunk past the current index.
                let remaining = pending_choice_count(app);
                if app.builder.lineage_choice_index >= remaining {
                    app.builder.lineage_choice_index = remaining.saturating_sub(1);
                }
                return;
            }

            // Not expanded yet: open the inline picker or advance to Languages.
            if pending_choice_mode(app).is_none() {
                advance_to_languages(app);
                return;
            }
            app.builder.species_picker_expanded_choice_idx = app.builder.lineage_choice_index;
            app.builder.lineage_list_state.select(Some(0));
            app.builder.species_picker_scroll = 0;
        }
        // Allow arrow keys even when search is focused (quality-of-life)
        KeyCode::Up => {
            let query = app.builder.race_search.to_lowercase();
            let filtered: Vec<crate::models::compendium::Race> = app
                .races
                .iter()
                .filter(|r| query.is_empty() || r.name.to_lowercase().contains(&query))
                .cloned()
                .collect();
            let cur = app.builder.list_state.selected().unwrap_or(0);
            app.builder.list_state.select(Some(cur.saturating_sub(1)));
            update_selection_from_list_filtered(app, &filtered);
        }
        KeyCode::Down => {
            let query = app.builder.race_search.to_lowercase();
            let filtered: Vec<crate::models::compendium::Race> = app
                .races
                .iter()
                .filter(|r| query.is_empty() || r.name.to_lowercase().contains(&query))
                .cloned()
                .collect();
            let total = count_filtered_items(app, &filtered);
            let cur = app.builder.list_state.selected().unwrap_or(0);
            let next = if cur + 1 < total {
                cur + 1
            } else {
                total.saturating_sub(1)
            };
            app.builder.list_state.select(Some(next));
            update_selection_from_list_filtered(app, &filtered);
        }
        // Reached only with `RaceFocus::List`; Search and Info are handled above.
        KeyCode::Enter => {
            if app.builder.race_id.is_none() {
                app.status_msg = "Select a species first.".to_string();
                return;
            }
            {
                let has_subraces = app
                    .builder
                    .race_id
                    .map(|id| app.subraces.iter().any(|sr| sr.race_id == id))
                    .unwrap_or(false);
                let has_lineages = !app.builder.race_lineages.is_empty();
                if (has_lineages || has_subraces)
                    && app.builder.race_lineage_id.is_none()
                    && app.builder.subrace_id.is_none()
                {
                    app.status_msg =
                        "Please select a Lineage (↓ to expand, then ↓ to sub-options).".to_string();
                    return;
                }

                if active_submode(app).is_some() {
                    // Shift focus to the right panel so the user can read the lineage
                    // details and scroll Elven Lineage Spells first.
                    app.builder.focus_index = 2; // RaceFocus::Info
                    app.builder.species_info_scroll = 0;
                    app.builder.lineage_choice_index = 0;
                    // Close the inline picker if it is open.
                    app.builder.species_picker_expanded_choice_idx = usize::MAX;
                    app.builder.species_picker_scroll = 0;
                    app.status_msg = "Select your lineage choices.".to_string();
                    return;
                }

                advance_to_languages(app);
            }
        }
        _ => {}
    }
}

fn count_filtered_items(app: &App, filtered: &[crate::models::compendium::Race]) -> usize {
    filtered.iter().fold(0usize, |acc, race| {
        let (sub_count, lineage_count) = if Some(race.id) == app.builder.race_id {
            (
                app.subraces
                    .iter()
                    .filter(|sr| sr.race_id == race.id)
                    .count(),
                app.builder.race_lineages.len(),
            )
        } else {
            (0, 0)
        };
        acc + 1 + sub_count + lineage_count
    })
}

fn update_selection_from_list_filtered(
    app: &mut App,
    filtered: &[crate::models::compendium::Race],
) {
    let target = app.builder.list_state.selected().unwrap_or(0);
    let mut idx = 0usize;
    for race in filtered {
        if idx == target {
            select_race(app, race.id);
            return;
        }
        idx += 1;

        if Some(race.id) == app.builder.race_id {
            let subraces: Vec<_> = app
                .subraces
                .iter()
                .filter(|sr| sr.race_id == race.id)
                .cloned()
                .collect();
            for sr in &subraces {
                if idx == target {
                    app.builder.subrace_id = Some(sr.id);
                    return;
                }
                idx += 1;
            }
            let lineages: Vec<_> = app.builder.race_lineages.clone();
            for l in &lineages {
                if idx == target {
                    if app.builder.race_lineage_id != Some(l.id) {
                        reset_lineage_choices(app);
                        app.builder.lineage_id = None;
                        app.builder.species_info_scroll = 0;
                    }
                    app.builder.race_lineage_id = Some(l.id);
                    app.builder.lineage_id = Some(l.id);
                    return;
                }
                idx += 1;
            }
        }
    }
}

fn picker_options(mode: SpeciesSubMode) -> Vec<&'static str> {
    match mode {
        SpeciesSubMode::PickSpellcastingAbility => vec!["int", "wis", "cha"],
        SpeciesSubMode::PickHighElfCantrip => WIZARD_CANTRIPS.to_vec(),
        SpeciesSubMode::PickKeenSenses => vec!["insight", "perception", "survival"],
    }
}

fn picker_title(mode: SpeciesSubMode) -> &'static str {
    match mode {
        SpeciesSubMode::PickSpellcastingAbility => " Select Spellcasting Ability ",
        SpeciesSubMode::PickHighElfCantrip => " Select Wizard Cantrip ",
        SpeciesSubMode::PickKeenSenses => " Select Keen Sense ",
    }
}

fn ability_label(ability: &str) -> String {
    match ability.to_ascii_lowercase().as_str() {
        "int" => "Intelligence",
        "wis" => "Wisdom",
        "cha" => "Charisma",
        _ => ability,
    }
    .to_string()
}

fn skill_label(skill: &str) -> String {
    let mut chars = skill.chars();
    let first = chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_default();
    format!("{first}{}", chars.collect::<String>())
}

/// List of lineage choices still pending, in `active_submode` order.
fn pending_choice_labels(app: &App) -> Vec<(&'static str, &'static str)> {
    let Some(lineage) = current_lineage(app) else {
        return Vec::new();
    };
    let Some(race) = current_race(app) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if needs_spellcasting_ability(lineage) && app.builder.lineage_spellcasting_ability.is_none() {
        out.push(("Spellcasting Ability", "Choose INT / WIS / CHA"));
    }
    if needs_high_elf_cantrip(lineage) && app.builder.lineage_chosen_cantrip.is_none() {
        out.push(("Wizard Cantrip", "Choose 1 cantrip"));
    }
    if needs_keen_senses(race) && app.builder.keen_senses_choice.is_none() {
        out.push(("Keen Sense", "Choose Insight / Perception / Survival"));
    }
    out
}

fn pending_choice_count(app: &App) -> usize {
    pending_choice_labels(app).len()
}

/// Advance from the Species step to Languages: save the draft first, then transition.
fn advance_to_languages(app: &mut App) {
    if !app.save_draft() {
        return;
    }
    app.builder.step = CharacterCreationStep::Languages;
    app.builder.list_state.select(Some(0));
    app.builder.race_search.clear();
    app.builder.focus_index = 0;
    app.status_msg.clear();
}

/// All pending lineage choices, in `pending_choice_labels` order.
fn pending_modes(app: &App) -> Vec<SpeciesSubMode> {
    let Some(lineage) = current_lineage(app) else {
        return Vec::new();
    };
    let Some(race) = current_race(app) else {
        return Vec::new();
    };
    let mut modes = Vec::new();
    if needs_spellcasting_ability(lineage) && app.builder.lineage_spellcasting_ability.is_none() {
        modes.push(SpeciesSubMode::PickSpellcastingAbility);
    }
    if needs_high_elf_cantrip(lineage) && app.builder.lineage_chosen_cantrip.is_none() {
        modes.push(SpeciesSubMode::PickHighElfCantrip);
    }
    if needs_keen_senses(race) && app.builder.keen_senses_choice.is_none() {
        modes.push(SpeciesSubMode::PickKeenSenses);
    }
    modes
}

/// The pending mode matching the choice index currently highlighted in the Info panel
/// (same order as `pending_choice_labels`).
fn pending_choice_mode(app: &App) -> Option<SpeciesSubMode> {
    let idx = app.builder.lineage_choice_index;
    pending_modes(app).into_iter().nth(idx)
}

/// Submode for the inline detail picker currently expanded; None if
/// nothing is expanded or the index is no longer valid.
fn species_picker_expanded_mode(app: &App) -> Option<SpeciesSubMode> {
    let idx = app.builder.species_picker_expanded_choice_idx;
    if idx == usize::MAX {
        return None;
    }
    pending_modes(app).into_iter().nth(idx)
}

fn render_species_detail_picker(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(mode) = species_picker_expanded_mode(app) else {
        // Index no longer valid (e.g. choice filled) → close the picker.
        app.builder.species_picker_expanded_choice_idx = usize::MAX;
        app.builder.species_picker_scroll = 0;
        return;
    };

    let options = picker_options(mode);
    if options.is_empty() {
        app.builder.species_picker_expanded_choice_idx = usize::MAX;
        app.builder.species_picker_scroll = 0;
        return;
    }

    // Clamp selection ke jumlah option.
    let selected = app.builder.lineage_list_state.selected().unwrap_or(0);
    if selected >= options.len() {
        app.builder
            .lineage_list_state
            .select(Some(options.len() - 1));
    } else if app.builder.lineage_list_state.selected().is_none() {
        app.builder.lineage_list_state.select(Some(0));
    }

    let items: Vec<ListItem> = options
        .iter()
        .enumerate()
        .map(|(i, opt)| {
            let is_sel = Some(i) == app.builder.lineage_list_state.selected();
            let marker = if is_sel { "▶ " } else { "  " };
            let label = match mode {
                SpeciesSubMode::PickSpellcastingAbility => ability_label(opt),
                SpeciesSubMode::PickHighElfCantrip => opt.to_string(),
                SpeciesSubMode::PickKeenSenses => skill_label(opt),
            };
            ListItem::new(Line::from(Span::styled(
                format!("{marker}{label}"),
                if is_sel {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                },
            )))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(picker_title(mode))
                .border_style(Style::default().fg(Color::Cyan)),
        )
        .highlight_style(Style::default().bg(Color::Cyan).fg(Color::Black));

    frame.render_stateful_widget(list, area, &mut app.builder.lineage_list_state);
}
