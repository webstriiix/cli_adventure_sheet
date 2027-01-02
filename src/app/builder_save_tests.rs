//! Saving the builder's character in the background: the screen stays usable
//! for the keys that matter, the result lands on the right screen, and a
//! failed step keeps the builder.

use super::*;
use adventure_sheet_core::builder::state::{
    BuilderClassEntry, BuilderMode, BuilderState, CharacterCreationStep,
};
use adventure_sheet_core::builder::submission::EditBaseline;
use adventure_sheet_core::models::character::Character;
use adventure_sheet_core::refresh::COMPENDIUM_FILE;
use adventure_sheet_core::utils::storage::CompendiumCache;
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// How long the fake server takes to answer a write.
const DELAY: Duration = Duration::from_millis(60);

/// The id the fake server gives every new character.
const CHARACTER: u128 = 0xC0DE;

#[derive(Default)]
struct Fake {
    /// "METHOD path" of every request, in the order they arrived.
    log: Vec<String>,
    /// Writes whose path ends with this text are answered with a 500.
    broken: Option<&'static str>,
}

type Shared = Arc<Mutex<Fake>>;

fn fake(shared: &Shared) -> MutexGuard<'_, Fake> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

fn calls(shared: &Shared) -> Vec<String> {
    fake(shared).log.clone()
}

fn character_id() -> Uuid {
    Uuid::from_u128(CHARACTER)
}

fn character_json() -> String {
    serde_json::to_string(&Character {
        id: character_id(),
        name: "Tester".into(),
        max_hp: 30,
        current_hp: 30,
        ..Character::default()
    })
    .unwrap()
}

/// A server that answers the create, the reads the save needs, and writes.
fn start_server() -> (String, Shared) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/api/v1", listener.local_addr().unwrap());
    let shared = Shared::default();
    let server = shared.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let server = server.clone();
            std::thread::spawn(move || answer(stream, &server));
        }
    });
    (url, shared)
}

