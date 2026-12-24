use super::*;
use crate::models::character::Character;
use crate::utils::storage::{
    COMPENDIUM_CACHE_VERSION, CharacterListCache, CompendiumCache, FullCharacterCache,
};
use adventure_sheet_core::refresh::{COMPENDIUM_FILE, LIST_FILE, REFUSED, sheet_file};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// A backend with one character that can be put to sleep: requests are
/// accepted, but not answered until it wakes up.
#[derive(Clone)]
struct Backend {
    state: Arc<(Mutex<State>, Condvar)>,
    url: String,
}

struct State {
    asleep: bool,
    character: Character,
    /// Answer everything with this status instead.
    broken: Option<u16>,
    writes: Vec<String>,
}

impl Backend {
    fn start(character: Character) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/v1", listener.local_addr().unwrap());
        let state = State {
            asleep: false,
            character,
            broken: None,
            writes: Vec::new(),
        };
        let backend = Self {
            state: Arc::new((Mutex::new(state), Condvar::new())),
            url,
        };
        let server = backend.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let server = server.clone();
                std::thread::spawn(move || server.answer(stream.unwrap()));
            }
        });
        backend
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.0.lock().unwrap());
        self.state.1.notify_all();
    }

    fn writes(&self) -> usize {
        self.state.0.lock().unwrap().writes.len()
    }

    fn answer(&self, mut stream: std::net::TcpStream) {
        let mut buf = [0u8; 16384];
        let n = stream.read(&mut buf).unwrap_or(0);
        let request = String::from_utf8_lossy(&buf[..n]).into_owned();
        let mut words = request.split_whitespace();
        let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));

        let guard = self.state.0.lock().unwrap();
        let mut state = self.state.1.wait_while(guard, |s| s.asleep).unwrap();
        if method != "GET" {
            state.writes.push(format!("{method} {path}"));
        }
        let one = serde_json::to_string(&state.character).unwrap();
        let path = path.trim_start_matches("/api/v1");
        let (status, body) = if let Some(status) = state.broken {
            (status, String::new())
        } else if path == "/characters" {
            (200, format!("[{one}]"))
        } else if path == format!("/characters/{}", state.character.id) {
            (200, one)
        } else if ["/classes", "/races", "/spells", "/items", "/feats"]
            .iter()
            .any(|p| path.starts_with(p))
        {
            (200, "[]".into())
        } else {
            (404, String::new())
        };
        drop(state);
        let _ = write!(
            stream,
            "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
    }
}

fn character(hp: i32) -> Character {
    Character {
        id: Uuid::new_v4(),
        name: "Tester".into(),
        max_hp: 30,
        current_hp: hp,
        ..Character::default()
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Runtime::new().unwrap()
}

/// An app on the character list with a saved copy of `saved`.
fn app_with_copy(backend: &Backend, saved: &Character, rt: &tokio::runtime::Runtime) -> App {
    let client = ApiClient::for_server(backend.url.clone());
    let mut app = App::new(client, rt.handle().clone());
    save_copy(&app, saved);
    app.characters = vec![saved.clone()];
    app.screen = Screen::CharacterList;
    app
}

fn save_copy(app: &App, saved: &Character) {
    let copy = FullCharacterCache {
        character: saved.clone(),
        spell_sources: vec![(7, "Spellbook".into())],
        weapon_masteries: vec!["Longsword".into()],
        ..Default::default()
    };
    app.storage.save_cache(&sheet_file(saved.id), &copy);
}

fn press(app: &mut App, code: KeyCode) {
    app.handle_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
}

fn hp(app: &App) -> i32 {
    app.active_character.as_ref().unwrap().current_hp
}

#[test]
fn sheet_opens_from_the_copy_and_refuses_changes_until_the_server_answers() {
    let rt = runtime();
    let old = character(30);
    let backend = Backend::start(Character {
        current_hp: 12,
        ..old.clone()
    });
    let mut app = app_with_copy(&backend, &old, &rt);
    backend.change(|s| s.asleep = true);

    let started = Instant::now();
    press(&mut app, KeyCode::Enter);
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(app.screen == Screen::CharacterSheet);
    assert_eq!(hp(&app), 30);
    assert!(app.refresh_label().unwrap().starts_with("saved copy"));

    // Inspiration, death save, slot, raw edit: none may reach the server.
    for key in ['i', 's', 'S', 'E', 'e'] {
        app.status_msg.clear();
        press(&mut app, KeyCode::Char(key));
        assert_eq!(app.status_msg, REFUSED, "{key}");
        assert!(app.screen == Screen::CharacterSheet);
    }
    assert_eq!(app.death_saves_success, 0);
    // Reading works, and the tab stays where it is.
    press(&mut app, KeyCode::Down);
    let tab = app.sheet_tab_index;
    assert_eq!(tab, 1);

    backend.change(|s| s.asleep = false);
    app.wait_for_refreshes();
    assert_eq!(backend.writes(), 0);
    assert_eq!(hp(&app), 12);
    assert_eq!(app.sheet_tab_index, tab);
    assert!(app.status_msg.is_empty());
    assert_eq!(app.refresh_label(), None);

    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Char('i'));
    assert_eq!(backend.writes(), 1, "changes are saved again");
}

