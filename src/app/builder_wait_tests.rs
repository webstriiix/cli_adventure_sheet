//! The builder must not wait for a slow server on every key.

use super::*;
use adventure_sheet_core::models::character::DecisionStatus;
use adventure_sheet_core::refresh::COMPENDIUM_FILE;
use adventure_sheet_core::test_env;
use adventure_sheet_core::utils::storage::CompendiumCache;
use crossterm::event::{KeyEvent, KeyModifiers};
use serde_json::json;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CLASSES: [&str; 4] = ["Bard", "Cleric", "Druid", "Fighter"];

/// How long the server takes for each answer.
const DELAY: Duration = Duration::from_millis(150);

type Requests = Arc<Mutex<Vec<String>>>;

fn class(id: usize) -> serde_json::Value {
    json!({
        "id": id, "name": CLASSES[id], "source_slug": "XPHB", "hit_die": 8,
        "skill_choices": [], "starting_equipment": {}
    })
}

/// A server with four classes, each with one choice at level 1 and at 4.
fn start_server() -> (String, Requests) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/api/v1", listener.local_addr().unwrap());
    let requests = Requests::default();
    let log = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let log = log.clone();
            std::thread::spawn(move || answer(stream.unwrap(), &log));
        }
    });
    (url, requests)
}

fn answer(mut stream: std::net::TcpStream, log: &Requests) {
    let mut request = String::new();
    let mut buf = [0u8; 4096];
    // Headers and body can arrive apart.
    while !request.contains("\r\n\r\n") || (request.starts_with("POST") && !request.ends_with('}'))
    {
        match stream.read(&mut buf) {
            Ok(n) if n > 0 => request.push_str(&String::from_utf8_lossy(&buf[..n])),
            _ => return,
        }
    }
    let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
    log.lock().unwrap().push(path.clone());
    std::thread::sleep(DELAY);

    let id = CLASSES
        .iter()
        .position(|c| request.contains(&format!("/classes/{c}/")) || request.contains(c));
    let body = match id {
        Some(id) if path.ends_with("/progression/preview") => {
            let asked = request.split("\r\n\r\n").nth(1).unwrap_or("");
            let asked: serde_json::Value = serde_json::from_str(asked).unwrap();
            let level = asked["classes"][0]["level"].as_i64().unwrap();
            let points: Vec<_> = [1, 4]
                .iter()
                .map(|at| {
                    json!({
                        "level": at, "choice_type": "skill", "required_count": 1,
                        "current_choices": [], "class_name": CLASSES[id],
                        "source_slug": "XPHB",
                        "status": if *at > level { "locked" } else { "pending" }
                    })
                })
                .collect();
            json!({ "total_level": level, "decision_points": points })
        }
        Some(id) => json!({ "class": class(id), "features": [], "subclasses": [] }),
        None => json!([]),
    }
    .to_string();
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// An app that keeps its files where the other apps of this test do. The headless
/// tests move the folders of the whole process for a while.
fn new_app(url: &str, rt: &tokio::runtime::Runtime) -> App {
    test_env::ensure();
    let _guard = test_env::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    App::new(ApiClient::for_server(url.to_string()), rt.handle().clone())
}

fn app(url: &str, rt: &tokio::runtime::Runtime) -> App {
    let mut app = new_app(url, rt);
    app.classes = (0..CLASSES.len())
        .map(|id| serde_json::from_value(class(id)).unwrap())
        .collect();
    app.all_items = vec![
        serde_json::from_value(json!({
            "id": 1, "name": "Rope", "source_id": 2
        }))
        .unwrap(),
    ];
    app.storage
        .save_cache(COMPENDIUM_FILE, &CompendiumCache::default());
    app.screen = Screen::CharacterList;
    app
}

/// Press a key, and return how long the app was stuck on it.
fn press(app: &mut App, code: KeyCode) -> Duration {
    let started = Instant::now();
    app.handle_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
    started.elapsed()
}

fn shown_class(app: &App) -> Option<&str> {
    app.class_detail.as_ref().map(|d| d.class.name.as_str())
}

#[test]
fn the_class_step_does_not_wait_for_the_server() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (url, requests) = start_server();
    let mut first = app(&url, &rt);

    // Moving never waits, not even while nothing has arrived yet.
    let mut stuck = press(&mut first, KeyCode::Char('n'));
    for _ in 0..3 {
        stuck += press(&mut first, KeyCode::Down);
    }
    assert!(stuck < DELAY, "stuck for {stuck:?}");
    first.wait_for_refreshes();
    assert_eq!(shown_class(&first), Some("Fighter"));

    // From here on everything is known.
    requests.lock().unwrap().clear();
    press(&mut first, KeyCode::Up);
    assert_eq!(shown_class(&first), Some("Druid"));
    press(&mut first, KeyCode::Enter);
    for _ in 0..3 {
        press(&mut first, KeyCode::Char('+'));
    }
    assert_eq!(first.builder.level, 4);
    let status = |app: &App| -> Vec<_> {
        let manifest = app.builder.progression_manifest.as_ref().unwrap();
        assert_eq!(manifest.class_name, "Druid");
        manifest.decision_points.iter().map(|p| p.status).collect()
    };
    assert_eq!(status(&first), [DecisionStatus::Pending; 2]);
    press(&mut first, KeyCode::Char('-'));
    assert_eq!(
        status(&first),
        [DecisionStatus::Pending, DecisionStatus::Locked]
    );
    assert_eq!(*requests.lock().unwrap(), [""; 0]);

    // The next run has it all from the saved copy.
    first.discard_draft();
    let mut second = app_with_saved_rules(&url, &rt);
    press(&mut second, KeyCode::Char('n'));
    press(&mut second, KeyCode::Down);
    assert_eq!(shown_class(&second), Some("Cleric"));
    assert!(!second.refreshing());
    assert_eq!(*requests.lock().unwrap(), [""; 0]);

    // A newer compendium can have other rules.
    second
        .storage
        .save_cache(COMPENDIUM_FILE, &CompendiumCache::default());
    second.prepare_builder();
    assert!(second.refreshing());
}

/// Like [`app`], but the compendium stays as old as it is.
fn app_with_saved_rules(url: &str, rt: &tokio::runtime::Runtime) -> App {
    let compendium = new_app(url, rt).storage.cache_path(COMPENDIUM_FILE);
    let written = std::fs::metadata(&compendium).unwrap().modified().unwrap();
    let app = app(url, rt);
    let file = std::fs::File::options()
        .write(true)
        .open(compendium)
        .unwrap();
    file.set_modified(written).unwrap();
    app
}
