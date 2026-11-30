//! Centralised builder theme.
//!
//! All colour/style decisions for `src/ui/builder/` live here.
//! `src/ui/sheet/` and other screens are intentionally NOT touched in this
//! phase; they keep their own inline styles until a later refactor.
//!
//! ## Semantic roles
//! | Token                  | Use                                            |
//! |------------------------|------------------------------------------------|
//! | `FOCUS_COLOR`          | Active-focus border / cursor colour            |
//! | `UNFOCUSED_COLOR`      | Inactive-pane border colour                    |
//! | `MUTED_COLOR`          | Placeholder / hint text                        |
//! | `SELECTED_ROW_FG`      | Foreground for the selected list item          |
//! | `SELECTED_ROW_BG`      | Background for the selected list item          |
//! | `SUCCESS_COLOR`        | Confirmed / chosen items                       |
//! | `ERROR_COLOR`          | Required-but-missing / invalid values          |
//! | `SECTION_TITLE_COLOR`  | Screen / section title headers                 |
//! | `WARNING_COLOR`        | Non-fatal warnings / conflict indicators       |
//! | `NORMAL_TEXT_COLOR`    | Active field text / body copy                  |

use ratatui::style::{Color, Modifier, Style};

// ── Canonical colour palette ──────────────────────────────────────────────────

/// The single focus colour used everywhere in the builder.
/// Previously: Cyan in some files, Blue in others.  Now uniformly Cyan.
pub const FOCUS_COLOR: Color = Color::Cyan;

/// Unfocused / inactive pane border.
pub const UNFOCUSED_COLOR: Color = Color::DarkGray;

/// Placeholder / hint / muted text.
pub const MUTED_COLOR: Color = Color::DarkGray;

/// Normal (non-highlighted) body text.
pub const NORMAL_TEXT_COLOR: Color = Color::White;

/// Highlight foreground – text inside the selected-row highlight.
pub const SELECTED_ROW_FG: Color = Color::Black;

/// Highlight background – background of the selected row.
pub const SELECTED_ROW_BG: Color = Color::Cyan;

/// Confirmed choices / success indicators.
pub const SUCCESS_COLOR: Color = Color::Green;

/// Required-but-missing / invalid values.
pub const ERROR_COLOR: Color = Color::Red;

/// Screen / section title colour.
pub const SECTION_TITLE_COLOR: Color = Color::Cyan;

/// Non-fatal warning / conflict.
pub const WARNING_COLOR: Color = Color::Yellow;

/// Accent for the left (picker) pane – search bar border when focused.
#[allow(dead_code)] // reserved for later pane-accent styling
pub const LEFT_ACCENT: Color = FOCUS_COLOR;

/// Accent for the right (detail) pane border when focused.
#[allow(dead_code)] // reserved for later pane-accent styling
pub const RIGHT_ACCENT: Color = Color::Yellow;

/// Magenta tint used for subclass feature rows in the progression tree.
pub const SUBCLASS_TINT: Color = Color::Magenta;

// ── Semantic style helpers ────────────────────────────────────────────────────

/// Border style for a focused pane.
#[inline]
pub fn focus_border() -> Style {
    Style::default()
        .fg(FOCUS_COLOR)
        .add_modifier(Modifier::BOLD)
}

/// Border style for an unfocused pane.
#[inline]
pub fn unfocused_border() -> Style {
    Style::default().fg(UNFOCUSED_COLOR)
}

/// Border style that switches between focused and unfocused.
#[inline]
pub fn pane_border(is_focused: bool) -> Style {
    if is_focused {
        focus_border()
    } else {
        unfocused_border()
    }
}

/// Border style using a caller-supplied accent colour when focused.
#[inline]
#[allow(dead_code)] // reserved: accent panes return in later phases
pub fn pane_border_accent(is_focused: bool, accent: Color) -> Style {
    if is_focused {
        Style::default().fg(accent).add_modifier(Modifier::BOLD)
    } else {
        unfocused_border()
    }
}

/// Highlight style for the selected row in a picker list.
#[inline]
pub fn list_highlight() -> Style {
    Style::default()
        .bg(SELECTED_ROW_BG)
        .fg(SELECTED_ROW_FG)
        .add_modifier(Modifier::BOLD)
}

/// Section / screen title style.
#[inline]
pub fn section_title() -> Style {
    Style::default()
        .fg(SECTION_TITLE_COLOR)
        .add_modifier(Modifier::BOLD)
}

/// Style for normal body text inside a widget.
#[inline]
pub fn normal_text() -> Style {
    Style::default().fg(NORMAL_TEXT_COLOR)
}

/// Style for muted / placeholder text.
#[inline]
pub fn muted_text() -> Style {
    Style::default().fg(MUTED_COLOR)
}

/// Style for a confirmed / success value.
#[inline]
pub fn success_text() -> Style {
    Style::default().fg(SUCCESS_COLOR)
}

/// Style for an error / required-but-missing value.
#[inline]
pub fn error_text() -> Style {
    Style::default().fg(ERROR_COLOR)
}

/// Style for a warning / conflict indicator.
#[inline]
pub fn warning_text() -> Style {
    Style::default().fg(WARNING_COLOR)
}

/// Style for currently focused / active text input content.
#[inline]
pub fn input_active() -> Style {
    Style::default().fg(NORMAL_TEXT_COLOR)
}

/// Style for an unfocused text input content.
#[inline]
pub fn input_inactive() -> Style {
    Style::default().fg(Color::Gray)
}