fn answer(mut stream: TcpStream, shared: &Shared) {
    let Some((method, path)) = read_request(&mut stream) else {
        return;
    };
    let path = path.trim_start_matches("/api/v1").to_string();
    let broken = {
        let mut fake = fake(shared);
        fake.log.push(format!("{method} {path}"));
        fake.broken
    };
    if method != "GET" {
        std::thread::sleep(DELAY);
    }
    let (status, body) = respond(&method, &path, broken);
    let _ = write!(
        stream,
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// The method and path of one request, read up to the end of its body.
fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    let head_end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        let n = stream.read(&mut buf).ok().filter(|n| *n > 0)?;
        data.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while data.len() < head_end + length {
        let n = stream.read(&mut buf).ok().filter(|n| *n > 0)?;
        data.extend_from_slice(&buf[..n]);
    }
    let mut words = head.split_whitespace();
    Some((words.next()?.to_string(), words.next()?.to_string()))
}

fn respond(method: &str, path: &str, broken: Option<&str>) -> (u16, String) {
    if method != "GET" && broken.is_some_and(|suffix| path.ends_with(suffix)) {
        return (500, json!({ "error": "broken on purpose" }).to_string());
    }
    let own = format!("/characters/{}", character_id());
    match (method, path) {
        ("GET", "/check_health") => (200, "Server Good".into()),
        ("POST", "/characters") => (200, character_json()),
        ("GET", "/characters") => (200, format!("[{}]", character_json())),
        ("GET", p) if p == own => (200, character_json()),
        ("GET", p)
            if ["/classes", "/races", "/spells", "/items", "/feats"]
                .iter()
                .any(|prefix| p.starts_with(prefix)) =>
        {
            (200, "[]".into())
        }
        (m, _) if m != "GET" => (200, "{}".into()),
        _ => (404, String::new()),
    }
}

fn app(url: &str, rt: &tokio::runtime::Runtime) -> App {
    let mut app = App::new(ApiClient::for_server(url.to_string()), rt.handle().clone());
    app.classes = vec![
        serde_json::from_value(json!({
            "id": 1, "name": "Fighter", "source_slug": "XPHB", "hit_die": 10,
            "skill_choices": [], "starting_equipment": {}
        }))
        .unwrap(),
    ];
    app.storage
        .save_cache(COMPENDIUM_FILE, &CompendiumCache::default());
    app.screen = Screen::CharacterList;
    app
}

fn fighter(level: i32) -> BuilderClassEntry {
    BuilderClassEntry {
        class_id: 1,
        class_name: "Fighter".into(),
        source_slug: "XPHB".into(),
        level,
        subclass_id: None,
        subclass_short_name: None,
        subclass_unlock_level: 3,
    }
}

/// A Create-mode builder at the Summary step: a Fighter at level 3, named
/// "Tester". Saving it sends the create and two level-ups, three steps.
fn builder_ready(app: &mut App) {
    app.reset_builder();
    app.builder.class_id = Some(1);
    app.builder.multiclass_entries = vec![fighter(3)];
    app.builder.sync_primary_fields_from_entries();
    app.builder.name.set_value("Tester");
    app.screen = Screen::CharacterBuilder;
    app.builder.step = CharacterCreationStep::Summary;
}

fn press(app: &mut App, code: KeyCode) {
    app.handle_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
}

fn ctrl_c(app: &mut App) {
    app.handle_event(Event::Key(KeyEvent::new(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL,
    )));
}

fn still_in_builder(app: &App) {
    assert_eq!(app.screen, Screen::CharacterBuilder);
    assert_eq!(app.builder.step, CharacterCreationStep::Summary);
    assert_eq!(app.builder.name.value(), "Tester");
}

fn is_saving(app: &App) -> bool {
    app.core.saving().is_some()
}

fn creates(shared: &Shared) -> usize {
    calls(shared)
        .iter()
        .filter(|c| *c == "POST /characters")
        .count()
}

/// Poll until the save is done, for at most 20 seconds.
fn finish(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while is_saving(app) {
        assert!(Instant::now() < deadline, "the save did not finish");
        app.poll_refreshes();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn screen_text(terminal: &Terminal<TestBackend>) -> String {
    let buffer = terminal.backend().buffer();
    let width = usize::from(buffer.area.width);
    buffer
        .content()
        .chunks(width)
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn saving_does_not_hold_the_screen() {
    adventure_sheet_core::test_env::ensure();
    let _env = adventure_sheet_core::test_env::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (url, shared) = start_server();
    let mut app = app(&url, &rt);
    builder_ready(&mut app);

    let started = Instant::now();
    press(&mut app, KeyCode::Enter);
    let stuck = started.elapsed();
    assert!(stuck < DELAY * 2, "stuck for {stuck:?}");
    assert!(is_saving(&app), "the save did not start");
    let total = app.core.saving().map_or(0, |p| p.total);
    assert!(total >= 3, "only {total} steps");

    finish(&mut app);
    assert_eq!(app.screen, Screen::CharacterSheet);
    assert_eq!(
        app.active_character.as_ref().map(|c| c.id),
        Some(character_id())
    );
    assert!(app.builder.class_id.is_none() && app.builder.name.is_empty());
    assert_eq!(creates(&shared), 1);
    assert!(app.submission_failure.is_none());
}

#[test]
fn keys_wait_while_saving() {
    adventure_sheet_core::test_env::ensure();
    let _env = adventure_sheet_core::test_env::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (url, shared) = start_server();
    let mut app = app(&url, &rt);
    builder_ready(&mut app);

    press(&mut app, KeyCode::Enter);
    assert!(is_saving(&app), "the save did not start");
    for code in [
        KeyCode::Enter,
        KeyCode::Esc,
        KeyCode::Char('q'),
        KeyCode::Char('?'),
        KeyCode::F(5),
    ] {
        press(&mut app, code);
        still_in_builder(&app);
    }
    app.handle_event(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 5,
        row: 5,
        modifiers: KeyModifiers::NONE,
    }));
    still_in_builder(&app);
    assert!(
        is_saving(&app),
        "the save ended before the keys were pressed"
    );

    finish(&mut app);
    assert_eq!(creates(&shared), 1);
}

#[test]
fn the_progress_goes_up() {
    adventure_sheet_core::test_env::ensure();
    let _env = adventure_sheet_core::test_env::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (url, _shared) = start_server();
    let mut app = app(&url, &rt);
    builder_ready(&mut app);

    press(&mut app, KeyCode::Enter);
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while let Some(progress) = app.core.saving() {
        seen.push((progress.done, progress.total));
        assert!(Instant::now() < deadline, "the save did not finish");
        app.poll_refreshes();
        std::thread::sleep(Duration::from_millis(2));
    }

    assert!(!seen.is_empty());
    for (done, total) in &seen {
        assert!(done <= total, "{done} of {total}");
    }
    for pair in seen.windows(2) {
        assert!(pair[1].0 >= pair[0].0, "progress fell: {seen:?}");
    }
    assert!(
        seen.iter().any(|(done, _)| *done > 0),
        "progress never moved: {seen:?}"
    );
}

#[test]
fn a_failed_step_keeps_the_builder() {
    adventure_sheet_core::test_env::ensure();
    let _env = adventure_sheet_core::test_env::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (url, shared) = start_server();
    let mut app = app(&url, &rt);
    builder_ready(&mut app);
    fake(&shared).broken = Some("level-up");

    press(&mut app, KeyCode::Enter);
    finish(&mut app);

    let failure = app
        .submission_failure
        .clone()
        .expect("the failure screen is shown");
    assert_eq!(
        failure.character_id,
        Some(character_id().to_string()),
        "the created character is named"
    );
    assert!(
        failure.message.contains("broken on purpose"),
        "{}",
        failure.message
    );
    still_in_builder(&app);

    let log = calls(&shared);
    let created = log
        .iter()
        .position(|c| c == "POST /characters")
        .expect("the character was created");
    assert!(
        !log[created..].iter().any(|c| c == "GET /characters"),
        "the list was reloaded after a failure: {log:?}"
    );
}

#[test]
fn quitting_while_saving_asks_first() {
    adventure_sheet_core::test_env::ensure();
    let _env = adventure_sheet_core::test_env::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (url, _shared) = start_server();
    let mut app = app(&url, &rt);
    builder_ready(&mut app);

    press(&mut app, KeyCode::Enter);
    ctrl_c(&mut app);
    assert!(!app.should_quit, "the first Ctrl+C must not quit");
    assert!(app.quit_asked);

    assert!(is_saving(&app), "the save ended before the second Ctrl+C");
    ctrl_c(&mut app);
    assert!(app.should_quit, "the second Ctrl+C quits");

    finish(&mut app);
}

#[test]
fn the_quit_question_clears_when_the_save_ends() {
    adventure_sheet_core::test_env::ensure();
    let _env = adventure_sheet_core::test_env::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (url, _shared) = start_server();
    let mut app = app(&url, &rt);
    builder_ready(&mut app);

    press(&mut app, KeyCode::Enter);
    ctrl_c(&mut app);
    assert!(app.quit_asked);

    finish(&mut app);
    assert!(
        !app.quit_asked,
        "the question is cleared once the save ends"
    );
    assert!(!app.should_quit);
}

#[test]
fn an_edit_returns_to_the_sheet() {
    adventure_sheet_core::test_env::ensure();
    let _env = adventure_sheet_core::test_env::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (url, shared) = start_server();
    let mut app = app(&url, &rt);

    // Edit mode: the saved character is called "Old", the builder says "Tester".
    let mut b = BuilderState {
        multiclass_entries: vec![fighter(3)],
        ..Default::default()
    };
    b.name.set_value("Tester");
    b.sync_primary_fields_from_entries();
    let baseline = EditBaseline {
        character_id: character_id(),
        character: Character {
            id: character_id(),
            name: "Old".into(),
            ..Character::default()
        },
        name: "Old".into(),
        class_id: b.class_id,
        level: b.level,
        subclass_id: b.subclass_id,
        classes: b.multiclass_entries.clone(),
        proficiencies: Vec::new(),
        completed_points: Vec::new(),
        weapon_mastery_choices: Vec::new(),
        known_spells: Vec::new(),
    };
    b.mode = BuilderMode::Edit {
        character_id: character_id(),
        baseline: Box::new(baseline),
    };
    app.builder = b;
    app.screen = Screen::CharacterBuilder;
    app.builder.step = CharacterCreationStep::Summary;
    app.edit_return_to_sheet = true;

    press(&mut app, KeyCode::Enter);
    finish(&mut app);

    assert_eq!(app.screen, Screen::CharacterSheet);
    assert!(
        app.status_msg.starts_with("Saved."),
        "status: {:?}",
        app.status_msg
    );
    assert_eq!(creates(&shared), 0);
}

#[test]
fn the_popup_says_what_is_saved() {
    adventure_sheet_core::test_env::ensure();
    let _env = adventure_sheet_core::test_env::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (url, _shared) = start_server();
    let mut app = app(&url, &rt);
    builder_ready(&mut app);

    press(&mut app, KeyCode::Enter);
    let mut wide = Terminal::new(TestBackend::new(120, 40)).unwrap();
    wide.draw(|frame| app.render(frame)).unwrap();
    let text = screen_text(&wide);
    assert!(is_saving(&app), "the save ended before the popup was drawn");
    assert!(text.contains("Saving Tester"), "{text}");
    assert!(
        text.contains("0 of") || text.contains("1 of"),
        "no progress label: {text}"
    );
    assert!(text.contains("Ctrl+C"), "{text}");
    assert!(!text.contains("Esc back"), "{text}");

    // Small sizes must not panic.
    for (width, height) in [(50, 12), (30, 6)] {
        let mut small = Terminal::new(TestBackend::new(width, height)).unwrap();
        small.draw(|frame| app.render(frame)).unwrap();
    }
    assert!(is_saving(&app), "the save ended before the small sizes");

    finish(&mut app);
}
