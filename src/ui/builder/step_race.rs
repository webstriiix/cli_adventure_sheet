use super::widgets::{
    list_highlight_style, render_builder_search_bar, render_detail_container,
    render_list_container, split_builder_layout,
};
use crate::app::App;
use crate::app::creature_size::race_sizes;
use crate::models::RaceLineage;
use crate::models::app_state::CharacterCreationStep;
use crate::models::compendium::Race;
use crate::theme;
use crate::utils::clean_5etools_markup;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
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
    app.clear_species_choices();
}

/// Detection helper: whether this race needs Keen Senses choice.
fn needs_keen_senses(race: &Race) -> bool {
    // Generic parser: any blob with a required pick (count > 0) needs the
    // player to choose. Fixed-only grants do not.
    parse_race_skill_proficiencies(&race.skill_proficiencies).needs_pick()
}

/// One skill choice offered by a race's `skill_proficiencies` blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaceSkillChoice {
    /// How many skills to pick (0 = fixed grant, no pick).
    pub count: usize,
    /// Allowed skills; empty means "any of the 18 standard skills".
    pub from: Vec<String>,
    /// Fixed granted skills (no choice involved).
    pub fixed: Vec<String>,
}

impl RaceSkillChoice {
    /// True when this blob requires the player to make a pick.
    pub fn needs_pick(&self) -> bool {
        self.count > 0
    }
}

/// Parse `race.skill_proficiencies` into a structured choice.
///
/// Known backend shapes (from `GET /races` responses):
/// - `{"any": N}`                          → pick N from all 18 skills
/// - `{"choose": {"from": [...], "count"?: N}}` → pick N (default 1) from list
/// - `{"insight": true, ...}`              → fixed flags, no pick
/// - an array of the above objects         → merged
///
/// Unknown shapes degrade to "no automatic skills" (`count: 0`,
/// `from: []`, `fixed: []`) — never a panic.
pub fn parse_race_skill_proficiencies(v: &Option<serde_json::Value>) -> RaceSkillChoice {
    let Some(v) = v else {
        return RaceSkillChoice {
            count: 0,
            from: Vec::new(),
            fixed: Vec::new(),
        };
    };
    parse_race_skill_value(v)
}

fn parse_race_skill_value(v: &serde_json::Value) -> RaceSkillChoice {
    match v {
        serde_json::Value::Array(items) => {
            let mut merged = RaceSkillChoice {
                count: 0,
                from: Vec::new(),
                fixed: Vec::new(),
            };
            for it in items {
                let part = parse_race_skill_value(it);
                merged.count += part.count;
                merged.from.extend(part.from);
                merged.fixed.extend(part.fixed);
            }
            merged
        }
        serde_json::Value::Object(map) => {
            let mut out = RaceSkillChoice {
                count: 0,
                from: Vec::new(),
                fixed: Vec::new(),
            };
            // `{"any": N}` → pick N from all skills
            if let Some(n) = map.get("any").and_then(|x| x.as_u64()) {
                out.count += n as usize;
                return out; // "any" is exclusive of other keys in known data
            }
            // `{"choose": {...}}` → count + from list
            if let Some(serde_json::Value::Object(cm)) = map.get("choose") {
                let count = cm.get("count").and_then(|x| x.as_u64()).unwrap_or(1) as usize;
                let from: Vec<String> = cm
                    .get("from")
                    .and_then(|x| x.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|e| e.as_str())
                            .map(skill_label)
                            .collect()
                    })
                    .unwrap_or_default();
                out.count += count;
                out.from = from;
                // Non-object `choose` — unknown shape; degrades (count/from stay 0/[]).
            }
            // Fixed boolean flags, e.g. `{"insight": true}`
            for (k, val) in map {
                if k == "choose" || k == "any" {
                    continue;
                }
                if val.as_bool() == Some(true) {
                    out.fixed.push(skill_label(k));
                }
            }
            out
        }
        _ => RaceSkillChoice {
            count: 0,
            from: Vec::new(),
            fixed: Vec::new(),
        },
    }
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

    lineage.ability_data.as_ref().is_some_and(contains_ability)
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
    spell.is_some_and(has_high_elf_wizard_cantrip_choice)
}

fn current_lineage(app: &App) -> Option<&RaceLineage> {
    app.builder
        .race_lineage_id
        .and_then(|id| app.builder.race_lineages.iter().find(|l| l.id == id))
}