#[test]
fn failed_requests_do_not_empty_the_copy() {
    let rt = runtime();
    let old = character(30);
    let backend = Backend::start(Character {
        current_hp: 5,
        ..old.clone()
    });
    let mut app = app_with_copy(&backend, &old, &rt);

    // Only the character itself is answered; every other part gets a 404.
    app.open_character(old.id);
    app.wait_for_refreshes();
    assert_eq!(hp(&app), 5);
    let copy: FullCharacterCache = app.storage.load_cache(&sheet_file(old.id)).unwrap();
    assert_eq!(copy.character.current_hp, 5);
    assert_eq!(copy.weapon_masteries, ["Longsword"]);
    assert_eq!(copy.spell_sources, [(7, "Spellbook".to_string())]);

    backend.change(|s| s.broken = Some(503));
    app.open_character(old.id);
    app.wait_for_refreshes();
    assert!(app.screen == Screen::CharacterSheet);
    assert_eq!(hp(&app), 5);
    assert_eq!(app.refresh_label(), Some("server not running, saved copy"));
}

#[test]
fn changes_are_in_the_copy_after_leaving_the_sheet() {
    let rt = runtime();
    let ours = character(30);
    let backend = Backend::start(ours.clone());
    let mut app = app_with_copy(&backend, &ours, &rt);
    app.open_character(ours.id);
    app.wait_for_refreshes();

    app.spell_slots_used[2] = 1;
    app.hit_dice_used[1] = 2;
    app.active_character.as_mut().unwrap().current_hp = 9;
    backend.change(|s| {
        s.character.current_hp = 9;
        s.asleep = true;
    });
    press(&mut app, KeyCode::Esc);
    assert!(app.screen == Screen::CharacterList);
    assert_eq!(app.characters[0].current_hp, 9);

    // The list is not confirmed yet, so nothing may be edited from it.
    press(&mut app, KeyCode::Char('d'));
    assert!(!app.delete_confirm);
    assert_eq!(app.status_msg, REFUSED);

    press(&mut app, KeyCode::Enter);
    assert_eq!(hp(&app), 9);
    assert_eq!(app.spell_slots_used[2], 1);
    assert_eq!(app.hit_dice_used[1], 2);
    backend.change(|s| s.asleep = false);
}

#[test]
fn a_late_answer_does_not_replace_what_is_on_screen() {
    let rt = runtime();
    let ours = character(30);
    let backend = Backend::start(Character {
        current_hp: 12,
        ..ours.clone()
    });
    let mut app = app_with_copy(&backend, &ours, &rt);

    // Back on the list: only the copy is updated.
    backend.change(|s| s.asleep = true);
    app.open_character(ours.id);
    press(&mut app, KeyCode::Esc);
    backend.change(|s| s.asleep = false);
    app.wait_for_refreshes();
    assert!(app.screen == Screen::CharacterList);
    let copy: FullCharacterCache = app.storage.load_cache(&sheet_file(ours.id)).unwrap();
    assert_eq!(copy.character.current_hp, 12);

    // Another character is open: the first answer is not shown on it.
    let other = character(21);
    save_copy(&app, &other);
    backend.change(|s| s.asleep = true);
    app.open_character(ours.id);
    app.open_character(other.id);
    backend.change(|s| s.asleep = false);
    app.wait_for_refreshes();
    assert_eq!(app.active_character.as_ref().unwrap().id, other.id);
    assert_eq!(hp(&app), 21);

    // Logged out: the list of the old login does not come back.
    app.screen = Screen::CharacterList;
    app.refresh_characters();
    app.logout();
    assert!(!app.refreshing());
}

#[test]
fn start_shows_the_saved_list_while_the_server_sleeps() {
    let rt = runtime();
    let ours = character(30);
    let backend = Backend::start(Character {
        name: "Renamed".into(),
        ..ours.clone()
    });
    let start = || {
        App::new(
            ApiClient::for_server(backend.url.clone()),
            rt.handle().clone(),
        )
    };

    // Other tests move the storage for a while, and both apps need the same one.
    adventure_sheet_core::test_env::ensure();
    let env = adventure_sheet_core::test_env::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let storage = start().storage.clone();
    storage.save_session(&crate::utils::storage::Session {
        token: Some("t".into()),
    });
    let compendium = CompendiumCache {
        version: COMPENDIUM_CACHE_VERSION,
        ..Default::default()
    };
    storage.save_cache(COMPENDIUM_FILE, &compendium);
    let list = CharacterListCache {
        characters: vec![ours.clone()],
        levels: HashMap::new(),
    };
    storage.save_cache(LIST_FILE, &list);

    backend.change(|s| s.asleep = true);
    let mut app = start();
    drop(env);
    assert!(app.screen == Screen::CharacterList);
    assert_eq!(app.characters[0].name, "Tester");

    backend.change(|s| s.asleep = false);
    app.wait_for_refreshes();
    assert_eq!(app.characters[0].name, "Renamed");
    assert!(!app.refreshing(), "the copy is recent");
}
