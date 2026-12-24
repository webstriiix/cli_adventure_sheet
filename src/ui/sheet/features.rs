use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::app::ui_state::FeaturesSubTab;
use crate::app::{App, Click};
use crate::models::features::Feature;
use adventure_sheet_core::ClassFeatureSection;

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let chunks = Layout::vertical([
        Constraint::Length(2), // Nav bar
        Constraint::Min(0),    // Content
    ])
    .split(area);

    render_nav_bar(app, frame, chunks[0]);

    app.mouse.page.set(chunks[1]);
    match app.features_sub_tab {
        FeaturesSubTab::All => render_all(app, frame, chunks[1]),
        FeaturesSubTab::ClassFeatures => render_class_features(app, frame, chunks[1]),
        FeaturesSubTab::SpeciesTraits => render_species_traits(app, frame, chunks[1]),
        FeaturesSubTab::Feats => render_feats(app, frame, chunks[1]),
        FeaturesSubTab::Background => {
            crate::ui::sheet::background_info::render(app, frame, chunks[1])
        }
    }
}

fn render_nav_bar(app: &App, frame: &mut Frame, area: Rect) {
    let tabs = vec![
        (FeaturesSubTab::All, " All "),
        (FeaturesSubTab::ClassFeatures, " Class Features "),
        (FeaturesSubTab::SpeciesTraits, " Species Traits "),
        (FeaturesSubTab::Feats, " Feats "),
        (FeaturesSubTab::Background, " Background "),
    ];

    let mut line = Vec::new();
    line.push(Span::raw("   ")); // padding

    let mut spots = vec![(3, None)];
    for (idx, (tab, label)) in tabs.into_iter().enumerate() {
        spots.extend([(label.len(), Some(Click::FeaturesTab(tab))), (3, None)]);
        let style = if app.features_sub_tab == tab {
            Style::default()
                .bg(Color::White)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        line.push(Span::styled(label, style));
        if idx < 4 {
            line.push(Span::raw(" | "));
        }
    }

    let p = Paragraph::new(Line::from(line));
    frame.render_widget(p, area);
    app.mouse.add_line(area, spots);
}

/// Per-class sections to render. Falls back to the legacy single-class lists
/// when no per-class sections were built.
fn class_sections(app: &App) -> Vec<ClassFeatureSection> {
    if !app.char_class_sections.is_empty() {
        return app.char_class_sections.clone();
    }
    if app.char_class_features.is_empty() && app.char_subclass_features.is_empty() {
        return Vec::new();
    }
    vec![ClassFeatureSection {
        class_name: app.char_class_name.clone(),
        class_level: app.active_total_level.unwrap_or(1),
        subclass_name: app.char_subclass_name.clone(),
        features: app.char_class_features.clone(),
        subclass_features: app.char_subclass_features.clone(),
    }]
}

/// Subclass display name for a section's subclass feature, e.g. `Sculpt Spells - Evoker`.
fn subclass_display_name(name: &str, subclass: &str) -> String {
    if subclass.is_empty() {
        name.to_string()
    } else {
        format!("{} - {}", name, subclass)
    }
}

/// The temporary hit points a feature gives, e.g. "  8 temp HP".
fn temp_hp_span(app: &App, text: &str) -> Span<'static> {
    match app.temp_hp_label(text) {
        Some(label) => Span::styled(
            format!("  {label}"),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        ),
        None => Span::raw(""),
    }
}

