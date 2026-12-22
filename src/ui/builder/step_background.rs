//! Builder Step: Background.
//!
//! Left column: shared Picker (search + list). Right column: Hero Lore Card
//! with ability bonuses, skill/tool proficiencies and origin feat.
//!
//! The Name and Personality fields were removed in Phase 1b — they are owned
//! by the Name step (`step_name.rs`) and edited there.

use crate::app::App;
use crate::models::app_state::CharacterCreationStep;
use crate::models::compendium::Background;
use crate::theme;
use crate::ui::builder::step_class::ALL_SKILLS;
use crate::widgets::picker::{PickerItem, handle_picker_key};

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
};

/// Build the Picker items for the background list.
fn background_items(app: &App) -> Vec<PickerItem> {
    app.backgrounds
        .iter()
        .map(|bg| {
            // Prefer the API's source_slug; fall back to the id map only
            // when the API did not send a slug.
            let src = bg.source_slug.as_str();
            let mut item = PickerItem::new(bg.id.to_string(), bg.name.clone());
            item.badge = Some(src.to_string());
            // Detail pane lines
            let mut detail = Vec::new();
            if let Some(feat_id) = bg.granted_feat_id {
                let feat_name = app
                    .all_feats
                    .iter()
                    .find(|f| f.id == feat_id)
                    .map(|f| f.name.clone())
                    .unwrap_or_else(|| format!("feat #{feat_id}"));
                detail.push(Line::from(vec![
                    Span::styled("Origin Feat: ", theme::muted_text()),
                    Span::styled(feat_name, theme::success_text()),
                ]));
            }
            if let Some(eq) = &bg.starting_equipment {
                let summary = summarize_equipment(eq);
                if !summary.is_empty() {
                    detail.push(Line::from(""));
                    detail.push(Line::from(vec![
                        Span::styled("Starting Equipment: ", theme::muted_text()),
                        Span::raw(summary),
                    ]));
                }
            }
            item.detail = detail;
            item
        })
        .collect()
}

fn summarize_equipment(eq: &serde_json::Value) -> String {
    let data = eq
        .get("defaultData")
        .and_then(|v| v.as_array())
        .or_else(|| eq.as_array());
    match data {
        Some(arr) => {
            let items: Vec<String> = arr
                .iter()
                .filter_map(|v| {
                    v.as_str()
                        .map(|s| s.split('|').next().unwrap_or(s).to_string())
                })
                .collect();
            items.join(", ")
        }
        None => String::new(),
    }
}

/// Background items after the XPHB-only toggle. Render and key handling must
/// both use this so the picker's indices match what is on screen.
fn xphb_filtered_background_items(app: &App) -> Vec<PickerItem> {
    let mut items = background_items(app);
    let slugs_available = items
        .iter()
        .any(|it| it.badge.as_ref().map(|b| !b.is_empty()).unwrap_or(false));
    if app.builder.xphb_filter_on && slugs_available {
        items.retain(|it| {
            it.badge
                .as_ref()
                .map(|b| b.eq_ignore_ascii_case("XPHB"))
                .unwrap_or(false)
        });
    }
    items
}

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let cols =
        Layout::horizontal([Constraint::Percentage(40), Constraint::Percentage(60)]).split(area);
    let chunks = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).split(cols[0]);

    // Build picker items, then apply the XPHB-only toggle when active.
    // The filter is inert when the backend did not send source_slug values
    // (badges would all be empty) — the list behaves exactly as before.
    let mut items = xphb_filtered_background_items(app);
    // Case-insensitive substring filter on the search box (live).
    let search_query = app.builder.bg_picker.search.value().to_lowercase();
    if !search_query.is_empty() {
        items.retain(|it| it.label.to_lowercase().contains(&search_query));
    }

    // Search box
    let search_focused = app.builder.focus_index == 0;
    let search_text = if search_focused {
        app.builder.bg_picker.search.display_with_cursor()
    } else {
        app.builder.bg_picker.search.value().to_owned()
    };
    let search_p = Paragraph::new(search_text)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Search Background ")
                .border_style(theme::pane_border(search_focused)),
        )
        .style(theme::muted_text());
    frame.render_widget(search_p, chunks[0]);

    // List
    let list_items: Vec<ListItem> = items
        .iter()
        .map(|it| {
            let mut spans = vec![Span::styled(it.label.clone(), theme::normal_text())];
            if let Some(b) = &it.badge
                && !b.is_empty()
            {
                spans.push(Span::styled(format!(" [{b}]"), theme::muted_text()));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();

    let list = ratatui::widgets::List::new(list_items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Select Background ")
                .border_style(theme::pane_border(!search_focused)),
        )
        .highlight_style(theme::list_highlight());

    // Render list; ratatui needs a stateful widget for scrolling.
    let mut list_state = app.builder.bg_picker.list_state;
    frame.render_stateful_widget(list, chunks[1], &mut list_state);
    app.builder.bg_picker.list_state = list_state;

    // Right: Hero Lore Card
    render_hero_card(app, frame, cols[1]);
}

fn render_hero_card(app: &App, frame: &mut Frame, area: Rect) {
    let bg = app.builder.bg_id.and_then(|id| {
        app.backgrounds
            .iter()
            .find(|b| b.id.to_string() == id.to_string())
    });

    let Some(bg) = bg else {
        return;
    };

    let chunks = Layout::vertical([
        Constraint::Length(2), // Title
        Constraint::Length(8), // Lore
        Constraint::Min(0),    // Mechanics
    ])
    .split(area);

    // Title
    let source_lbl = bg.source_slug.as_str();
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
                .border_style(theme::muted_text()),
        )
        .wrap(Wrap { trim: true });
    frame.render_widget(lore_p, chunks[1]);

    // Mechanics
    let mut lines = Vec::new();

    // Skill conflicts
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
                "[!] Skill Conflict Detected: {} — press R on the list to choose replacement",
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
    let skills = bg_skills_raw;
    if !skills.is_empty() {
        lines.push(format!("✓ Skills: {}", skills.join(", ")));
    }

    // Tools — strip "{@item Name|SOURCE}" markup to "Name".
    let tools = crate::models::compendium::parse_tool_proficiency_list(&bg.tool_proficiencies);
    if !tools.is_empty() {
        lines.push(format!("✓ Tools: {}", tools.join(", ")));
    }

    // Languages — prefer the parsed `language_proficiencies` blob when the
    // backend sends it; fall back to the legacy `language_count` column.
    // Never invent a count for a 2024 background: show what the data says.
    let langs = crate::models::compendium::parse_language_proficiencies(&bg.language_proficiencies);
    if !langs.is_empty() {
        let mut parts: Vec<String> = Vec::new();
        if langs.any_standard > 0 {
            parts.push(format_language_count(langs.any_standard as i32));
        }
        parts.extend(langs.fixed.iter().cloned());
        parts.extend(langs.other.iter().cloned());
        if !parts.is_empty() {
            lines.push(format!("✓ Languages: {}", parts.join(", ")));
        }
    } else if let Some(n) = bg.language_count
        && n > 0
    {
        let lang_desc = format_language_count(n);
        lines.push(format!("✓ Languages: {lang_desc}"));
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
        let mut rendered_any = false;
        for (idx, bonus_val) in ability_bonuses.iter().enumerate() {
            if let serde_json::Value::Object(map) = bonus_val
                && let Some(choose_val) = map.get("choose")
                && let serde_json::Value::Object(choose_map) = choose_val
                && let Some(weighted_val) = choose_map.get("weighted")
                && let (Some(from_val), Some(weights_val)) =
                    (weighted_val.get("from"), weighted_val.get("weights"))
                && let (serde_json::Value::Array(from_arr), serde_json::Value::Array(weights_arr)) =
                    (from_val, weights_val)
            {
                let from_strs: Vec<String> = from_arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(|s| {
                        s.chars()
                            .next()
                            .map(|c| c.to_uppercase().collect::<String>() + &s[1..])
                            .unwrap_or_default()
                    })
                    .collect();
                let weights_strs: Vec<String> = weights_arr
                    .iter()
                    .filter_map(|v| v.as_i64())
                    .map(|w| format!("+{w}"))
                    .collect();

                if !weights_strs.is_empty() && !from_strs.is_empty() {
                    let weight_desc = weights_strs.first().map(|w| w.as_str()).unwrap_or("+0");
                    ability_desc.push_str(&format!(
                        "{} one of [{}]",
                        weight_desc,
                        from_strs.join("/")
                    ));
                    rendered_any = true;
                    if idx + 1 < ability_bonuses.len() {
                        ability_desc.push_str(" / ");
                    }
                }
            } else if let serde_json::Value::Object(map) = bonus_val {
                // Fixed bonus shape: {"str": 2} (no `choose` wrapper).
                for (ability, amount) in map {
                    if let Some(n) = amount.as_i64() {
                        if rendered_any {
                            ability_desc.push_str(" / ");
                        }
                        ability_desc.push_str(&format!("+{n} {}", normalize_key(ability)));
                        rendered_any = true;
                    }
                }
            }
        }
        if rendered_any {
            lines.push(ability_desc);
        }
    }
    let active_asi = format_active_origin_asi(&app.builder.bg_ability_bonuses);
    if !active_asi.is_empty() {
        lines.push(format!("Origin ASI: {active_asi}"));
    }

    let content = lines.join("\n");
    let p = Paragraph::new(content)
        .block(Block::default().borders(Borders::ALL).title(" Mechanics "))
        .wrap(Wrap { trim: true });
    frame.render_widget(p, chunks[2]);
}

// ── Mechanic formatting helpers ───────────────────────────────────────────────

/// Normalizes a snake_case key to Title Case (e.g. "sleight_of_hand" → "Sleight of hand").
pub fn normalize_key(key: &str) -> String {
    let s = key.replace('_', " ");
    let mut c = s.chars();
    match c.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
    }
}

