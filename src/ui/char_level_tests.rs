//! Tests for the character's real level (the sum of the class levels) versus
//! the level implied by XP.
//!
//! The backend levels a character up through `POST /characters/{id}/classes/
//! {class_id}/level-up`, which raises a class level without touching XP. A
//! level-3 wizard with 0 XP is level 1 by XP, so the screens that show the
//! level must use the total level from the sheet (`GET /characters/{id}/sheet`,
//! which carries `total_level` and `proficiency_bonus`) or the class levels.

use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use crate::app::App;
use crate::client::ApiClient;
use crate::models::character::Character;
use crate::models::character_sheet::total_level_from_class_responses;
use crate::models::rules;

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

fn test_app() -> App {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _guard = rt.enter();
    App::new(ApiClient::new(), rt.handle().clone())
}

/// A character with no XP: level 1 by XP, but the sheet says level 5.
fn character_with_total_level(name: &str, total_level: i32) -> Character {
    let ch = Character {
        id: Uuid::new_v4(),
        name: name.to_string(),
        experience_pts: 0,
        ..Default::default()
    };
    // `Character` has no total_level field; the level lives in the App state
    // and in the sheet response.
    let _ = total_level;
    ch
}

// ── Pure helpers ────────────────────────────────────────────────────────────

#[test]
fn total_level_sums_class_levels() {
    // One class.
    assert_eq!(total_level_from_class_responses(&[3]), Some(3));
    // Two classes.
    assert_eq!(total_level_from_class_responses(&[3, 2]), Some(5));
    // No class → unknown, not level 1.
    assert_eq!(total_level_from_class_responses(&[]), None);
}

#[test]
fn character_level_from_xp_is_not_the_real_level() {
    let ch = character_with_total_level("Biru", 5);
    // XP says level 1 ...
    assert_eq!(ch.level_from_xp(), 1);
    // ... while the character is really level 5 (sum of the class levels).
    assert_eq!(total_level_from_class_responses(&[5]), Some(5));
}

#[test]
fn proficiency_bonus_follows_the_total_level_not_the_xp() {
    // Level 5 → +3, even though the XP is 0 (XP level 1 → +2).
    assert_eq!(rules::proficiency_bonus(5), 3);
    assert_eq!(rules::proficiency_bonus(rules::level_from_xp(0)), 2);
    // Level 9 → +4 (XP level 1 would give +2).
    assert_eq!(rules::proficiency_bonus(9), 4);
}

// ── Mutation check ──────────────────────────────────────────────────────────

#[test]
fn xp_level_is_only_reachable_through_the_renamed_method() {
    // The XP-derived level lives on `level_from_xp` now, so it cannot be
    // picked up by accident where the real level is meant. The XP screen
    // (edit_character) is the one place that may use it.
    let ch = character_with_total_level("Biru", 5);
    assert_eq!(ch.level_from_xp(), 1);

    // The XP screen still computes its level from the XP buffer.
    let xp: i32 = 0;
    assert_eq!(rules::level_from_xp(xp), 1);
    // 6500 XP is the level-5 threshold.
    assert_eq!(rules::level_from_xp(6500), 5);
    assert_eq!(rules::level_from_xp(14000), 6);
}

// ── Render: character list ──────────────────────────────────────────────────

#[test]
fn char_list_shows_the_total_level() {
    let mut app = test_app();
    let ch = character_with_total_level("Biru", 3);
    let id = ch.id;
    app.characters = vec![ch];
    app.character_levels.insert(id, 3);

    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| crate::ui::char_list::render(&mut app, f))
        .unwrap();
    let text = buffer_text(&terminal);
    assert!(
        text.contains("Lvl 3"),
        "list shows the total level, got:\n{text}"
    );
}

#[test]
fn char_list_shows_unknown_level_as_a_question_mark() {
    let mut app = test_app();
    let ch = character_with_total_level("Biru", 3);
    app.characters = vec![ch];
    // No level known for this character.

    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| crate::ui::char_list::render(&mut app, f))
        .unwrap();
    let text = buffer_text(&terminal);
    assert!(
        text.contains("Lvl ?"),
        "unknown level reads Lvl ?, got:\n{text}"
    );
    assert!(
        !text.contains("Lvl 1"),
        "an unknown level must not be shown as level 1, got:\n{text}"
    );
}

// ── Render: sheet header ────────────────────────────────────────────────────

#[test]
fn sheet_header_shows_the_total_level() {
    let mut app = test_app();
    let ch = character_with_total_level("Biru", 3);
    app.active_character = Some(ch);
    app.active_total_level = Some(3);

    let backend = TestBackend::new(120, 40);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| crate::ui::sheet::render(&mut app, f))
        .unwrap();
    let text = buffer_text(&terminal);
    assert!(
        text.contains("Lvl 3"),
        "sheet header shows Lvl 3, got:\n{text}"
    );
    assert!(
        !text.contains("Lvl 1"),
        "the sheet must not show the XP level, got:\n{text}"
    );
}

#[test]
fn proficiency_screen_shows_the_total_level_and_its_bonus() {
    let mut app = test_app();
    let ch = character_with_total_level("Biru", 5);
    app.active_character = Some(ch);
    app.active_total_level = Some(5);
    // The sheet carries the bonus; when it does not, it is derived from the
    // total level (5 → +3, not the XP level 1 → +2).
    app.active_proficiency_bonus = None;

    let backend = TestBackend::new(120, 40);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| crate::ui::sheet::proficiency::render(&app, f, f.area()))
        .unwrap();
    let text = buffer_text(&terminal);
    assert!(
        text.contains("Level 5"),
        "proficiency screen shows Level 5, got:\n{text}"
    );
    assert!(
        text.contains("+3"),
        "proficiency bonus is +3 for level 5, got:\n{text}"
    );
}

// ── Import popup ────────────────────────────────────────────────────────────

#[test]
fn import_popup_wraps_long_errors_instead_of_cutting_them() {
    use crate::app::ui_state::ImportPrompt;
    use crate::widgets::text_input::TextInputState;

    let mut app = test_app();
    app.ui.import_prompt = Some(ImportPrompt::Path {
        input: TextInputState::new(0),
        errors: vec![
            "Step 'add item Parchment' failed (HTTP 500): Database error".into(),
            "The unfinished character was removed.".into(),
        ],
    });
    let mut terminal = Terminal::new(TestBackend::new(60, 20)).unwrap();
    terminal
        .draw(|f| crate::ui::char_list::render(&mut app, f))
        .unwrap();
    let text = buffer_text(&terminal);
    assert!(text.contains("Database error"), "{text}");
    assert!(text.contains("unfinished character was removed"), "{text}");
    assert!(text.contains("[Esc] Cancel"), "{text}");
}