fn render_all(app: &mut App, frame: &mut Frame, area: Rect) {
    let sections = class_sections(app);
    let has_features = sections
        .iter()
        .any(|s| !s.features.is_empty() || !s.subclass_features.is_empty());
    let has_traits = !app.char_race_traits.is_empty();
    let has_feats = !app.char_feats.is_empty();

    // Every subclass the character has, e.g. "Evoker (Wizard), Scholar (Tactician)".
    let subclass_list = sections
        .iter()
        .filter(|s| !s.subclass_name.is_empty())
        .map(|s| format!("{} ({})", s.subclass_name, s.class_name))
        .collect::<Vec<_>>()
        .join(", ");

    if !has_features && !has_traits && !has_feats {
        let msg = "  No features or traits.\n\n  Features will appear here as they are gained.";
        let subclass_line = if !subclass_list.is_empty() {
            format!("  Subclass: {}\n\n", subclass_list)
        } else {
            String::new()
        };
        let full = format!("{}{}", subclass_line, msg);
        let text = Paragraph::new(full).style(Style::default().fg(Color::DarkGray));
        frame.render_widget(text, area);
        return;
    }

    let mut total_lines: Vec<Line> = Vec::new();

    // Subclass banner
    if !subclass_list.is_empty() {
        total_lines.push(Line::from(vec![
            Span::styled("  Subclass: ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                subclass_list,
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        total_lines.push(Line::from(""));
    }

    // === CLASS FEATURES (names only, merged with subclass), one block per class ===
    for section in &sections {
        if section.features.is_empty() && section.subclass_features.is_empty() {
            continue;
        }
        total_lines.push(Line::from(Span::styled(
            format!(
                "  ── {} {} Features ──",
                section.class_name, section.class_level
            ),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));

        // Collect and sort all features by level
        let mut all_feat_items: Vec<(String, i32, String)> = Vec::new();
        for f in &section.features {
            all_feat_items.push((
                f.name.clone(),
                f.level,
                extract_class_feature_text(&f.entries),
            ));
        }
        for f in &section.subclass_features {
            all_feat_items.push((
                subclass_display_name(&f.name, &section.subclass_name),
                f.level,
                extract_class_feature_text(&f.entries),
            ));
        }
        all_feat_items.sort_by_key(|(_, level, _)| *level);

        for (name, level, text) in &all_feat_items {
            total_lines.push(Line::from(vec![
                Span::raw("    • "),
                Span::styled(
                    format!("{} (Lv {})", name, level),
                    Style::default().fg(Color::White),
                ),
                temp_hp_span(app, text),
            ]));
        }
        total_lines.push(Line::from(""));
    }

    // === SPECIES TRAITS (names only) ===
    if has_traits {
        total_lines.push(Line::from(Span::styled(
            format!("  ── {} Species Traits ──", app.char_race_name),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));
        for (name, text) in &app.char_race_traits {
            total_lines.push(Line::from(vec![
                Span::raw("    • "),
                Span::styled(name.clone(), Style::default().fg(Color::White)),
                temp_hp_span(app, text),
            ]));
        }
        total_lines.push(Line::from(""));
    }

    // === FEATS ===
    if has_feats {
        total_lines.push(Line::from(Span::styled(
            "  ── Feats ──",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));
        for feat in &app.char_feats {
            let name = app.feat_name(feat.feat_id);
            let level = feat
                .gained_at_level
                .map(|l| format!(" (Lv {})", l))
                .unwrap_or_default();
            total_lines.push(Line::from(vec![
                Span::raw("    • "),
                Span::styled(
                    format!("{}{}", name, level),
                    Style::default().fg(Color::White),
                ),
                temp_hp_span(app, &get_feat_desc(app, feat.feat_id)),
            ]));
        }
    }

    let p = Paragraph::new(total_lines)
        .wrap(ratatui::widgets::Wrap { trim: false })
        .scroll((app.content_scroll as u16, 0));
    frame.render_widget(p, area);
}

fn render_class_features(app: &mut App, frame: &mut Frame, area: Rect) {
    let sections = class_sections(app);
    let has_any = sections
        .iter()
        .any(|s| !s.features.is_empty() || !s.subclass_features.is_empty());
    if !has_any {
        let msg = "  No class features found.\n  Make sure the class data has been imported.";
        frame.render_widget(
            Paragraph::new(msg).style(Style::default().fg(Color::DarkGray)),
            area,
        );
        return;
    }

    let mut total_lines: Vec<Line> = Vec::new();

    for section in &sections {
        if section.features.is_empty() && section.subclass_features.is_empty() {
            continue;
        }
        if !total_lines.is_empty() {
            total_lines.push(Line::from(""));
        }

        // Section header
        total_lines.push(Line::from(Span::styled(
            format!(
                "  === {} {} FEATURES ===",
                section.class_name.to_uppercase(),
                section.class_level
            ),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));
        total_lines.push(Line::from(""));

        // Collect all features with their source info and description text
        let mut all_features: Vec<(String, i32, Option<Feature>, String)> = Vec::new();

        for f in &section.features {
            let feature = f.interpret();
            all_features.push((
                f.name.clone(),
                f.level,
                Some(feature),
                extract_class_feature_text(&f.entries),
            ));
        }

        for f in &section.subclass_features {
            all_features.push((
                subclass_display_name(&f.name, &section.subclass_name),
                f.level,
                None,
                extract_class_feature_text(&f.entries),
            ));
        }

        // Sort by level
        all_features.sort_by_key(|(_, level, _, _)| *level);

        for (name, level, feature_opt, entries_text) in &all_features {
            let mut header_spans = vec![Span::styled(
                format!("* {} • Lv {}", name, level),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )];
            if let Some(feature) = feature_opt
                && let Some((label, color)) = feature_badge(feature)
            {
                header_spans.push(Span::raw(" "));
                header_spans.push(Span::styled(
                    label,
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ));
            }
            header_spans.push(temp_hp_span(app, entries_text));
            total_lines.push(Line::from(header_spans));

            if !entries_text.is_empty() {
                total_lines.extend(desc_to_lines(entries_text, "  "));
            } else {
                total_lines.push(Line::from(Span::styled(
                    "  (No description available from compendium)",
                    Style::default().fg(Color::DarkGray),
                )));
            }
            total_lines.push(Line::from("")); // spacing
        }
    }

    let p = Paragraph::new(total_lines)
        .wrap(ratatui::widgets::Wrap { trim: false })
        .scroll((app.content_scroll as u16, 0));
    frame.render_widget(p, area);
}

/// Innate spell slot granted by a species lineage at a given character level.
///
/// Returns `None` when the lineage grants nothing at that level.
fn lineage_spell_at(
    lineage: &crate::models::CharacterRaceLineageResponse,
    level: u8,
) -> Option<String> {
    let spell = lineage.spell_data.as_ref();
    let text = match level {
        1 => lineage.level_1_benefit.as_deref().or_else(|| {
            spell
                .and_then(|s| s.get("cantrip"))
                .and_then(|v| v.as_str())
        })?,
        3 => lineage.level_3_benefit.as_deref().or_else(|| {
            spell
                .and_then(|s| s.get("level_3_spell"))
                .and_then(|v| v.as_str())
        })?,
        5 => lineage.level_5_benefit.as_deref().or_else(|| {
            spell
                .and_then(|s| s.get("level_5_spell"))
                .and_then(|v| v.as_str())
        })?,
        _ => return None,
    };
    let cleaned = crate::utils::clean_5etools_markup(text);
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

/// Pretty-print an ability code (`int`) as `Intelligence (INT)`.
fn ability_display(code: &str) -> String {
    let name = match code.to_ascii_lowercase().as_str() {
        "int" => "Intelligence",
        "wis" => "Wisdom",
        "cha" => "Charisma",
        other => return other.to_string(),
    };
    format!("{} ({})", name, code.to_ascii_uppercase())
}

fn render_species_traits(app: &mut App, frame: &mut Frame, area: Rect) {
    let mut total_lines: Vec<Line> = Vec::new();

    // ── Active Lineage card ──────────────────────────────────────────────────
    let char_level = app.active_total_level.unwrap_or(1);

    if let Some(lin) = app.char_race_lineage.clone() {
        let title = if lin.lineage_type.is_empty() {
            format!(" Active Lineage: {} ", lin.lineage_name)
        } else {
            format!(
                " Active Lineage: {} ({}) ",
                lin.lineage_name, lin.lineage_type
            )
        };
        total_lines.push(Line::from(Span::styled(
            format!("┌─{}─", title),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )));

        // Spellcasting ability
        match &lin.spellcasting_ability {
            Some(ability) => total_lines.push(Line::from(vec![
                Span::styled(
                    "│ • Spellcasting Ability : ",
                    Style::default().fg(Color::Cyan),
                ),
                Span::styled(
                    ability_display(ability),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                ),
            ])),
            None => total_lines.push(Line::from(Span::styled(
                "│ • Spellcasting Ability : (none)",
                Style::default().fg(Color::DarkGray),
            ))),
        }

        // Innate spells by level
        let spell_levels = [1u8, 3, 5];
        if spell_levels
            .iter()
            .any(|l| lineage_spell_at(&lin, *l).is_some())
        {
            total_lines.push(Line::from(Span::styled(
                "│ • Lineage Spells (Innate):",
                Style::default().fg(Color::Cyan),
            )));
            for lvl in spell_levels {
                let Some(spell) = lineage_spell_at(&lin, lvl) else {
                    continue;
                };
                let unlocked = char_level >= i32::from(lvl);
                let status = if unlocked {
                    Span::styled("Unlocked ✓", Style::default().fg(Color::Green))
                } else {
                    Span::styled(
                        format!("Locked at Lvl {}", lvl),
                        Style::default().fg(Color::DarkGray),
                    )
                };
                let color = if unlocked {
                    Color::White
                } else {
                    Color::DarkGray
                };
                total_lines.push(Line::from(vec![
                    Span::styled(
                        format!("│   [Lvl {}] ", lvl),
                        Style::default().fg(Color::Cyan),
                    ),
                    Span::styled(spell, Style::default().fg(color)),
                    Span::styled("  (", Style::default().fg(Color::DarkGray)),
                    status,
                    Span::styled(")", Style::default().fg(Color::DarkGray)),
                ]));
            }
        }

        total_lines.push(Line::from(Span::styled(
            "└────────────────────────────────────────────────────────────────────────────",
            Style::default().fg(Color::Cyan),
        )));
        total_lines.push(Line::from(""));
    }

    if app.char_race_traits.is_empty() {
        total_lines.push(Line::from(Span::styled(
            "  No species traits found.\n  Make sure the race data has been imported.",
            Style::default().fg(Color::DarkGray),
        )));
        let p = Paragraph::new(total_lines)
            .wrap(ratatui::widgets::Wrap { trim: false })
            .scroll((app.content_scroll as u16, 0));
        frame.render_widget(p, area);
        return;
    }

    // Section header
    total_lines.push(Line::from(Span::styled(
        format!(
            "  === {} SPECIES TRAITS ===",
            app.char_race_name.to_uppercase()
        ),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    total_lines.push(Line::from(format!("  Size: {}", app.size_label())));
    total_lines.push(Line::from(""));

    let active_lineage_name = app.char_subrace_name.clone();
    for (name, desc) in &app.char_race_traits {
        // Flag the trait that the active lineage belongs to.
        let is_active_trait = !active_lineage_name.is_empty()
            && (name
                .to_lowercase()
                .contains(&active_lineage_name.to_lowercase())
                || active_lineage_name
                    .to_lowercase()
                    .contains(&name.to_lowercase()));

        let mut lines = vec![Line::from(vec![
            Span::styled(
                format!("* {}", name),
                Style::default()
                    .fg(if is_active_trait {
                        Color::Yellow
                    } else {
                        Color::Cyan
                    })
                    .add_modifier(Modifier::BOLD),
            ),
            if is_active_trait {
                Span::styled(
                    format!("  (Selected: {})", active_lineage_name),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                Span::raw("")
            },
            temp_hp_span(app, desc),
        ])];

        if !desc.is_empty() {
            lines.extend(desc_to_lines(desc, "  "));
        }
        lines.push(Line::from("")); // spacing

        total_lines.extend(lines);
    }

    let p = Paragraph::new(total_lines)
        .wrap(ratatui::widgets::Wrap { trim: false })
        .scroll((app.content_scroll as u16, 0));
    frame.render_widget(p, area);
}

fn render_feats(app: &mut App, frame: &mut Frame, area: Rect) {
    if app.char_feats.is_empty() {
        let msg = "  No feats yet.\n  Feats are gained at ASI milestones, from your background, or from your species.";
        frame.render_widget(
            Paragraph::new(msg).style(Style::default().fg(Color::DarkGray)),
            area,
        );
        return;
    }

    let mut total_lines: Vec<Line> = Vec::new();

    total_lines.push(Line::from(Span::styled(
        "  === FEATS ===",
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    total_lines.push(Line::from(""));

    for f in &app.char_feats {
        let title = app.feat_name(f.feat_id);
        let source = match f.source_type.as_str() {
            "background" => "Background",
            "race" | "species" => "Species",
            "level" => "Level-up",
            other => other,
        };
        let level_part = f
            .gained_at_level
            .map(|l| format!(" • Lv {}", l))
            .unwrap_or_default();

        let desc = get_feat_desc(app, f.feat_id);

        // Get badge from interpreter
        let badge = app
            .all_feats
            .iter()
            .find(|feat| feat.id == f.feat_id)
            .map(|feat| feature_badge(&feat.interpret()));

        let mut header_spans = vec![Span::styled(
            format!("* {} ({}{}) ", title, source, level_part),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )];
        if let Some(Some((label, color))) = badge {
            header_spans.push(Span::styled(
                label,
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ));
        }

        header_spans.push(temp_hp_span(app, &desc));
        let mut lines = vec![Line::from(header_spans)];

        if !desc.is_empty() {
            lines.extend(desc_to_lines(&desc, "  "));
        }

        // Show uses if applicable
        let max = f.uses_max.unwrap_or(0);
        if max > 0 {
            let rem = f.uses_remaining.unwrap_or(0);
            let recharge = f.recharge_on.as_deref().unwrap_or("?");
            lines.push(Line::from(Span::styled(
                format!("   | {}/{} uses • recharge on {}", rem, max, recharge),
                Style::default().fg(Color::DarkGray),
            )));
        }

        lines.push(Line::from("")); // spacing
        total_lines.extend(lines);
    }

    let p = Paragraph::new(total_lines)
        .wrap(ratatui::widgets::Wrap { trim: false })
        .scroll((app.content_scroll as u16, 0));
    frame.render_widget(p, area);
}

// ── Helpers ──────────────────────────────────────────────────────────────────

/// Map a [`Feature`] to a short label + colour for display in the sheet.
/// Returns `None` for [`Feature::StaticFeat`] (no badge needed).
fn feature_badge(feature: &Feature) -> Option<(&'static str, Color)> {
    match feature {
        Feature::Asi { .. } => Some(("[ASI]", Color::Magenta)),
        Feature::WeaponMastery { .. } => Some(("[WM]", Color::Yellow)),
        Feature::SkillChoice { .. } => Some(("[Skill]", Color::Green)),
        Feature::GrantsOriginFeat { .. } => Some(("[Feat]", Color::Cyan)),
        Feature::Choice { .. } => Some(("[Pick]", Color::LightBlue)),
        Feature::GrantsSpell { .. } => Some(("[Spell]", Color::LightBlue)),
        Feature::Spells { .. } => Some(("[Spell]", Color::LightBlue)),
        Feature::StaticFeat(_) => None,
    }
}

/// Word-wrap a string to `max_width` chars, returning lines with `indent` prefix.
fn wrap_text(text: &str, indent: &str, max_width: usize) -> Vec<String> {
    let usable = max_width.saturating_sub(indent.len());
    if text.len() <= usable {
        return vec![format!("{}{}", indent, text)];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.len() + 1 + word.len() <= usable {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(format!("{}{}", indent, current));
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(format!("{}{}", indent, current));
    }
    lines
}

/// Recursively extract readable text from a JSON entry value.
/// Delegates to the shared recursive parser [`crate::utils::clean_entry_to_lines`].
fn extract_entry_text(entry: &serde_json::Value, parts: &mut Vec<String>) {
    parts.extend(crate::utils::clean_entry_to_lines(entry));
}

/// Extract flat text from class feature entries (Vec<JsonValue>).
fn extract_class_feature_text(entries: &Option<Vec<serde_json::Value>>) -> String {
    let arr = match entries {
        Some(a) => a,
        None => return String::new(),
    };
    let mut parts: Vec<String> = Vec::new();
    for e in arr {
        extract_entry_text(e, &mut parts);
    }
    parts.join("\n")
}

fn get_feat_desc(app: &App, feat_id: i32) -> String {
    let feat_db = app.all_feats.iter().find(|f| f.id == feat_id);
    if let Some(f) = feat_db {
        if let Some(arr) = f.entries.as_array() {
            let mut parts: Vec<String> = Vec::new();
            for e in arr {
                extract_entry_text(e, &mut parts);
            }
            parts.join("\n")
        } else {
            String::new()
        }
    } else {
        String::new()
    }
}

/// Turn a raw description string into word-wrapped `Line` items, with `indent` prefix.
pub fn desc_to_lines<'a>(text: &str, indent: &str) -> Vec<Line<'a>> {
    const MAX_WIDTH: usize = 90;
    let mut lines = Vec::new();
    for raw_line in text.split('\n') {
        let raw_line = raw_line.trim_end();
        if raw_line.is_empty() {
            lines.push(Line::from(""));
        } else {
            for wrapped in wrap_text(raw_line, indent, MAX_WIDTH) {
                lines.push(Line::from(wrapped));
            }
        }
    }
    lines
}