/// Species rows visible in the left list: the XPHB-only toggle AND the search
/// query. Every selection path (render, typing, arrows) must use this so the
/// highlighted row is the race that gets selected.
fn visible_races(app: &App) -> Vec<Race> {
    let query = app.builder.race_picker.search.value().to_lowercase();
    let xphb_only = {
        let slugs_available = app.races.iter().any(|r| !r.source_slug.is_empty());
        slugs_available && app.builder.xphb_filter_on
    };
    app.races
        .iter()
        .filter(|r| {
            let slug_ok = !xphb_only || r.source_slug.eq_ignore_ascii_case("XPHB");
            let name_ok = query.is_empty() || r.name.to_lowercase().contains(&query);
            slug_ok && name_ok
        })
        .cloned()
        .collect()
}

fn current_race(app: &App) -> Option<&Race> {
    app.builder
        .race_id
        .and_then(|id| app.races.iter().find(|r| r.id == id))
}

/// Internal picker modal state for Species step choices
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(clippy::enum_variant_names)]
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
    // Reset the lineage picker whenever the species changes.
    app.builder.lineage_picker.reset();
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
    let layout = split_builder_layout(outer[0], 40);
    let body_left = layout.left_list;
    let body_right = layout.right_pane;

    let focus = get_focus(app);
    let search_focused = focus == RaceFocus::Search;
    let list_focused = focus == RaceFocus::List;

    // Search bar
    render_builder_search_bar(
        frame,
        layout.left_search,
        app.builder.race_picker.search.value(),
        search_focused,
        "Search Species (Tab)",
        "(type to search…)",
    );

    // Filtered race list (shared Picker state drives filtering + clamping).
    // Phase 2b: the `x` XPHB-only toggle also applies here; inert without
    // slug data. The API's source_slug is authoritative.
    let filtered_races: Vec<crate::models::compendium::Race> = visible_races(app);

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
                theme::section_title()
            } else {
                theme::normal_text()
            };

            let src = race.source_slug.as_str();
            let race_item = ListItem::new(Line::from(vec![
                Span::styled(race.name.clone(), name_style),
                Span::styled(format!(" [{}]", src), theme::muted_text()),
            ]));

            // If this race is expanded, show subraces underneath.
            // The lineage picker's search filters the nested sub-rows
            // (second Picker — species list and lineage list share the tree,
            // but have separate search states).
            let lin_query = app.builder.lineage_picker.search.value().to_lowercase();
            let sub_matches =
                |name: &str| lin_query.is_empty() || name.to_lowercase().contains(&lin_query);
            let sub_items: Vec<ListItem> = if is_cur {
                app.subraces
                    .iter()
                    .filter(|sr| sr.race_id == race.id && sub_matches(&sr.name))
                    .map(|sr| {
                        let is_sel = Some(sr.id) == app.builder.subrace_id;
                        let sub_style = if is_sel {
                            theme::warning_text().add_modifier(Modifier::BOLD)
                        } else {
                            theme::input_inactive()
                        };
                        ListItem::new(Line::from(vec![
                            Span::styled("  ├─ ", theme::muted_text()),
                            Span::styled(sr.name.clone(), sub_style),
                        ]))
                    })
                    .collect()
            } else {
                Vec::new()
            };

            // XPHB lineages (2024 rules) nested under the selected race,
            // also filtered by the lineage picker search.
            let lineage_items: Vec<ListItem> = if is_cur {
                app.builder
                    .race_lineages
                    .iter()
                    .filter(|l| sub_matches(&l.lineage_name))
                    .map(|l| {
                        let is_sel = Some(l.id) == app.builder.race_lineage_id;
                        let lin_style = if is_sel {
                            theme::section_title()
                        } else {
                            Style::default().fg(theme::FOCUS_COLOR)
                        };
                        ListItem::new(Line::from(vec![
                            Span::styled("  ├≡ ", theme::muted_text()),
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

    let list = List::new(items)
        .block(render_list_container(
            "Select Species (Tab to focus)",
            list_focused,
        ))
        .highlight_style(list_highlight_style())
        .highlight_symbol(">> ");
    frame.render_stateful_widget(list, body_left, &mut app.builder.list_state);

    // ── Right: Info panel ──
    if let Some(race_id) = app.builder.race_id {
        // Resolve through the same visible mapping the list uses, so the
        // header matches the highlighted row even when the stored race_id is
        // hidden by the XPHB filter (fall back to the highlighted row).
        let shown = filtered_races
            .iter()
            .find(|r| r.id == race_id)
            .or_else(|| filtered_races.get(selected_idx.unwrap_or(0)))
            .cloned();
        if let Some(race) = shown {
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
                .split(body_right);
                (right_chunks[0], Some(right_chunks[1]), right_chunks[2])
            } else {
                let right_chunks = Layout::vertical([
                    Constraint::Min(0),    // Species Info fills the space down to the traits
                    Constraint::Length(6), // Racial Traits at the bottom
                ])
                .split(body_right);
                (right_chunks[0], None, right_chunks[1])
            };

            let info_focused = get_focus(app) == RaceFocus::Info;

            let src = race.source_slug.as_str();
            let mut info_lines = vec![
                Line::from(vec![
                    Span::styled(
                        race.name.clone(),
                        theme::warning_text().add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!("  [{}]", src), theme::muted_text()),
                ]),
                Line::from(""),
            ];
            let choices = app.species_choices();
            let choices_open = choices.iter().any(|c| !c.is_complete());

            let sizes = race_sizes(&race);
            if !sizes.is_empty() {
                info_lines.push(Line::from(vec![
                    Span::styled("Size:    ", Style::default().add_modifier(Modifier::BOLD)),
                    Span::raw(sizes.join(" or ")),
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
            if let Some(lineage_id) = app.builder.race_lineage_id
                && let Some(lin) = app
                    .builder
                    .race_lineages
                    .iter()
                    .find(|l| l.id == lineage_id)
            {
                info_lines.push(Line::from(""));
                info_lines.push(Line::from(vec![
                    Span::styled(lin.lineage_name.clone(), theme::section_title()),
                    Span::styled(format!("  ({})", lin.lineage_type), theme::muted_text()),
                ]));
                if let Some(desc) = &lin.description {
                    let clean_desc = clean_5etools_markup(desc);
                    if !clean_desc.trim().is_empty() {
                        info_lines.push(Line::from(Span::styled(
                            clean_desc,
                            theme::input_inactive(),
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
                if let Some(ab) = &lin.ability_data
                    && let Some(dt) = ab.get("damage_type").and_then(|v| v.as_str())
                {
                    info_lines.push(Line::from(vec![
                        Span::styled(
                            "Damage Type: ",
                            Style::default().add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(dt.to_string()),
                    ]));
                }

                // NEW: Render pending lineage choices inline
                let pending = pending_choice_labels(app);
                if !pending.is_empty() {
                    info_lines.push(Line::from(""));
                    info_lines.push(Line::from(Span::styled(
                        "── Your Lineage Choices ──",
                        theme::section_title(),
                    )));
                    for (idx, (label, hint)) in pending.iter().enumerate() {
                        // The species' own choices, below, come first.
                        let selected = get_focus(app) == RaceFocus::Info
                            && !choices_open
                            && idx == app.builder.lineage_choice_index;
                        let marker = if selected { "▶ " } else { "  " };
                        let style = if selected {
                            theme::warning_text().add_modifier(Modifier::BOLD)
                        } else {
                            theme::normal_text()
                        };
                        info_lines.push(Line::from(vec![
                            Span::styled(format!("{marker}{label}: "), style),
                            Span::styled(format!("<{hint}>"), theme::muted_text()),
                        ]));
                    }
                    if get_focus(app) == RaceFocus::Info {
                        let expanded = app.builder.species_picker_expanded_choice_idx != usize::MAX;
                        let hint = if expanded {
                            "  Enter confirm   Esc/Tab closes the picker"
                        } else {
                            "  Enter to pick   ↑↓ to switch choice"
                        };
                        info_lines.push(Line::from(Span::styled(hint, theme::muted_text())));
                    }
                }

                if app.builder.lineage_spellcasting_ability.is_some()
                    || app.builder.lineage_chosen_cantrip.is_some()
                    || app.builder.keen_senses_choice.is_some()
                {
                    info_lines.push(Line::from(""));
                    info_lines.push(Line::from(Span::styled(
                        "── Your Lineage & Trait Choices ──",
                        theme::warning_text().add_modifier(Modifier::BOLD),
                    )));
                    if let Some(ability) = &app.builder.lineage_spellcasting_ability {
                        info_lines.push(Line::from(vec![
                            Span::styled(
                                "  • Spellcasting Ability: ",
                                Style::default()
                                    .fg(theme::NORMAL_TEXT_COLOR)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(ability_label(ability), theme::section_title()),
                        ]));
                    }
                    if let Some(cantrip) = &app.builder.lineage_chosen_cantrip {
                        info_lines.push(Line::from(vec![
                            Span::styled(
                                "  • Wizard Cantrip: ",
                                Style::default()
                                    .fg(theme::NORMAL_TEXT_COLOR)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(cantrip.clone(), theme::section_title()),
                        ]));
                    }
                    if let Some(skill) = &app.builder.keen_senses_choice {
                        info_lines.push(Line::from(vec![
                            Span::styled(
                                "  • Keen Senses Skill: ",
                                Style::default()
                                    .fg(theme::NORMAL_TEXT_COLOR)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(skill_label(skill), theme::section_title()),
                        ]));
                    }
                }
            }

            // Choices of the species itself (Human: skill, feat and size).
            let lineage_open = !choices_open && pending_choice_count(app) > 0;
            if Some(race.id) == app.builder.race_id && !choices.is_empty() {
                info_lines.push(Line::from(""));
                info_lines.push(Line::from(Span::styled(
                    "── Your Species Choices ──",
                    theme::section_title(),
                )));
                for (idx, choice) in choices.iter().enumerate() {
                    let selected =
                        info_focused && !lineage_open && idx == app.builder.lineage_choice_index;
                    let marker = if selected { "▶ " } else { "  " };
                    let style = if selected {
                        theme::warning_text().add_modifier(Modifier::BOLD)
                    } else {
                        theme::normal_text()
                    };
                    let value = if choice.is_complete() {
                        Span::styled(choice.picks.join(", "), theme::success_text())
                    } else {
                        Span::styled(format!("<Choose {}>", choice.count), theme::muted_text())
                    };
                    info_lines.push(Line::from(vec![
                        Span::styled(format!("{marker}{}: ", choice.label), style),
                        value,
                    ]));
                }
                if info_focused && !lineage_open {
                    let hint = if !choices_open {
                        "  Enter to continue   ↑↓ and Space to change a choice"
                    } else {
                        "  Enter to pick   ↑↓ to switch choice"
                    };
                    info_lines.push(Line::from(Span::styled(hint, theme::muted_text())));
                }
            }

            // Subrace detail
            if let Some(subrace_id) = app.builder.subrace_id
                && let Some(sr) = app.subraces.iter().find(|s| s.id == subrace_id)
            {
                info_lines.push(Line::from(""));
                info_lines.push(Line::from(vec![
                    Span::styled("Lineage: ", theme::section_title()),
                    Span::styled(sr.name.clone(), theme::warning_text()),
                ]));
            }

            let info_p = Paragraph::new(info_lines)
                .block(render_detail_container(
                    "Species Info (PageUp/Down to scroll)",
                    None,
                    info_focused,
                ))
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
                        theme::input_inactive(),
                    )])
                })
                .collect();

            let traits_panel = Paragraph::new(if tags.is_empty() {
                vec![Line::from(Span::styled(
                    "No trait tags listed.",
                    theme::muted_text(),
                ))]
            } else {
                tags
            })
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Racial Traits ")
                    .border_style(theme::muted_text()),
            )
            .wrap(Wrap { trim: true });
            frame.render_widget(traits_panel, traits_area);
        }
    } else {
        let placeholder = Paragraph::new("← Select a species to preview traits")
            .style(theme::muted_text())
            .block(Block::default().borders(Borders::ALL));
        frame.render_widget(placeholder, body_right);
    }

    let help = help_text(app);
    let help_p = Paragraph::new(help).style(theme::muted_text());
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
            } else if focus == RaceFocus::Search && !app.builder.race_picker.search.is_empty() {
                // Clear search and reset list
                app.builder.race_picker.search.clear();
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
                app.builder.race_picker.search.clear();
                app.builder.focus_index = 0;
                app.status_msg.clear();
            }
        }
        // Phase 2b: `x` toggles the XPHB-only filter — but only when the
        // search box is NOT focused, so typing `x` into search inserts it.
        KeyCode::Char('x') | KeyCode::Char('X') if focus != RaceFocus::Search => {
            let slugs_available = app.races.iter().any(|r| !r.source_slug.is_empty());
            if slugs_available {
                app.builder.xphb_filter_on = !app.builder.xphb_filter_on;
                app.builder.list_state.select(Some(0));
                app.status_msg = if app.builder.xphb_filter_on {
                    "XPHB-only filter: ON".to_string()
                } else {
                    "XPHB-only filter: OFF".to_string()
                };
            } else {
                // No slug data: fall through to the normal Char handler so
                // `x` is inserted into the search box as usual.
                app.builder.race_picker.search.insert('x');
                app.builder.list_state.select(Some(0));
            }
        }
        KeyCode::Char(c) if focus == RaceFocus::Search => {
            app.builder.race_picker.search.insert(c);
            app.builder.list_state.select(Some(0));
            // Auto-select first visible result (same filter as the list).
            if let Some(first) = visible_races(app).first() {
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
            app.builder.race_picker.search.delete_before();
            app.builder.list_state.select(Some(0));
            if let Some(first) = visible_races(app).first() {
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
                let total = pending_choice_count(app).max(app.species_choices().len());
                if app.builder.lineage_choice_index + 1 < total {
                    app.builder.lineage_choice_index += 1;
                } else {
                    // At the bottommost choice (or no choices) → scroll info text down.
                    app.builder.species_info_scroll =
                        app.builder.species_info_scroll.saturating_add(2);
                }
            }
        }
        KeyCode::Char(' ') if focus == RaceFocus::Info => {
            let idx = app.builder.lineage_choice_index;
            if let Some(choice) = app.species_choices().into_iter().nth(idx) {
                app.open_species_picker(choice);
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

            // The species' own choices: open the highlighted one, or go on once
            // all of them are made.
            let choices = app.species_choices();
            if choices.iter().any(|c| !c.is_complete()) {
                let highlighted = choices.get(app.builder.lineage_choice_index);
                let open = highlighted
                    .filter(|c| !c.is_complete())
                    .or_else(|| choices.iter().find(|c| !c.is_complete()));
                if let Some(choice) = open.cloned() {
                    app.open_species_picker(choice);
                }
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
                // Never advance while a lineage choice is still pending; point the
                // cursor at the first one and say which choice is missing.
                if let Some((label, _)) = pending_choice_labels(app).first().copied() {
                    app.builder.lineage_choice_index = 0;
                    app.status_msg = format!("Choose {label} before continuing.");
                    return;
                }
                advance_to_languages(app);
                return;
            }
            app.builder.species_picker_expanded_choice_idx = app.builder.lineage_choice_index;
            app.builder.lineage_list_state.select(Some(0));
            app.builder.species_picker_scroll = 0;
        }
        // Allow arrow keys even when search is focused (quality-of-life)
        KeyCode::Up => {
            let filtered = visible_races(app);
            let cur = app.builder.list_state.selected().unwrap_or(0);
            app.builder.list_state.select(Some(cur.saturating_sub(1)));
            update_selection_from_list_filtered(app, &filtered);
        }
        KeyCode::Down => {
            let filtered = visible_races(app);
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

                if app.species_choices().iter().any(|c| !c.is_complete()) {
                    app.builder.focus_index = 2; // RaceFocus::Info
                    app.builder.lineage_choice_index = 0;
                    app.status_msg = "Make your species choices.".to_string();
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
        // Human XPHB "Keen Senses": the backend shape is
        // {"choose": {"from": ["insight","perception","survival"], "count": 1}}.
        // The generic parser reads the same list from race JSON for other
        // species; the picker falls back to this known XPHB set.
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
    app.sync_species_feat();
    if !app.save_draft() {
        return;
    }
    app.builder.step = CharacterCreationStep::Languages;
    app.builder.list_state.select(Some(0));
    app.builder.race_picker.search.clear();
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
                    theme::section_title()
                } else {
                    theme::normal_text()
                },
            )))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(picker_title(mode))
                .border_style(theme::section_title()),
        )
        .highlight_style(theme::list_highlight());

    frame.render_stateful_widget(list, area, &mut app.builder.lineage_list_state);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_any_n_shape() {
        // {"any": 1} — Human XPHB "any skill of your choice"
        let v = json!({"any": 1});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert!(c.needs_pick());
        assert_eq!(c.count, 1);
        assert!(c.from.is_empty(), "'any' means all 18 skills, not a subset");
        assert!(c.fixed.is_empty());
    }

    #[test]
    fn parse_any_n_multiple() {
        let v = json!({"any": 2});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.count, 2);
        assert!(c.needs_pick());
    }

    #[test]
    fn parse_choose_from_with_count() {
        // {"choose": {"from": ["insight","perception","survival"], "count": 1}}
        let v = json!({"choose": {"from": ["insight", "perception", "survival"], "count": 1}});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert!(c.needs_pick());
        assert_eq!(c.count, 1);
        assert_eq!(c.from, vec!["Insight", "Perception", "Survival"]);
        assert!(c.fixed.is_empty());
    }

    #[test]
    fn parse_choose_from_count_defaults_to_one() {
        // count omitted → defaults to 1
        let v = json!({"choose": {"from": ["history", "arcana"]}});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.count, 1);
        assert_eq!(c.from, vec!["History", "Arcana"]);
    }

    #[test]
    fn parse_fixed_flags() {
        // {"insight": true} — fixed grant, no pick
        let v = json!({"insight": true});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert!(!c.needs_pick());
        assert_eq!(c.count, 0);
        assert_eq!(c.fixed, vec!["Insight"]);
    }

    #[test]
    fn parse_fixed_flags_multiple() {
        let v = json!({"insight": true, "survival": true});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.fixed, vec!["Insight", "Survival"]);
        assert!(!c.needs_pick());
    }

    #[test]
    fn parse_null_degrades_to_no_skills() {
        let c = parse_race_skill_proficiencies(&None);
        assert_eq!(c.count, 0);
        assert!(c.from.is_empty());
        assert!(c.fixed.is_empty());
        assert!(!c.needs_pick());
    }

    #[test]
    fn parse_unknown_shape_degrades_gracefully() {
        // Unknown shapes must degrade to "no automatic skills", not panic.
        let v = json!({"weird_key": {"nested": [1, 2, 3]}});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.count, 0);
        assert!(c.from.is_empty());
        assert!(c.fixed.is_empty());

        let v2 = json!("just a string");
        let c2 = parse_race_skill_proficiencies(&Some(v2));
        assert_eq!(c2.count, 0);
        assert!(c2.from.is_empty());

        let v3 = json!(42);
        let c3 = parse_race_skill_proficiencies(&Some(v3));
        assert_eq!(c3.count, 0);
    }

    #[test]
    fn parse_array_merges_parts() {
        // Array of objects merges counts and fixed flags
        let v = json!([{"any": 1}, {"insight": true}]);
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.count, 1);
        assert_eq!(c.fixed, vec!["Insight"]);
    }

    #[test]
    fn parse_empty_choose_from_degrades() {
        // choose present but from missing → no options, no pick possible
        let v = json!({"choose": {}});
        let c = parse_race_skill_proficiencies(&Some(v));
        assert_eq!(c.count, 1); // count default
        assert!(c.from.is_empty());
    }

    // ── Phase 2b: XPHB-only toggle filtering ──────────────────────────────

    /// Helper mirroring the render-side filter predicate.
    fn xphb_filter_passes(slug_label: &str, xphb_only: bool) -> bool {
        !xphb_only || slug_label.eq_ignore_ascii_case("XPHB")
    }

    #[test]
    fn xphb_toggle_filters_species_to_xphb_only() {
        let races = [("Human", "XPHB"), ("Elf", "XPHB"), ("Dwarf", "PHB")];
        let kept: Vec<&str> = races
            .iter()
            .filter(|(_, slug)| xphb_filter_passes(slug, true))
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(kept, vec!["Human", "Elf"], "toggle on -> only XPHB rows");
    }

    #[test]
    fn xphb_toggle_off_shows_all_species() {
        let races = [("Human", "XPHB"), ("Dwarf", "PHB")];
        let kept: Vec<&str> = races
            .iter()
            .filter(|(_, slug)| xphb_filter_passes(slug, false))
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(kept.len(), 2, "toggle off -> everything visible");
    }

    #[test]
    fn xphb_toggle_filters_out_non_xphb_labels() {
        // Unknown source_id now yields "" (no "Other" label). A row with an
        // empty/unknown slug is hidden when the toggle is on, shown when off.
        assert!(!xphb_filter_passes("", true));
        assert!(xphb_filter_passes("", false));
        // Known non-XPHB labels are hidden too.
        assert!(!xphb_filter_passes("PHB", true));
        assert!(xphb_filter_passes("PHB", false));
    }

    #[test]
    fn real_api_race_json_deserializes_source_slug() {
        // Real GET /races payloads (source_id 3 => XPHB, 4 => PHB, 56 => LFL).
        let json = serde_json::json!([
            {"id": 1, "name": "Dwarf", "source_id": 3, "source_slug": "XPHB", "size": ["Medium"], "speed": 30, "ability_bonuses": [], "trait_tags": [], "grants_bonus_feat": false},
            {"id": 2, "name": "Dwarf", "source_id": 4, "source_slug": "PHB", "size": ["Medium"], "speed": 30, "ability_bonuses": [], "trait_tags": [], "grants_bonus_feat": false},
            {"id": 3, "name": "Elf", "source_id": 3, "source_slug": "XPHB", "size": ["Medium"], "speed": 30, "ability_bonuses": [], "trait_tags": [], "grants_bonus_feat": false},
            {"id": 4, "name": "Elf", "source_id": 56, "source_slug": "LFL", "size": ["Medium"], "speed": 30, "ability_bonuses": [], "trait_tags": [], "grants_bonus_feat": false},
            {"id": 5, "name": "Elf", "source_id": 4, "source_slug": "PHB", "size": ["Medium"], "speed": 30, "ability_bonuses": [], "trait_tags": [], "grants_bonus_feat": false},
            {"id": 6, "name": "Human", "source_id": 3, "source_slug": "XPHB", "size": ["Medium"], "speed": 30, "ability_bonuses": [], "trait_tags": [], "grants_bonus_feat": false},
            {"id": 7, "name": "Human", "source_id": 4, "source_slug": "PHB", "size": ["Medium"], "speed": 30, "ability_bonuses": [], "trait_tags": [], "grants_bonus_feat": false}
        ]);
        let races: Vec<crate::models::compendium::Race> =
            serde_json::from_value(json).expect("deserialize real API races");
        // Slugs are authoritative and correct.
        assert_eq!(races[0].source_slug, "XPHB");
        assert_eq!(races[1].source_slug, "PHB");
        assert_eq!(races[3].source_slug, "LFL");
        // Toggle XPHB ON keeps only XPHB rows (Dwarf XPHB, Elf XPHB, Human XPHB).
        let xphb: Vec<&str> = races
            .iter()
            .filter(|r| r.source_slug.eq_ignore_ascii_case("XPHB"))
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(xphb, vec!["Dwarf", "Elf", "Human"]);
        // Toggle OFF shows everything including LFL.
        assert_eq!(races.len(), 7);
    }

    #[test]
    fn real_api_race_json_without_slug_falls_back() {
        // Older payload with no source_slug field -> serde default "".
        let json = serde_json::json!({
            "id": 9, "name": "Halfling", "source_id": 3,
            "size": ["Small"], "speed": 30, "ability_bonuses": [], "trait_tags": []
        });
        let race: crate::models::compendium::Race =
            serde_json::from_value(json).expect("deserialize");
        assert_eq!(race.source_slug, "", "missing slug -> empty string");
    }

    // ── Part A: render-level proof (ratatui TestBackend) ──────────────────

    mod render_tests {
        use crate::app::App;
        use crate::client::ApiClient;
        use crate::models::RaceLineage;
        use crate::models::app_state::CharacterCreationStep;
        use crate::models::compendium::Race;
        use ratatui::{Terminal, backend::TestBackend};
        use serde_json::json;

        fn app_with_races() -> App {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let _guard = rt.enter();
            let mut app = App::new(ApiClient::new(), rt.handle().clone());
            let mk = |id: i32, name: &str, src: i32, slug: &str| Race {
                id,
                name: name.to_string(),
                source_id: src,
                source_slug: slug.to_string(),
                size: vec!["Medium".to_string()],
                speed: json!(30),
                ability_bonuses: vec![],
                age_description: None,
                alignment_description: None,
                skill_proficiencies: None,
                language_proficiencies: None,
                trait_tags: vec![],
                entries: None,
                grants_bonus_feat: false,
            };
            // Real API: source_id 3 => XPHB, 4 => PHB.
            app.races = vec![
                mk(1, "Human", 3, "XPHB"),
                mk(2, "Elf", 3, "XPHB"),
                mk(3, "Dwarf", 4, "PHB"),
            ];
            app
        }

        fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
            let buf = terminal.backend().buffer();
            let mut out = String::new();
            for y in 0..buf.area.height {
                for x in 0..buf.area.width {
                    out.push_str(buf[(x, y)].symbol());
                }
                out.push('\n');
            }
            out
        }

        #[test]
        fn render_species_search_filters_buffer() {
            let mut app = app_with_races();
            app.builder.race_picker.search.set_value("hum");
            app.builder.focus_index = 0; // search focused
            let backend = TestBackend::new(100, 30);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|f| super::render(&mut app, f, f.area()))
                .unwrap();
            let text = buffer_text(&terminal);
            assert!(text.contains("Human"), "matching species drawn");
            assert!(!text.contains("Elf"), "non-matching species NOT drawn");
            assert!(!text.contains("Dwarf"), "non-matching species NOT drawn");
        }

        #[test]
        fn render_species_xphb_toggle_hides_phb() {
            let mut app = app_with_races();
            app.builder.xphb_filter_on = true;
            app.builder.focus_index = 1; // list focused
            let backend = TestBackend::new(100, 30);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|f| super::render(&mut app, f, f.area()))
                .unwrap();
            let text = buffer_text(&terminal);
            assert!(text.contains("Human"));
            assert!(text.contains("Elf"));
            assert!(!text.contains("Dwarf"), "PHB species hidden");
        }

        #[test]
        fn typing_search_selects_the_xphb_row_shown_in_the_list() {
            // Regression: typing auto-selected the first race matching the query
            // across ALL species, ignoring the XPHB toggle. The list (XPHB-only)
            // showed "Elf [XPHB]" while race_id pointed at "Astral Elf [AAG]".
            let mut app = app_with_races();
            app.races.insert(
                0,
                Race {
                    id: 9,
                    name: "Astral Elf".to_string(),
                    source_id: 9,
                    source_slug: "AAG".to_string(),
                    ..app.races[0].clone()
                },
            );
            app.builder.xphb_filter_on = true;
            app.builder.focus_index = 0; // search focused
            for c in "elf".chars() {
                let key = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char(c));
                super::handle_key(&mut app, key);
            }
            assert_eq!(
                app.builder.race_id,
                Some(2),
                "Elf [XPHB] (id 2) is selected"
            );
        }

        #[test]
        fn info_panel_shows_the_highlighted_visible_species() {
            // Regression: with the XPHB filter on, the list highlighted
            // "Elf [XPHB]" while the info header read "Astral Elf [AAG]",
            // because the info panel looked the race up in the unfiltered
            // list by race_id. The panel must follow the visible mapping.
            let mut app = app_with_races();
            app.races.insert(
                0,
                Race {
                    id: 9,
                    name: "Astral Elf".to_string(),
                    source_id: 9,
                    source_slug: "AAG".to_string(),
                    ..app.races[0].clone()
                },
            );
            app.builder.xphb_filter_on = true;
            app.builder.race_id = Some(9); // stale: hidden by the filter
            app.builder.list_state.select(Some(1)); // "Elf" row in the XPHB list
            app.builder.focus_index = 1; // list focused
            let backend = TestBackend::new(100, 30);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|f| super::render(&mut app, f, f.area()))
                .unwrap();
            let text = buffer_text(&terminal);
            assert!(
                !text.contains("Astral Elf"),
                "info panel must not show a species hidden by the XPHB filter"
            );
            assert!(text.contains("Elf"), "highlighted species is shown");
        }

        #[test]
        fn enter_on_info_with_pending_lineage_choice_does_not_advance() {
            let mut app = app_with_races();
            app.builder.race_id = Some(2); // Elf
            app.builder.race_lineage_id = Some(15); // High Elf
            app.builder.race_lineages = vec![RaceLineage {
                id: 15,
                race_id: 2,
                source_id: 3,
                source_slug: "XPHB".to_string(),
                lineage_name: "High Elf".to_string(),
                lineage_type: "elven_lineage".to_string(),
                description: None,
                level_1_benefit: None,
                level_3_benefit: None,
                level_5_benefit: None,
                spell_data: None,
                ability_data: None,
            }];
            app.builder.step = CharacterCreationStep::Species;
            app.builder.focus_index = 2; // Info panel
            // Out-of-range index: no pending choice is "selected", which used to fall
            // through to advance_to_languages while choices were still missing.
            app.builder.lineage_choice_index = 9;
            let key = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Enter);
            super::handle_key(&mut app, key);
            assert_eq!(app.builder.step, CharacterCreationStep::Species);
            assert!(
                app.status_msg.contains("before continuing"),
                "{}",
                app.status_msg
            );
        }

        #[test]
        fn render_species_typing_x_in_search_does_not_toggle() {
            let mut app = app_with_races();
            app.builder.focus_index = 0; // search focused
            let key = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('x'));
            super::handle_key(&mut app, key);
            assert_eq!(app.builder.race_picker.search.value(), "x");
            assert!(!app.builder.xphb_filter_on);
        }
    }
}
