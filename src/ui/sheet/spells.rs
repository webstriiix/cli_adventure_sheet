use crate::app::{App, Click};
use crate::models::compendium::Spell;
use crate::utils::spell_info::{SpellCheck, spell_check, spell_effect};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Row, Table},
};

// ── Spell level tab labels ─────────────────────────────────────────────────
const LEVEL_TABS: &[&str] = &[
    "All", "- 0 -", "1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th", "9th",
];

/// (class name, ability modifier, spell attack, save DC)
type ClassStats = (String, i32, i32, i32);

/// One spell line, resolved before the table is built.
struct SpellRow<'a> {
    spell: &'a Spell,
    is_prepared: bool,
    always_prepared: bool,
    is_concentrating: bool,
    source: String,
    hit_dc: String,
    effect: String,
}

// ── Main render entry ──────────────────────────────────────────────────────
pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let character = match app.active_character.as_ref() {
        Some(c) => c.clone(),
        None => return,
    };

    let level = app
        .active_total_level
        .unwrap_or_else(|| crate::models::rules::level_from_xp(character.experience_pts));
    let caster_prog = app.char_caster_progression.clone();
    let is_caster =
        (0..9).any(|i| app.spell_slots_max_for_slot(i) > 0) || app.pact_magic().is_some();

    // Determine how many header rows we need
    let stats_height = 4u16; // bordered boxes for modifier/attack/dc
    let slots_height = u16::from(is_caster);
    let sources_height = u16::from(!app.spellcasting_sources().is_empty());
    let tabs_height = 1u16;
    let header_total = stats_height + slots_height + sources_height + tabs_height;

    let chunks =
        Layout::vertical([Constraint::Length(header_total), Constraint::Min(0)]).split(area);

    render_header(app, frame, chunks[0], &caster_prog, level, is_caster);
    app.mouse.page.set(chunks[1]);
    render_spell_list(app, frame, chunks[1]);
}

// ── Header: stats + slots + tabs ───────────────────────────────────────────
fn render_header(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    caster_prog: &str,
    level: i32,
    is_caster: bool,
) {
    let stats_height = 4u16;
    let slots_height = u16::from(is_caster);
    let sources_height = u16::from(!app.spellcasting_sources().is_empty());
    let tabs_height = 1u16;

    let chunks = Layout::vertical([
        Constraint::Length(stats_height),
        Constraint::Length(slots_height),
        Constraint::Length(sources_height),
        Constraint::Length(tabs_height),
    ])
    .split(area);

    // ── Multi-class spellcasting stats ──────────────────────────────────
    render_stats(app, frame, chunks[0]);

    // ── Spell slots ─────────────────────────────────────────────────────
    if is_caster {
        render_slots(app, frame, chunks[1], caster_prog, level);
    }

    if sources_height > 0 {
        render_sources(app, frame, chunks[2]);
    }

    // ── Level tabs ──────────────────────────────────────────────────────
    render_level_tabs(app, frame, chunks[3]);
}

fn render_stats(app: &App, frame: &mut Frame, area: Rect) {
    let classes = app.spellcasting_classes();
    if classes.is_empty() {
        return;
    }

    let border_style = Style::default().fg(Color::DarkGray);
    let label_style = Style::default().fg(Color::DarkGray);
    let value_style = Style::default()
        .fg(Color::White)
        .add_modifier(Modifier::BOLD);

    // One value when every class agrees, else one per class: "+8 / +5".
    let per_class = |value: fn(&ClassStats) -> String| {
        let mut values: Vec<String> = classes.iter().map(value).collect();
        values.dedup();
        values.join(" / ")
    };
    let prepared = match app.prepared_spell_limit() {
        Some(limit) => format!("{}/{limit}", app.prepared_spell_count()),
        None => app.prepared_spell_count().to_string(),
    };

    let boxes: Vec<(&str, String)> = vec![
        (
            "Modifier",
            per_class(|c| crate::models::rules::format_modifier(c.1)),
        ),
        (
            "Spell Attack",
            per_class(|c| crate::models::rules::format_modifier(c.2)),
        ),
        ("Save DC", per_class(|c| c.3.to_string())),
        ("Prepared", prepared),
    ];

    let box_count = boxes.len() as u16;
    let gap: u16 = 1;
    let gaps = gap * (box_count - 1);
    // Shrink the boxes before dropping one on a narrow terminal.
    let box_width = (area.width.saturating_sub(gaps) / box_count).clamp(14, 16);
    let total_width = box_width * box_count + gaps;

    // Center horizontally
    let left_pad = area.width.saturating_sub(total_width) / 2;

    for (i, (label, value)) in boxes.iter().enumerate() {
        let x = area.x + left_pad + (box_width + gap) * i as u16;
        let box_area = Rect::new(x, area.y, box_width, 4);

        if box_area.x + box_area.width > area.x + area.width {
            break;
        }

        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(border_style);
        let inner = block.inner(box_area);
        frame.render_widget(block, box_area);

        // Label on first line, value centered on second line
        let content = Paragraph::new(vec![
            Line::from(Span::styled(format!(" {}", label), label_style)),
            Line::from(Span::styled(value.clone(), value_style)),
        ])
        .alignment(Alignment::Center);
        frame.render_widget(content, inner);
    }
}