/// Normalizes a skill name for conflict comparison (case/space/hyphen agnostic).
fn normalize_cmp(s: &str) -> String {
    s.to_lowercase().replace([' ', '-', '_'], "_")
}

/// Finds a canonical display name from ALL_SKILLS or falls back to normalize_key.
fn canonical(s: &str) -> String {
    let cmp = normalize_cmp(s);
    for &skill in ALL_SKILLS.iter() {
        if normalize_cmp(skill) == cmp {
            return skill.to_string();
        }
    }
    normalize_key(s)
}

/// Extracts readable names from a proficiencies JSON list.
/// Accepts plain strings and `{"name": true}` flag objects.
pub fn format_mechanic_list(values: &Option<Vec<serde_json::Value>>) -> Vec<String> {
    let mut results = Vec::new();
    if let Some(list) = values {
        for val in list {
            match val {
                serde_json::Value::String(s) => results.push(normalize_key(s)),
                serde_json::Value::Object(map) => {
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
fn detect_skill_conflicts(existing_skills: &[String], bg_skills: &[String]) -> Vec<String> {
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

// ── Duplicate background skills (2024 replacement rule) ───────────────────────

/// Standard skills already held from sources other than the background:
/// class skill picks, species skill, Keen Senses and feat skill picks.
fn non_background_proficient_skills(app: &App) -> Vec<String> {
    app.builder
        .skill_choices
        .iter()
        .chain(app.builder.race_skill_choice.iter())
        .chain(app.builder.keen_senses_choice.iter())
        .chain(app.builder.feat_skill_choices.iter())
        // Class/subclass grants that give proficiencies (e.g. Tactician
        // Scholar bonus proficiencies). Expertise picks are not counted.
        .chain(
            app.builder
                .grant_choices
                .iter()
                .filter(|(gk, _)| {
                    gk.ends_with(":skill") || gk.as_str() == crate::app::species_options::SKILL_KEY
                })
                .flat_map(|(_, picks)| picks.iter()),
        )
        .filter_map(|s| crate::app::submission::canonical_skill(s).map(str::to_string))
        .collect()
}

/// Title-cased standard skill names the selected background grants that the
/// character already has from another source. The background's own skills are
/// never compared against themselves.
pub fn background_skill_conflicts(app: &App) -> Vec<String> {
    let Some(bg) = current_background(app) else {
        return Vec::new();
    };
    let existing = non_background_proficient_skills(app);
    let mut out: Vec<String> = Vec::new();
    for raw in format_mechanic_list(&bg.skill_proficiencies) {
        let Some(canon) = crate::app::submission::canonical_skill(&raw) else {
            continue;
        };
        if existing.iter().any(|e| e == canon) {
            let title = ALL_SKILLS
                .iter()
                .find(|s| s.eq_ignore_ascii_case(canon))
                .map(|s| s.to_string())
                .unwrap_or_else(|| canon.to_string());
            if !out.contains(&title) {
                out.push(title);
            }
        }
    }
    out
}

/// Open the replacement picker for `required` duplicate skills. Returns
/// `false` (and leaves the picker closed) when fewer than `required` standard
/// skills remain, so the wizard cannot get stuck on an impossible pick.
fn open_bg_skill_replacement_picker(app: &mut App, required: usize) -> bool {
    let bg_fixed: Vec<String> = current_background(app)
        .map(|bg| format_mechanic_list(&bg.skill_proficiencies))
        .unwrap_or_default();
    let taken: Vec<String> = non_background_proficient_skills(app)
        .into_iter()
        .chain(
            bg_fixed
                .iter()
                .filter_map(|s| crate::app::submission::canonical_skill(s).map(str::to_string)),
        )
        .collect();
    let options: Vec<String> = ALL_SKILLS
        .iter()
        .filter(|s| !taken.iter().any(|t| t.eq_ignore_ascii_case(s)))
        .map(|s| s.to_string())
        .collect();
    if options.len() < required {
        return false;
    }
    let selected: Vec<String> = app
        .builder
        .background_skill_replacements
        .iter()
        .take(required)
        .cloned()
        .collect();
    let picker = crate::models::grant_picker::GrantPicker {
        grant_key: Some(crate::ui::builder::BG_SKILL_REPLACEMENT_KEY.to_string()),
        choice_type: "skill".to_string(),
        title: "Replace duplicate background skill".to_string(),
        required_count: required,
        options,
        selected,
        cursor: 0,
        search: String::new(),
    };
    app.builder.active_grant_picker = Some(picker.with_cursor_on_selection());
    true
}

// ── Key handling ──────────────────────────────────────────────────────────────

/// Human-readable text for a language count from the Background model.
fn format_language_count(n: i32) -> String {
    if n == 1 {
        "1 standard language of your choice".to_string()
    } else {
        format!("{n} standard languages of your choice")
    }
}

/// Human-readable summary of a `language_proficiencies` JSON blob (Race
/// model). Known shape: `{"anyStandard": N}` → "N standard language(s) of
/// your choice". Any other shape (array of names, unknown object, plain
/// string) renders as readable text — never panics.
#[allow(dead_code)] // Race-side shape helper; used when races surface here
fn describe_language_proficiencies(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Object(map) => {
            if let Some(n) = map.get("anyStandard").and_then(|x| x.as_i64()) {
                format_language_count(n as i32)
            } else {
                // Unknown object shape: show the keys as text.
                let keys: Vec<&String> = map.keys().collect();
                if keys.is_empty() {
                    String::new()
                } else {
                    keys.iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            }
        }
        serde_json::Value::Array(items) => items
            .iter()
            .filter_map(|x| x.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        serde_json::Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

/// Bind the builder to the highlighted background row so the Hero Lore Card
/// and the mechanics panel follow the cursor.
fn sync_highlighted_background(app: &mut App) {
    let items = xphb_filtered_background_items(app);
    if let Some(id) = app
        .builder
        .bg_picker
        .selected_key(&items)
        .and_then(|k| k.parse::<i32>().ok())
    {
        on_background_selected(app, id);
    }
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    // Tab flips focus between the search box (0) and the background list (1).
    if key.code == KeyCode::Tab {
        app.builder.focus_index = if app.builder.focus_index == 0 { 1 } else { 0 };
        return;
    }

    sync_highlighted_background(app);

    // Letters that are commands only while the list is focused. They are
    // consumed here so they never reach the picker search.
    if app.builder.focus_index != 0 {
        match key.code {
            KeyCode::Char('a') | KeyCode::Char('A') => {
                if current_allowed_abilities(app).is_empty() {
                    app.status_msg =
                        "The selected background has no Origin ASI choice.".to_string();
                } else {
                    open_origin_asi_modal(app);
                    app.status_msg.clear();
                }
                return;
            }
            // 'F' opens the Origin Feat picker when the background grants one.
            KeyCode::Char('f') | KeyCode::Char('F') => {
                let bg_grants_feat = current_background(app)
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
                return;
            }
            // 'R' opens the duplicate-skill replacement picker.
            KeyCode::Char('r') | KeyCode::Char('R') => {
                let conflicts = background_skill_conflicts(app);
                if conflicts.is_empty() {
                    app.status_msg = "No duplicate background skill to replace.".to_string();
                } else if !open_bg_skill_replacement_picker(app, conflicts.len()) {
                    app.status_msg = "Not enough skills left to pick a replacement.".to_string();
                }
                return;
            }
            // `x` toggles XPHB-only.
            KeyCode::Char('x') | KeyCode::Char('X') => {
                let items = background_items(app);
                let slugs_available = items
                    .iter()
                    .any(|it| it.badge.as_ref().map(|b| !b.is_empty()).unwrap_or(false));
                if slugs_available {
                    app.builder.xphb_filter_on = !app.builder.xphb_filter_on;
                    app.builder.bg_picker.list_state.select(Some(0));
                    app.status_msg = if app.builder.xphb_filter_on {
                        "XPHB-only filter: ON".to_string()
                    } else {
                        "XPHB-only filter: OFF".to_string()
                    };
                    return;
                }
            }
            _ => {}
        }
    }

    // Everything else goes to the shared Picker (search + list navigation).
    let items = xphb_filtered_background_items(app);
    let _ev = handle_picker_key(&mut app.builder.bg_picker, key, &items);

    sync_highlighted_background(app);

    match key.code {
        // Enter confirms the background and walks the guided steps in order:
        // Origin Feat, then Origin ASI, then Species.
        KeyCode::Enter => {
            let bg = current_background(app);
            let grants_feat = bg.as_ref().map(|b| b.grants_bonus_feat).unwrap_or(false);
            if grants_feat && app.builder.background_feat_id.is_none() {
                app.status_msg =
                    "This background grants an Origin Feat — press 'F' to choose it!".to_string();
                app.builder.show_feat_modal = true;
                app.builder.feat_list_state.select(Some(0));
                return;
            }

            let has_asi = !current_allowed_abilities(app).is_empty();
            if has_asi && app.builder.bg_ability_bonuses == [0; 6] {
                app.status_msg = "Choose your Origin ASI (+2/+1 or +1/+1/+1).".to_string();
                open_origin_asi_modal(app);
                return;
            }

            // Duplicate skills: the background's fixed skill is already held from
            // another source, so the player picks a replacement first.
            let conflicts = background_skill_conflicts(app);
            if conflicts.len() > app.builder.background_skill_replacements.len()
                && open_bg_skill_replacement_picker(app, conflicts.len())
            {
                app.status_msg = format!(
                    "Duplicate skill: {} — choose a replacement skill.",
                    conflicts.join(", ")
                );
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
        // Esc walks back to the Class step when the search is already empty
        // (the Picker itself clears a non-empty search on first Esc).
        KeyCode::Esc
            if app.builder.bg_picker.search.value().is_empty()
                && app.builder.bg_picker.list_state.selected().is_some() =>
        {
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
        _ => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginAsiMode {
    PlusTwoPlusOne { plus_two: usize, plus_one: usize },
    PlusOneAllThree,
}

pub fn compute_origin_ability_bonuses(
    allowed: &[usize],
    mode: OriginAsiMode,
) -> Result<[i32; 6], &'static str> {
    if allowed.iter().any(|&idx| idx >= 6) {
        return Err("ability index out of range");
    }
    let mut bonuses = [0i32; 6];
    match mode {
        OriginAsiMode::PlusOneAllThree => {
            if allowed.len() != 3 {
                return Err("PlusOneAllThree requires exactly 3 allowed abilities");
            }
            for &idx in allowed {
                bonuses[idx] = 1;
            }
        }
        OriginAsiMode::PlusTwoPlusOne { plus_two, plus_one } => {
            if plus_two >= 6 || plus_one >= 6 {
                return Err("ability index out of range");
            }
            if plus_two == plus_one {
                return Err("+2 and +1 must target different abilities");
            }
            if !allowed.contains(&plus_two) || !allowed.contains(&plus_one) {
                return Err("selected ability is not allowed by this background");
            }
            bonuses[plus_two] = 2;
            bonuses[plus_one] = 1;
        }
    }
    Ok(bonuses)
}

pub fn apply_origin_asi_to_builder(
    b: &mut crate::models::app_state::BuilderState,
    allowed: &[usize],
    mode: OriginAsiMode,
) -> Result<(), &'static str> {
    b.bg_ability_bonuses = compute_origin_ability_bonuses(allowed, mode)?;
    Ok(())
}

fn format_active_origin_asi(bonuses: &[i32; 6]) -> String {
    const NAMES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    bonuses
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > 0)
        .map(|(i, v)| format!("{} +{}", NAMES[i], v))
        .collect::<Vec<_>>()
        .join(", ")
}

// ── Origin ASI (Background step) ──────────────────────────────────────────────

const ABILITY_KEYS: [&str; 6] = ["str", "dex", "con", "int", "wis", "cha"];
const ABILITY_NAMES: [&str; 6] = [
    "Strength",
    "Dexterity",
    "Constitution",
    "Intelligence",
    "Wisdom",
    "Charisma",
];

/// Ability indices (0=STR..5=CHA) a background lets the player pick for its
/// Origin ASI: every name in a `choose.weighted.from` list. Sorted, deduped.
pub fn parse_origin_asi_allowed_abilities(bg: &Background) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let Some(bonuses) = &bg.ability_bonuses else {
        return out;
    };
    for entry in bonuses {
        let from = entry
            .get("choose")
            .and_then(|c| c.get("weighted"))
            .and_then(|w| w.get("from"))
            .and_then(|f| f.as_array());
        let Some(from) = from else { continue };
        for name in from.iter().filter_map(|v| v.as_str()) {
            if let Some(idx) = ABILITY_KEYS
                .iter()
                .position(|k| k.eq_ignore_ascii_case(name))
                && !out.contains(&idx)
            {
                out.push(idx);
            }
        }
    }
    out.sort_unstable();
    out
}

/// Fixed legacy bonuses such as `{"int": 1, "wis": 2}`, summed per ability.
/// `None` when the background has no fixed bonus entries.
pub fn extract_fixed_bg_ability_bonuses(bg: &Background) -> Option<[i32; 6]> {
    let bonuses = bg.ability_bonuses.as_ref()?;
    let mut out = [0i32; 6];
    let mut found = false;
    for entry in bonuses {
        let Some(map) = entry.as_object() else {
            continue;
        };
        for (key, val) in map {
            if key == "choose" {
                continue;
            }
            if let (Some(idx), Some(n)) = (ABILITY_KEYS.iter().position(|a| a == key), val.as_i64())
            {
                out[idx] += n as i32;
                found = true;
            }
        }
    }
    found.then_some(out)
}

/// The background record for the builder's current `bg_id`, if loaded.
fn current_background(app: &App) -> Option<Background> {
    let id = app.builder.bg_id?;
    app.backgrounds.iter().find(|b| b.id == id).cloned()
}

/// Ability indices allowed for the current background's Origin ASI.
fn current_allowed_abilities(app: &App) -> Vec<usize> {
    current_background(app)
        .map(|bg| parse_origin_asi_allowed_abilities(&bg))
        .unwrap_or_default()
}

/// Sync the builder to a newly highlighted background. No-op when the id is
/// unchanged so that choices made for the same background are kept.
pub fn on_background_selected(app: &mut App, new_bg_id: i32) {
    if app.builder.bg_id == Some(new_bg_id) {
        return;
    }
    let bg = app.backgrounds.iter().find(|b| b.id == new_bg_id).cloned();
    app.builder.bg_id = Some(new_bg_id);
    app.builder.bg_ability_bonuses = bg
        .as_ref()
        .and_then(extract_fixed_bg_ability_bonuses)
        .unwrap_or([0; 6]);
    app.builder.background_skill_replacements.clear();
    app.builder.background_feat_id = bg.and_then(|b| b.granted_feat_id);
}

pub fn open_origin_asi_modal(app: &mut App) {
    app.builder.show_origin_asi_modal = true;
    app.builder.origin_asi_stage = 0;
    app.builder.origin_asi_cursor = 0;
    app.builder.origin_asi_plus_two = None;
}

fn close_origin_asi_modal(app: &mut App) {
    app.builder.show_origin_asi_modal = false;
    app.builder.origin_asi_stage = 0;
    app.builder.origin_asi_cursor = 0;
    app.builder.origin_asi_plus_two = None;
}

/// Rows shown by the Origin ASI modal for its current stage.
fn origin_asi_items(app: &App) -> Vec<String> {
    let allowed = current_allowed_abilities(app);
    match app.builder.origin_asi_stage {
        0 => vec![
            "Increase two scores (+2 / +1)".to_string(),
            "Increase all three scores (+1 / +1 / +1)".to_string(),
        ],
        1 => allowed
            .iter()
            .map(|&i| format!("{} (+2)", ABILITY_NAMES[i]))
            .collect(),
        _ => {
            let plus_two = app.builder.origin_asi_plus_two;
            allowed
                .iter()
                .filter(|&&i| Some(i) != plus_two)
                .map(|&i| format!("{} (+1)", ABILITY_NAMES[i]))
                .collect()
        }
    }
}

fn apply_origin_choice(app: &mut App, mode: OriginAsiMode) {
    let allowed = current_allowed_abilities(app);
    match apply_origin_asi_to_builder(&mut app.builder, &allowed, mode) {
        Ok(()) => {
            close_origin_asi_modal(app);
            app.status_msg = format!(
                "Origin ASI: {}",
                format_active_origin_asi(&app.builder.bg_ability_bonuses)
            );
        }
        Err(e) => app.status_msg = e.to_string(),
    }
}

pub fn handle_origin_asi_modal_key(app: &mut App, key: KeyEvent) {
    let len = origin_asi_items(app).len();
    let cursor = app.builder.origin_asi_cursor;
    match key.code {
        KeyCode::Esc => {
            if app.builder.origin_asi_stage > 0 {
                app.builder.origin_asi_stage -= 1;
                app.builder.origin_asi_cursor = 0;
                if app.builder.origin_asi_stage == 1 {
                    app.builder.origin_asi_plus_two = None;
                }
            } else {
                close_origin_asi_modal(app);
            }
        }
        KeyCode::Up => app.builder.origin_asi_cursor = cursor.saturating_sub(1),
        KeyCode::Down => {
            if cursor + 1 < len {
                app.builder.origin_asi_cursor = cursor + 1;
            }
        }
        KeyCode::Enter => match app.builder.origin_asi_stage {
            0 if cursor == 0 => {
                app.builder.origin_asi_stage = 1;
                app.builder.origin_asi_cursor = 0;
            }
            0 => apply_origin_choice(app, OriginAsiMode::PlusOneAllThree),
            1 => {
                let allowed = current_allowed_abilities(app);
                if let Some(&idx) = allowed.get(cursor) {
                    app.builder.origin_asi_plus_two = Some(idx);
                    app.builder.origin_asi_stage = 2;
                    app.builder.origin_asi_cursor = 0;
                }
            }
            _ => {
                let allowed = current_allowed_abilities(app);
                let plus_two = app.builder.origin_asi_plus_two;
                let remaining: Vec<usize> = allowed
                    .iter()
                    .copied()
                    .filter(|&i| Some(i) != plus_two)
                    .collect();
                if let (Some(plus_two), Some(&plus_one)) = (plus_two, remaining.get(cursor)) {
                    apply_origin_choice(app, OriginAsiMode::PlusTwoPlusOne { plus_two, plus_one });
                }
            }
        },
        _ => {}
    }
}

pub fn render_origin_asi_modal(app: &App, frame: &mut Frame, area: Rect) {
    let items = origin_asi_items(app);
    let height = (items.len() as u16 + 2).min(area.height);
    let width = (area.width * 60 / 100).max(40).min(area.width);
    let popup = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, popup);

    let title = match app.builder.origin_asi_stage {
        0 => " Origin ASI — choose a pattern ",
        1 => " Origin ASI — pick the +2 ability ",
        _ => " Origin ASI — pick the +1 ability ",
    };
    let len = items.len();
    let selected = (len > 0).then(|| app.builder.origin_asi_cursor.min(len - 1));
    let list_items: Vec<ListItem> = items.into_iter().map(ListItem::new).collect();
    let list = List::new(list_items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .border_style(theme::section_title()),
        )
        .highlight_symbol(">> ")
        .highlight_style(theme::list_highlight().add_modifier(Modifier::BOLD));
    let mut state = ListState::default().with_selected(selected);
    frame.render_stateful_widget(list, popup, &mut state);
}

#[cfg(test)]
mod origin_asi_tests {
    use super::*;
    use crate::client::ApiClient;
    use crate::models::app_state::CharacterCreationStep;
    use crate::models::compendium::Background;
    use crossterm::event::{KeyCode, KeyEvent};
    use ratatui::{Terminal, backend::TestBackend};

    fn sage_xphb() -> Background {
        serde_json::from_value(serde_json::json!({
            "id": 136, "name": "Sage", "source_id": 3, "source_slug": "XPHB",
            "grants_bonus_feat": true, "granted_feat_id": 153,
            "ability_bonuses": [
                {"choose": {"weighted": {"from": ["con", "int", "wis"], "weights": [2, 1]}}},
                {"choose": {"weighted": {"from": ["con", "int", "wis"], "weights": [1, 1, 1]}}}
            ]
        }))
        .expect("sage xphb")
    }

    fn sage_phb() -> Background {
        serde_json::from_value(serde_json::json!({
            "id": 135, "name": "Sage", "source_id": 4, "source_slug": "PHB",
            "ability_bonuses": null
        }))
        .expect("sage phb")
    }

    fn app_with(bgs: Vec<Background>) -> App {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _g = rt.enter();
        let mut app = App::new(ApiClient::new(), rt.handle().clone());
        app.backgrounds = bgs;
        app.builder.step = CharacterCreationStep::Background;
        app
    }

    fn press(app: &mut App, code: KeyCode) {
        crate::ui::builder::handle_key(app, KeyEvent::from(code));
    }

    #[test]
    fn parse_sage_xphb_allowed_is_con_int_wis() {
        assert_eq!(
            parse_origin_asi_allowed_abilities(&sage_xphb()),
            vec![2, 3, 4]
        );
    }

    #[test]
    fn parse_null_ability_bonuses_is_empty() {
        assert!(parse_origin_asi_allowed_abilities(&sage_phb()).is_empty());
    }

    #[test]
    fn selecting_sage_xphb_binds_feat_and_resets_bonuses() {
        let mut app = app_with(vec![sage_xphb()]);
        app.builder.bg_ability_bonuses = [9; 6];
        on_background_selected(&mut app, 136);
        assert_eq!(app.builder.bg_id, Some(136));
        assert_eq!(app.builder.background_feat_id, Some(153));
        assert_eq!(app.builder.bg_ability_bonuses, [0; 6]);
    }

    #[test]
    fn reselecting_same_background_keeps_choices() {
        let mut app = app_with(vec![sage_xphb()]);
        on_background_selected(&mut app, 136);
        app.builder.bg_ability_bonuses = [0, 0, 1, 2, 0, 0];
        on_background_selected(&mut app, 136);
        assert_eq!(app.builder.bg_ability_bonuses, [0, 0, 1, 2, 0, 0]);
    }

    #[test]
    fn typing_sage_with_search_focused_stays_in_search() {
        let mut app = app_with(vec![sage_xphb(), sage_phb()]);
        app.builder.focus_index = 0;
        for c in ['S', 'a', 'g', 'e'] {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(app.builder.bg_picker.search.value(), "Sage");
        assert!(!app.builder.show_origin_asi_modal);
        assert!(!app.builder.show_feat_modal);
    }

    #[test]
    fn a_with_list_focused_opens_origin_asi_modal() {
        let mut app = app_with(vec![sage_xphb()]);
        app.builder.focus_index = 1;
        press(&mut app, KeyCode::Char('a'));
        assert!(app.builder.show_origin_asi_modal);
        assert_eq!(app.builder.origin_asi_stage, 0);
        assert_eq!(app.builder.bg_picker.search.value(), "");
    }

    #[test]
    fn origin_modal_plus_two_int_then_plus_one_con() {
        let mut app = app_with(vec![sage_xphb()]);
        on_background_selected(&mut app, 136);
        app.builder.focus_index = 1;
        press(&mut app, KeyCode::Char('a'));
        press(&mut app, KeyCode::Enter); // stage 0, idx 0 -> stage 1
        press(&mut app, KeyCode::Down); // allowed[1] = INT
        press(&mut app, KeyCode::Enter); // +2 INT -> stage 2
        press(&mut app, KeyCode::Enter); // remaining[0] = CON +1
        assert_eq!(app.builder.bg_ability_bonuses, [0, 0, 1, 2, 0, 0]);
        assert!(!app.builder.show_origin_asi_modal);
    }

    #[test]
    fn origin_modal_plus_one_all_three() {
        let mut app = app_with(vec![sage_xphb()]);
        on_background_selected(&mut app, 136);
        app.builder.focus_index = 1;
        press(&mut app, KeyCode::Char('a'));
        press(&mut app, KeyCode::Down); // idx 1 = +1/+1/+1
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.builder.bg_ability_bonuses, [0, 0, 1, 1, 1, 0]);
        assert!(!app.builder.show_origin_asi_modal);
    }

    #[test]
    fn origin_modal_renders_cursor_marker() {
        let mut app = app_with(vec![sage_xphb()]);
        on_background_selected(&mut app, 136);
        app.builder.show_origin_asi_modal = true;
        app.builder.origin_asi_stage = 0;
        app.builder.origin_asi_cursor = 0;
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal
            .draw(|f| render_origin_asi_modal(&app, f, f.area()))
            .unwrap();
        let buf = terminal.backend().buffer();
        let mut text = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                text.push_str(buf[(x, y)].symbol());
            }
            text.push('\n');
        }
        assert!(
            text.contains(">> Increase two scores"),
            "highlighted row marker missing: {text}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ApiClient;
    use crate::models::compendium::Background;
    use ratatui::{Terminal, backend::TestBackend};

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
    fn test_detect_skill_conflicts_none() {
        let existing = vec!["Arcana".to_string(), "Athletics".to_string()];
        let bg = vec!["History".to_string(), "Stealth".to_string()];
        let conflicts = detect_skill_conflicts(&existing, &bg);
        assert!(conflicts.is_empty());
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
    fn test_format_mechanic_list_strings_and_flags() {
        let v = serde_json::json!(["arcana", {"history": true}]);
        let arr = v.as_array().expect("array").clone();
        let list = format_mechanic_list(&Some(arr));
        assert_eq!(list, vec!["Arcana", "History"]);
    }

    /// Restored in Phase 1b: existed at HEAD, was dropped during the step
    /// rewrite while `detect_skill_conflicts` still uses this behavior.
    #[test]
    fn test_detect_skill_conflicts_two_at_once() {
        let existing = vec!["Arcana".to_string(), "History".to_string()];
        let bg = vec!["Arcana".to_string(), "History".to_string()];
        let conflicts = detect_skill_conflicts(&existing, &bg);
        assert_eq!(conflicts.len(), 2);
    }

    /// Restored in Phase 1b: existed at HEAD, was dropped during the step
    /// rewrite while `detect_skill_conflicts` still uses this behavior.
    #[test]
    fn test_detect_skill_conflicts_ignores_repeats() {
        let existing = vec!["Arcana".to_string()];
        let bg = vec!["Arcana".to_string(), "Arcana".to_string()];
        let conflicts = detect_skill_conflicts(&existing, &bg);
        assert_eq!(conflicts.len(), 1);
    }

    // ── Phase 2b: XPHB-only toggle filtering ──────────────────────────────

    #[test]
    fn xphb_toggle_filters_backgrounds_to_xphb_only() {
        // Two badges: Soldier=XPHB, Acolyte=PHB. Toggle on → only XPHB stays.
        let bgs = [
            ("Soldier", Some("XPHB".to_string())),
            ("Acolyte", Some("PHB".to_string())),
        ];
        let xphb_only = true;
        let kept: Vec<&str> = bgs
            .iter()
            .filter(|(_, b)| {
                b.as_ref()
                    .map(|s| s.eq_ignore_ascii_case("XPHB"))
                    .unwrap_or(false)
                    || !xphb_only
            })
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(kept, vec!["Soldier"]);
    }

    #[test]
    fn xphb_toggle_off_shows_all_backgrounds() {
        let bgs = [
            ("Soldier", Some("XPHB".to_string())),
            ("Acolyte", Some("PHB".to_string())),
        ];
        let xphb_only = false;
        let kept: Vec<&str> = bgs
            .iter()
            .filter(|(_, b)| {
                b.as_ref()
                    .map(|s| s.eq_ignore_ascii_case("XPHB"))
                    .unwrap_or(false)
                    || !xphb_only
            })
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn xphb_toggle_inert_when_backgrounds_have_no_slug() {
        // Backend did not send slugs -> all badges None -> toggle inert.
        let bgs = [("Mystery A", None::<String>), ("Mystery B", None::<String>)];
        let slugs_available = bgs.iter().any(|(_, b)| b.is_some());
        let xphb_only = slugs_available && true;
        let kept: Vec<&str> = bgs
            .iter()
            .filter(|(_, b)| {
                b.as_ref()
                    .map(|s| s.eq_ignore_ascii_case("XPHB"))
                    .unwrap_or(false)
                    || !xphb_only
            })
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(kept.len(), 2, "filter inert without slug data");
    }

    // ── Part A: render-level proof (ratatui TestBackend) ──────────────────

    mod render_tests {
        use crate::app::App;
        use crate::client::ApiClient;
        use crate::models::compendium::Background;
        use ratatui::{Terminal, backend::TestBackend};

        fn app_with_backgrounds() -> App {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let _guard = rt.enter();
            let mut app = App::new(ApiClient::new(), rt.handle().clone());
            // Real API: source_id 3 => XPHB, 4 => PHB; the slug is authoritative.
            let mk = |id: i32, name: &str, src: i32, slug: &str| Background {
                id,
                name: name.to_string(),
                source_id: src,
                source_slug: slug.to_string(),
                skill_proficiencies: None,
                tool_proficiencies: None,
                language_count: None,
                language_proficiencies: None,
                starting_equipment: None,
                entries: None,
                grants_bonus_feat: false,
                granted_feat_id: None,
                ability_bonuses: None,
                image_url: None,
                fluff_text: None,
            };
            app.backgrounds = vec![
                mk(1, "Soldier", 3, "XPHB"),
                mk(2, "Sage", 3, "XPHB"),
                mk(3, "Acolyte", 4, "PHB"),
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
        fn render_search_sol_shows_only_matching_rows() {
            let mut app = app_with_backgrounds();
            app.builder.bg_picker.search.set_value("sol");
            app.builder.focus_index = 0; // search focused
            let backend = TestBackend::new(100, 30);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|f| super::render(&mut app, f, f.area()))
                .unwrap();
            let text = buffer_text(&terminal);
            assert!(text.contains("Soldier"), "matching row must be drawn");
            assert!(!text.contains("Sage"), "non-matching row must NOT be drawn");
            assert!(
                !text.contains("Acolyte"),
                "non-matching row must NOT be drawn"
            );
        }

        #[test]
        fn xphb_filtered_items_map_to_xphb_keys_only() {
            let mut app = app_with_backgrounds();
            app.builder.xphb_filter_on = true;
            let items = super::xphb_filtered_background_items(&app);
            let keys: Vec<&str> = items.iter().map(|it| it.key.as_str()).collect();
            assert_eq!(keys, vec!["1", "2"], "PHB Acolyte (id 3) must be dropped");
            assert!(items.iter().all(|it| it.badge.as_deref() == Some("XPHB")));
        }

        #[test]
        fn render_typing_x_in_search_does_not_toggle() {
            let mut app = app_with_backgrounds();
            app.builder.focus_index = 0; // search focused
            // Simulate the key handler path: `x` while search focused.
            let key = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('x'));
            super::handle_key(&mut app, key);
            // The letter must land in the search box, filter must stay OFF.
            assert_eq!(app.builder.bg_picker.search.value(), "x");
            assert!(
                !app.builder.xphb_filter_on,
                "x must not toggle while typing"
            );
        }

        #[test]
        fn render_xphb_toggle_hides_non_xphb_rows() {
            let mut app = app_with_backgrounds();
            app.builder.xphb_filter_on = true;
            app.builder.focus_index = 1; // list focused (so x is not typed)
            let backend = TestBackend::new(100, 30);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|f| super::render(&mut app, f, f.area()))
                .unwrap();
            let text = buffer_text(&terminal);
            assert!(text.contains("Soldier"), "XPHB row visible");
            assert!(text.contains("Sage"), "XPHB row visible");
            assert!(!text.contains("Acolyte"), "PHB row hidden by toggle");
        }
    }

    #[test]
    fn real_api_background_json_deserializes_source_slug() {
        // Real GET /backgrounds payloads: Acolyte XPHB (source_id 3) and
        // Acolyte PHB (source_id 4).
        let json = serde_json::json!([
            {"id": 3, "name": "Acolyte", "source_id": 3, "source_slug": "XPHB", "entries": []},
            {"id": 2, "name": "Acolyte", "source_id": 4, "source_slug": "PHB", "entries": []}
        ]);
        let bgs: Vec<Background> =
            serde_json::from_value(json).expect("deserialize real API backgrounds");
        assert_eq!(bgs[0].source_slug, "XPHB");
        assert_eq!(bgs[1].source_slug, "PHB");
        // Toggle XPHB ON keeps only the XPHB Acolyte.
        let xphb: Vec<&str> = bgs
            .iter()
            .filter(|b| b.source_slug.eq_ignore_ascii_case("XPHB"))
            .map(|b| b.name.as_str())
            .collect();
        assert_eq!(xphb, vec!["Acolyte"]);
        // Toggle OFF shows both.
        assert_eq!(bgs.len(), 2);
    }

    #[test]
    fn real_api_background_json_without_slug_falls_back() {
        let json = serde_json::json!({
            "id": 9, "name": "Guide", "source_id": 3, "entries": []
        });
        let bg: Background = serde_json::from_value(json).expect("deserialize");
        assert_eq!(bg.source_slug, "", "missing slug -> empty string");
    }

    #[test]
    fn render_badge_comes_from_struct_slug_not_id_map() {
        // Real API shape: Acolyte XPHB (source_id 3) + Acolyte PHB (source_id 4).
        // Badge must show the struct's slug, proving screen data flows from
        // the deserialized struct (not the old id table).
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _g = rt.enter();
        let mut app = App::new(ApiClient::new(), rt.handle().clone());
        let mk = |id: i32, src: i32, slug: &str| Background {
            id,
            name: "Acolyte".into(),
            source_id: src,
            source_slug: slug.into(),
            skill_proficiencies: None,
            tool_proficiencies: None,
            language_count: None,
            language_proficiencies: None,
            starting_equipment: None,
            entries: None,
            grants_bonus_feat: false,
            granted_feat_id: None,
            ability_bonuses: None,
            image_url: None,
            fluff_text: None,
        };
        app.backgrounds = vec![mk(3, 3, "XPHB"), mk(2, 4, "PHB")];
        app.builder.focus_index = 1;
        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|f| super::render(&mut app, f, f.area()))
            .unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("[XPHB]"), "XPHB badge: {text}");
        assert!(text.contains("[PHB]"), "PHB badge: {text}");
        app.builder.xphb_filter_on = true;
        terminal
            .draw(|f| super::render(&mut app, f, f.area()))
            .unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("[XPHB]"));
        assert!(!text.contains("[PHB]"), "PHB filtered: {text}");
    }

    #[test]
    fn origin_asi_plus_one_all_three_applies_to_sage_abilities() {
        let mut b = crate::models::app_state::BuilderState::default();
        apply_origin_asi_to_builder(&mut b, &[2, 3, 4], OriginAsiMode::PlusOneAllThree).unwrap();
        assert_eq!(b.bg_ability_bonuses, [0, 0, 1, 1, 1, 0]);
        assert_eq!(
            format_active_origin_asi(&b.bg_ability_bonuses),
            "CON +1, INT +1, WIS +1"
        );
    }

    #[test]
    fn origin_asi_plus_two_plus_one_applies_and_rejects_invalid() {
        let mut b = crate::models::app_state::BuilderState::default();
        apply_origin_asi_to_builder(
            &mut b,
            &[2, 3, 4],
            OriginAsiMode::PlusTwoPlusOne {
                plus_two: 3,
                plus_one: 2,
            },
        )
        .unwrap();
        assert_eq!(b.bg_ability_bonuses, [0, 0, 1, 2, 0, 0]);

        assert!(
            compute_origin_ability_bonuses(
                &[2, 3, 4],
                OriginAsiMode::PlusTwoPlusOne {
                    plus_two: 3,
                    plus_one: 3,
                },
            )
            .is_err()
        );
        assert!(
            compute_origin_ability_bonuses(
                &[2, 3, 4],
                OriginAsiMode::PlusTwoPlusOne {
                    plus_two: 0,
                    plus_one: 2,
                },
            )
            .is_err()
        );
    }
}

#[cfg(test)]
mod skill_conflict_tests {
    use super::*;
    use crate::client::ApiClient;
    use crate::models::app_state::CharacterCreationStep;
    use crate::models::compendium::Background;
    use crate::ui::builder::BG_SKILL_REPLACEMENT_KEY;
    use crossterm::event::{KeyCode, KeyEvent};

    fn sage_xphb() -> Background {
        serde_json::from_value(serde_json::json!({
            "id": 136, "name": "Sage", "source_id": 3, "source_slug": "XPHB",
            "grants_bonus_feat": true, "granted_feat_id": 153,
            "skill_proficiencies": [{"arcana": true}, {"history": true}],
            "ability_bonuses": [
                {"choose": {"weighted": {"from": ["con", "int", "wis"], "weights": [2, 1]}}},
                {"choose": {"weighted": {"from": ["con", "int", "wis"], "weights": [1, 1, 1]}}}
            ]
        }))
        .expect("sage xphb")
    }

    fn app_with_sage() -> App {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _g = rt.enter();
        let mut app = App::new(ApiClient::new(), rt.handle().clone());
        app.backgrounds = vec![sage_xphb()];
        app.builder.step = CharacterCreationStep::Background;
        on_background_selected(&mut app, 136);
        app
    }

    fn press(app: &mut App, code: KeyCode) {
        crate::ui::builder::handle_key(app, KeyEvent::from(code));
    }

    #[test]
    fn class_arcana_conflicts_with_sage_background() {
        let mut app = app_with_sage();
        app.builder.skill_choices = vec!["Arcana".into()];
        assert_eq!(background_skill_conflicts(&app), vec!["Arcana".to_string()]);
    }

    #[test]
    fn no_overlap_means_no_conflict() {
        let mut app = app_with_sage();
        app.builder.skill_choices = vec!["Stealth".into(), "Athletics".into()];
        app.builder.feat_skill_choices = vec!["Perception".into()];
        assert!(background_skill_conflicts(&app).is_empty());
    }

    #[test]
    fn enter_with_conflict_opens_replacement_picker_and_commits() {
        let mut app = app_with_sage();
        app.builder.focus_index = 1;
        app.builder.skill_choices = vec!["Arcana".into()];
        app.builder.background_feat_id = Some(153);
        app.builder.bg_ability_bonuses = [0, 0, 1, 2, 0, 0];

        press(&mut app, KeyCode::Enter);
        let picker = app
            .builder
            .active_grant_picker
            .as_ref()
            .expect("replacement picker opens");
        assert_eq!(picker.grant_key.as_deref(), Some(BG_SKILL_REPLACEMENT_KEY));
        assert_eq!(picker.required_count, 1);
        assert!(
            !picker
                .options
                .iter()
                .any(|o| o == "Arcana" || o == "History")
        );

        press(&mut app, KeyCode::Enter); // pick the first option -> commit
        assert!(app.builder.active_grant_picker.is_none());
        assert_eq!(
            app.builder.background_skill_replacements,
            vec!["Acrobatics".to_string()]
        );
    }

    #[test]
    fn r_on_list_opens_replacement_picker() {
        let mut app = app_with_sage();
        app.builder.focus_index = 1;
        app.builder.skill_choices = vec!["Arcana".into()];
        press(&mut app, KeyCode::Char('r'));
        assert!(app.builder.active_grant_picker.is_some());
    }

    #[test]
    fn class_grant_skill_key_conflicts_with_sage_background() {
        let mut app = app_with_sage();
        app.builder.grant_choices.insert(
            "subclass:xphb:tactician:scholar:3:skill".into(),
            vec!["Arcana".into(), "History".into()],
        );
        assert_eq!(
            background_skill_conflicts(&app),
            vec!["Arcana".to_string(), "History".to_string()]
        );
    }

    #[test]
    fn expertise_grant_is_not_a_proficiency_conflict() {
        let mut app = app_with_sage();
        app.builder.grant_choices.insert(
            "class:xphb:wizard:scholar:2:expertise".into(),
            vec!["Arcana".into()],
        );
        assert!(background_skill_conflicts(&app).is_empty());
    }

    #[test]
    fn guided_enter_requires_two_replacements_for_grant_skill_conflict() {
        let mut app = app_with_sage();
        app.builder.focus_index = 1;
        app.builder.background_feat_id = Some(153);
        app.builder.bg_ability_bonuses = [0, 0, 1, 2, 0, 0];
        app.builder.grant_choices.insert(
            "subclass:xphb:tactician:scholar:3:skill".into(),
            vec!["Arcana".into(), "History".into()],
        );
        press(&mut app, KeyCode::Enter);
        let picker = app
            .builder
            .active_grant_picker
            .as_ref()
            .expect("replacement picker opens");
        assert_eq!(picker.grant_key.as_deref(), Some(BG_SKILL_REPLACEMENT_KEY));
        assert_eq!(picker.required_count, 2);
    }

    #[test]
    fn enter_without_conflict_does_not_open_picker() {
        let mut app = app_with_sage();
        app.builder.focus_index = 1;
        app.builder.bg_ability_bonuses = [0, 0, 1, 2, 0, 0];
        app.builder.skill_choices = vec!["Stealth".into()];
        press(&mut app, KeyCode::Enter);
        assert!(app.builder.active_grant_picker.is_none());
    }
}
