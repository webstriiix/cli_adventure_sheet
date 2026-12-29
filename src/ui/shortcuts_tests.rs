use adventure_sheet_core::builder::state::CharacterCreationStep;
use ratatui::{Terminal, backend::TestBackend};

use super::*;
use crate::client::ApiClient;

fn app(screen: Screen) -> App {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut app = App::new(ApiClient::new(), rt.handle().clone());
    app.screen = screen;
    app
}

fn press(app: &mut App, code: KeyCode) {
    app.handle_event(crossterm::event::Event::Key(code.into()));
}

fn draw(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    terminal.backend().to_string()
}

#[test]
fn question_mark_lists_the_keys_of_the_open_tab_first() {
    let mut app = app(Screen::CharacterSheet);
    app.open_sheet_tab(4);
    app.sidebar_focused = false;
    assert!(draw(&mut app).contains("? all keys"));
    press(&mut app, KeyCode::Char('?'));
    let screen = draw(&mut app);
    let place = |text: &str| {
        screen
            .find(text)
            .unwrap_or_else(|| panic!("{text}\n{screen}"))
    };
    assert!(place("Spend a spell slot") < place("Export as a PDF"));
    press(&mut app, KeyCode::Char('?'));
    assert!(app.shortcuts.is_none());
}

#[test]
fn typing_searches_instead_of_pressing_keys() {
    let mut app = app(Screen::CharacterSheet);
    press(&mut app, KeyCode::Char('?'));
    for c in "PDF".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    let screen = draw(&mut app);
    assert!(screen.contains("x, then p"), "{screen}");
    assert!(!screen.contains("Long rest"), "{screen}");
    press(&mut app, KeyCode::Char('q'));
    assert!(!app.should_quit);
    assert!(draw(&mut app).contains("No key for that"));
    press(&mut app, KeyCode::Esc);
    assert!(app.shortcuts.is_none());
    assert_eq!(app.screen, Screen::CharacterSheet);
}

#[test]
fn scrolls_to_the_last_key_and_back() {
    let mut app = app(Screen::CharacterList);
    press(&mut app, KeyCode::Char('?'));
    assert!(!draw(&mut app).contains("Clear the server address"));
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Down);
    assert!(draw(&mut app).contains("Clear the server address"));
    press(&mut app, KeyCode::Home);
    assert!(draw(&mut app).contains("Import a character"));
}

#[test]
fn question_mark_stays_text_where_text_is_typed() {
    let mut login = app(Screen::Login);
    press(&mut login, KeyCode::Char('?'));
    assert_eq!(login.auth_fields[0], "?");
    assert!(draw(&mut login).contains("F1 all keys"));
    press(&mut login, KeyCode::F(1));
    assert!(login.shortcuts.is_some());

    let mut notes = app(Screen::CharacterSheet);
    notes.editing_notes = true;
    press(&mut notes, KeyCode::Char('?'));
    assert_eq!(notes.notes_buffer, "?");
}

#[test]
fn every_place_has_its_section() {
    let known = |app: &App| {
        let title = current(app);
        assert!(SECTIONS.iter().any(|s| s.title == title), "{title}");
    };
    for screen in [
        Screen::Server,
        Screen::Login,
        Screen::CharacterList,
        Screen::EditCharacter,
        Screen::CharacterSheet,
    ] {
        known(&app(screen));
    }
    let mut sheet = app(Screen::CharacterSheet);
    sheet.sidebar_focused = false;
    for i in 0..SheetTab::ALL.len() {
        sheet.open_sheet_tab(i);
        known(&sheet);
    }
    for mode in [PickerMode::AsiFeatChoice, PickerMode::ItemPicker] {
        sheet.picker_mode = mode;
        known(&sheet);
    }
    let mut builder = app(Screen::CharacterBuilder);
    for step in [
        CharacterCreationStep::Class,
        CharacterCreationStep::Background,
        CharacterCreationStep::Species,
        CharacterCreationStep::Languages,
        CharacterCreationStep::Abilities,
        CharacterCreationStep::Equipment,
        CharacterCreationStep::Spells,
        CharacterCreationStep::Summary,
    ] {
        builder.builder.step = step;
        known(&builder);
    }
}