fn render_slots(app: &App, frame: &mut Frame, area: Rect, _caster_prog: &str, _level: i32) {
    let label_style = Style::default().fg(Color::DarkGray);
    let used_style = Style::default().fg(Color::Red).add_modifier(Modifier::BOLD);
    let avail_style = Style::default().fg(Color::Cyan);

    let mut spans: Vec<Span> = vec![Span::styled(
        "  Spell Slots  ",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )];

    let mut spots = vec![(spans[0].width(), None)];
    for slot_idx in 0..9 {
        let max = app.spell_slots_max_for_slot(slot_idx);
        if max == 0 {
            continue;
        }
        let used = app.spell_slots_used[slot_idx].min(max);
        let remaining = max - used;

        spans.push(Span::styled(format!("{}▸ ", slot_idx + 1), label_style));
        for _ in 0..used {
            spans.push(Span::styled("✗", used_style));
        }
        for _ in 0..remaining {
            spans.push(Span::styled("●", avail_style));
        }
        spans.push(Span::raw("  "));
        let width = 3 + usize::from(max);
        spots.extend([(width, Some(Click::Slots(slot_idx))), (2, None)]);
    }

    if let Some(pact) = app.pact_magic() {
        let used = pact.expended.clamp(0, pact.max) as usize;
        spans.push(Span::styled(
            format!("Pact {}▸ ", pact.slot_level),
            label_style,
        ));
        spans.push(Span::styled("✗".repeat(used), used_style));
        spans.push(Span::styled(
            "●".repeat(pact.max.max(0) as usize - used),
            avail_style,
        ));
        let width = 8 + pact.max.max(0) as usize;
        let slot_idx = (pact.slot_level - 1).clamp(0, 8) as usize;
        spots.push((width, Some(Click::Slots(slot_idx))));
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    app.mouse.add_line(area, spots);
}

/// What the character casts through, grouped by spellcasting ability:
/// "Cast With  INT Wizard, Scholar, High Elf".
fn render_sources(app: &App, frame: &mut Frame, area: Rect) {
    let mut groups: Vec<(Option<&'static str>, Vec<String>)> = Vec::new();
    for (name, ability) in app.spellcasting_sources() {
        match groups.iter_mut().find(|(known, _)| *known == ability) {
            Some((_, names)) => names.push(name),
            None => groups.push((ability, vec![name])),
        }
    }

    let mut spans = vec![Span::styled(
        "  Cast With    ",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )];
    for (ability, names) in groups {
        spans.push(match ability {
            Some(ability) => Span::styled(
                format!("{} ", ability.to_uppercase()),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            None => Span::styled("Ability not set: ", Style::default().fg(Color::DarkGray)),
        });
        spans.push(Span::raw(format!("{}  ", names.join(", "))));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_level_tabs(app: &App, frame: &mut Frame, area: Rect) {
    let active_tab = app.spell_level_tab_index;
    let mut spans: Vec<Span> = vec![Span::raw("  ")];

    // Only show tabs up to the max level the character has spells for
    let max_spell_level = app
        .char_spells
        .iter()
        .filter_map(|cs| {
            app.all_spells
                .iter()
                .find(|s| s.id == cs.spell_id)
                .map(|s| s.level)
        })
        .max()
        .unwrap_or(0);

    let max_tab = std::cmp::min((max_spell_level + 1) as usize + 1, LEVEL_TABS.len());
    let max_tab = std::cmp::max(max_tab, 2); // Always show at least "All" and "- 0 -"

    let mut spots = vec![(2, None)];
    for (i, label) in LEVEL_TABS.iter().enumerate().take(max_tab) {
        let width = label.len() + 2;
        spots.extend([(width, Some(Click::SpellLevel(i))), (1, None)]);
        if i == active_tab {
            spans.push(Span::styled(
                format!(" {} ", label),
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::styled(
                format!(" {} ", label),
                Style::default().fg(Color::DarkGray),
            ));
        }
        spans.push(Span::raw(" "));
    }

    spans.push(Span::styled(
        "  ◆ always  ● prepared  ○ not prepared  R ritual",
        Style::default().fg(Color::DarkGray),
    ));

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    app.mouse.add_line(area, spots);
}

// ── Spell list with level grouping ─────────────────────────────────────────
fn render_spell_list(app: &mut App, frame: &mut Frame, area: Rect) {
    if app.char_spells.is_empty() {
        let msg = if app.sidebar_focused {
            "  No spells known.\n\n  Spells will appear here as they are added."
        } else {
            "  No spells known.\n\n  Press 'a' to add a spell."
        };
        let text = Paragraph::new(msg).style(Style::default().fg(Color::DarkGray));
        frame.render_widget(text, area);
        return;
    }

    let level = app.active_total_level.unwrap_or(1);
    let spell_entries: Vec<SpellRow> = app
        .char_spells_filtered()
        .into_iter()
        .filter_map(|cs| {
            let spell = app.all_spells.iter().find(|s| s.id == cs.spell_id)?;
            let stats = app.spell_cast_stats(cs);
            let hit_dc = match (spell_check(spell), stats) {
                (Some(SpellCheck::Attack), Some((attack, _))) => {
                    crate::models::rules::format_modifier(attack)
                }
                (Some(SpellCheck::Save(ability)), Some((_, dc))) => format!("{ability} {dc}"),
                (Some(SpellCheck::Save(ability)), None) => ability.to_string(),
                _ => "--".to_string(),
            };
            Some(SpellRow {
                spell,
                is_prepared: cs.is_prepared,
                always_prepared: app.is_always_prepared(cs),
                is_concentrating: app.concentrating_on == Some(cs.spell_id),
                source: app.spell_source_label(cs),
                hit_dc,
                effect: spell_effect(spell, level)
                    .map_or_else(|| "--".to_string(), |e| app.cantrip_bonus(spell, e)),
            })
        })
        .collect();

    // Build rows with level group headers, tracking which table row
    // corresponds to each spell so we can map selected_list_index correctly.
    let mut rows: Vec<Row> = Vec::new();
    let mut current_level: Option<i32> = None;
    // spell_index_to_table_row[i] = table row index for the i-th filtered spell
    let mut spell_index_to_table_row: Vec<usize> = Vec::new();

    for entry in &spell_entries {
        let spell = entry.spell;
        let lvl = &spell.level;
        // Insert level group header if level changed
        if current_level != Some(*lvl) {
            current_level = Some(*lvl);
            rows.push(
                Row::new(vec![
                    level_group_label(*lvl),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ])
                .style(
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                )
                .bottom_margin(0),
            );
            // Column headers for this group
            rows.push(
                Row::new(vec![
                    "Name".to_string(),
                    "Time".to_string(),
                    "Range".to_string(),
                    "Hit / DC".to_string(),
                    "Effect".to_string(),
                    "Source".to_string(),
                    "Notes".to_string(),
                ])
                .style(
                    Style::default()
                        .fg(Color::DarkGray)
                        .add_modifier(Modifier::BOLD),
                ),
            );
        }

        // Record the table row index for this spell
        spell_index_to_table_row.push(rows.len());

        // Cantrips are always ready, so only leveled spells carry a mark.
        let mark = match entry {
            _ if spell.level == 0 => "",
            e if e.always_prepared => "◆ ",
            e if e.is_prepared => "● ",
            _ => "○ ",
        };

        let base_color = if entry.is_concentrating {
            Color::Yellow
        } else if entry.is_prepared || entry.always_prepared {
            Color::Green
        } else {
            Color::White
        };

        rows.push(
            Row::new(vec![
                format!("{mark}{}", spell.name),
                format_casting_time(spell),
                format_range(spell),
                entry.hit_dc.clone(),
                entry.effect.clone(),
                entry.source.clone(),
                format_notes(spell),
            ])
            .style(Style::default().fg(base_color)),
        );
    }

    // "Magic Initiate" fits; longer names take what the other columns leave.
    let longest_source = spell_entries
        .iter()
        .map(|e| e.source.chars().count() as u16)
        .max()
        .unwrap_or(0);
    let spare = area.width.saturating_sub(94);
    let source_width = 14 + spare.min(longest_source.saturating_sub(14));

    let widths = [
        Constraint::Min(22),    // Name
        Constraint::Length(4),  // Time
        Constraint::Length(8),  // Range
        Constraint::Length(8),  // Hit / DC
        Constraint::Length(15), // Effect ("2d8 bludgeoning")
        Constraint::Length(source_width),
        Constraint::Min(16), // Notes ("C: 10m, V/S/M, R")
    ];

    // Too narrow for all seven: keep what matters in combat readable.
    let shown = if area.width < 90 { 5 } else { widths.len() };

    let mut table = Table::new(rows, widths.into_iter().take(shown));

    if !app.sidebar_focused {
        table = table
            .row_highlight_style(
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("> ");
    }

    // Map the logical spell index to the actual table row index
    let table_row = spell_index_to_table_row
        .get(app.selected_list_index)
        .copied()
        .unwrap_or(0);
    app.sheet_table_state.select(Some(table_row));
    frame.render_stateful_widget(table, area, &mut app.sheet_table_state);

    let offset = app.sheet_table_state.offset();
    for (i, row) in spell_index_to_table_row.iter().enumerate() {
        let Some(y) = row.checked_sub(offset).map(|y| area.y + y as u16) else {
            continue;
        };
        if y >= area.bottom() {
            break;
        }
        let line = Rect::new(area.x, y, area.width, 1);
        app.mouse.add(line, Click::Row(i));
        if !app.sidebar_focused && i == app.selected_list_index {
            app.mouse.cursor.set(Some(line));
        }
    }
}

// ── Helper: level group header label ───────────────────────────────────────
fn level_group_label(level: i32) -> String {
    match level {
        0 => "── Cantrip ──".to_string(),
        1 => "── 1st Level ──".to_string(),
        2 => "── 2nd Level ──".to_string(),
        3 => "── 3rd Level ──".to_string(),
        n => format!("── {}th Level ──", n),
    }
}

// ── Helper: format casting time ────────────────────────────────────────────
pub(crate) fn format_casting_time(spell: &Spell) -> String {
    if let Some(ct) = &spell.casting_time
        && let Some(first) = ct.first()
    {
        let num = first.get("number").and_then(|n| n.as_i64()).unwrap_or(1);
        let unit = first
            .get("unit")
            .and_then(|u| u.as_str())
            .unwrap_or("action");
        return match unit {
            "action" => format!("{}A", num),
            "bonus" => format!("{}BA", num),
            "reaction" => format!("{}R", num),
            "minute" => format!("{}m", num),
            "hour" => format!("{}h", num),
            other => format!("{}{}", num, other),
        };
    }
    "1A".to_string()
}

// ── Helper: format range ───────────────────────────────────────────────────
pub(crate) fn format_range(spell: &Spell) -> String {
    if let Some(range) = &spell.range
        && let Some(rtype) = range.get("type").and_then(|t| t.as_str())
    {
        match rtype {
            "point" => {
                if let Some(dist) = range.get("distance") {
                    let amount = dist.get("amount").and_then(|a| a.as_i64());
                    let dtype = dist.get("type").and_then(|t| t.as_str()).unwrap_or("");
                    return match (amount, dtype) {
                        (Some(a), "feet") => format!("{}ft.", a),
                        (Some(a), "miles") => format!("{}mi.", a),
                        (None, "touch") => "Touch".to_string(),
                        (None, "self") => "Self".to_string(),
                        (Some(a), t) => format!("{}{}", a, t),
                        _ => dtype.to_string(),
                    };
                }
            }
            "special" => return "Special".to_string(),
            "self" => return "Self".to_string(),
            _ => {}
        }
    }
    "Self".to_string()
}

// ── Helper: format notes (components + duration) ───────────────────────────
pub(crate) fn format_notes(spell: &Spell) -> String {
    let mut parts: Vec<String> = Vec::new();

    // Duration prefix
    if let Some(dur) = &spell.duration
        && let Some(first) = dur.first()
    {
        let dtype = first.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if dtype == "timed" {
            let amount = first
                .get("duration")
                .and_then(|d| d.get("amount"))
                .and_then(|a| a.as_i64())
                .unwrap_or(0);
            let unit = first
                .get("duration")
                .and_then(|d| d.get("type"))
                .and_then(|t| t.as_str())
                .unwrap_or("");
            let unit_short = match unit {
                "round" => "Rnd",
                "minute" => "m",
                "hour" => "h",
                "day" => "d",
                other => other,
            };
            if first
                .get("concentration")
                .and_then(|c| c.as_bool())
                .unwrap_or(false)
            {
                parts.push(format!("C: {}{}", amount, unit_short));
            } else {
                parts.push(format!("D: {}{}", amount, unit_short));
            }
        }
    }

    // Components
    if let Some(comp) = &spell.components {
        let mut comp_parts: Vec<&str> = Vec::new();
        if comp.get("v").and_then(|v| v.as_bool()).unwrap_or(false) {
            comp_parts.push("V");
        }
        if comp.get("s").and_then(|v| v.as_bool()).unwrap_or(false) {
            comp_parts.push("S");
        }
        if comp.get("m").is_some() {
            comp_parts.push("M");
        }
        if !comp_parts.is_empty() {
            parts.push(comp_parts.join("/"));
        }
    }

    if spell.ritual.unwrap_or(false) {
        parts.push("R".to_string());
    }

    parts.join(", ")
}
