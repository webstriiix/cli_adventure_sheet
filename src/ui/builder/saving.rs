//! The popup that shows a save of the builder's character while it runs.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    text::Span,
    widgets::{Block, Borders, Clear, Padding, Paragraph, Wrap},
};

use crate::app::App;
use crate::theme;
use adventure_sheet_core::builder::saving::SavingProgress;

/// Longest character name shown in the popup title.
const NAME_MAX_CHARS: usize = 32;

/// Draw the save popup in the middle of `area`.
pub fn render(app: &App, frame: &mut Frame, area: Rect, progress: SavingProgress<'_>) {
    let height = 8.min(area.height);
    let base = super::centered_popup(area, 60, height);
    let width = base.width.max(50).min(area.width);
    let x = area.x + (area.width - width) / 2;
    let popup = Rect::new(x, base.y, width, height);

    let edit = app.builder.is_edit_mode();
    let name = short_name(app.builder.name.value(), NAME_MAX_CHARS);
    let title = if edit {
        format!(" Saving changes to {name} ")
    } else {
        format!(" Saving {name} ")
    };

    frame.render_widget(Clear, popup);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(theme::muted_text())
        .padding(Padding::horizontal(1));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = Layout::vertical([
        Constraint::Length(1), // bar
        Constraint::Length(1),
        Constraint::Length(1), // step and count
        Constraint::Length(1),
        Constraint::Length(2), // message
    ])
    .split(inner);

    // hp_bar writes straight into the buffer, so a bar with no room is skipped.
    if rows[0].width > 0 && rows[0].height > 0 {
        let part = if progress.total == 0 {
            0.0
        } else {
            (progress.done as f32 / progress.total as f32).clamp(0.0, 1.0)
        };
        crate::ui::fx::hp_bar(frame.buffer_mut(), rows[0], part, theme::FOCUS_COLOR);
    }

    let count = format!("{} of {}", progress.done, progress.total);
    let count_width = u16::try_from(count.chars().count()).unwrap_or(u16::MAX);
    let step_row =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(count_width)]).split(rows[2]);
    frame.render_widget(
        Paragraph::new(Span::styled(
            step_label(progress.step),
            theme::normal_text(),
        )),
        step_row[0],
    );
    frame.render_widget(
        Paragraph::new(Span::styled(count, theme::muted_text())).alignment(Alignment::Right),
        step_row[1],
    );

    let message = if app.quit_asked {
        let text = if edit {
            "Press Ctrl+C again to quit. Some changes may not be saved."
        } else {
            "Press Ctrl+C again to quit. The character may stay incomplete on the server."
        };
        Some((text, theme::warning_text()))
    } else if progress.server_slow {
        Some((
            "The server is slow to answer. If it was asleep, this takes about a minute.",
            theme::muted_text(),
        ))
    } else {
        None
    };
    if let Some((text, style)) = message {
        frame.render_widget(
            Paragraph::new(text).style(style).wrap(Wrap { trim: true }),
            rows[4],
        );
    }
}

/// The name cut to `max` characters, with "…" at the end when it is cut.
fn short_name(name: &str, max: usize) -> String {
    if name.chars().count() <= max {
        name.to_string()
    } else {
        let cut: String = name.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

/// What the player sees of one planned step. The order of the checks matters:
/// proficiency names can contain any word, so the `add ...` forms go first.
pub(crate) fn step_label(step: Option<&str>) -> &'static str {
    let Some(step) = step else {
        return "Opening the character sheet";
    };
    match step {
        "create character" => return "Creating the character",
        "update character" => return "Updating the character",
        "set race lineage" => return "Species",
        _ => {}
    }
    if step.starts_with("add ") && (step.contains(" in ") || step.contains("proficiency")) {
        return "Proficiencies";
    }
    if step.contains("spell") {
        "Spells"
    } else if step.contains("inventory item") {
        "Equipment"
    } else if step.contains("weapon masteries") {
        "Weapon masteries"
    } else if step.contains("feat") || step.contains("asi choice") {
        "Feats and ability scores"
    } else if step.contains("class")
        || step.contains("level")
        || step.contains("fighting style")
        || step.contains("invocations")
    {
        "Classes and levels"
    } else {
        "Other choices"
    }
}

#[cfg(test)]
mod tests {
    use super::step_label;

    #[test]
    fn no_step_means_the_sheet_is_opening() {
        assert_eq!(step_label(None), "Opening the character sheet");
    }

    #[test]
    fn create_and_update_steps() {
        assert_eq!(
            step_label(Some("create character")),
            "Creating the character"
        );
        assert_eq!(
            step_label(Some("update character")),
            "Updating the character"
        );
    }

    #[test]
    fn species_step() {
        assert_eq!(step_label(Some("set race lineage")), "Species");
    }

    #[test]
    fn proficiency_steps_win_over_words_in_their_names() {
        assert_eq!(step_label(Some("add expertise in Arcana")), "Proficiencies");
        assert_eq!(
            step_label(Some("add expertise in Spellcraft")),
            "Proficiencies"
        );
        assert_eq!(
            step_label(Some("add tool proficiency Thieves' Tools")),
            "Proficiencies"
        );
    }

    #[test]
    fn spell_steps() {
        assert_eq!(step_label(Some("add spell 42 from Wizard")), "Spells");
        assert_eq!(step_label(Some("add spell 42")), "Spells");
    }

    #[test]
    fn equipment_and_masteries() {
        assert_eq!(step_label(Some("add inventory item 17")), "Equipment");
        assert_eq!(step_label(Some("set weapon masteries")), "Weapon masteries");
    }

    #[test]
    fn feat_and_ability_steps() {
        assert_eq!(
            step_label(Some("replace background feat")),
            "Feats and ability scores"
        );
        assert_eq!(
            step_label(Some("set background feat ability")),
            "Feats and ability scores"
        );
        assert_eq!(
            step_label(Some("asi choice at level 4")),
            "Feats and ability scores"
        );
    }

    #[test]
    fn class_steps() {
        assert_eq!(step_label(Some("add class 28")), "Classes and levels");
        assert_eq!(step_label(Some("level up to 5")), "Classes and levels");
        assert_eq!(
            step_label(Some("class 28 level up to 3")),
            "Classes and levels"
        );
        assert_eq!(
            step_label(Some("lower class 28 to level 2")),
            "Classes and levels"
        );
        assert_eq!(
            step_label(Some("add fighting style Archery")),
            "Classes and levels"
        );
        assert_eq!(
            step_label(Some("set invocations and metamagic")),
            "Classes and levels"
        );
    }

    #[test]
    fn anything_else_is_other_choices() {
        assert_eq!(step_label(Some("something new")), "Other choices");
    }
}
