//! Which server the app talks to: found at startup, changed by the player.

use super::App;
use crate::app::ui_state::Screen;
use crate::client::trouble::NotFound;
use crate::client::{ApiClient, BUILT_IN_BASE_URL, DEFAULT_BASE_URL};
use crate::utils::{server, storage};

/// Overrides the saved address for one run. Never saved.
pub const SERVER_ENV: &str = "CAD_API_URL";

/// Where to connect at startup.
#[derive(Debug, PartialEq)]
pub enum StartServer {
    /// Set by [`SERVER_ENV`], so it cannot be changed inside the app.
    Fixed(String),
    Saved(String),
    /// Nothing is configured yet: ask the player.
    Ask,
}

/// Find the server for this run. Fails only on an unusable [`SERVER_ENV`].
pub fn at_startup() -> Result<StartServer, String> {
    storage::adopt_data_without_server(DEFAULT_BASE_URL);
    choose(
        std::env::var(SERVER_ENV).ok(),
        storage::load_config().server_url,
        BUILT_IN_BASE_URL,
    )
}

fn choose(
    env: Option<String>,
    saved: Option<String>,
    built_in: Option<&str>,
) -> Result<StartServer, String> {
    if let Some(url) = env.filter(|url| !url.trim().is_empty()) {
        return server::normalize(&url)
            .map(StartServer::Fixed)
            .map_err(|e| format!("{SERVER_ENV}: {e}"));
    }
    Ok(saved
        .as_deref()
        .or(built_in)
        .and_then(|url| server::normalize(url).ok())
        .map_or(StartServer::Ask, StartServer::Saved))
}

impl App {
    /// Start the app on the server found by [`at_startup`].
    pub fn start(server: StartServer, rt: tokio::runtime::Handle) -> Self {
        match server {
            StartServer::Fixed(url) => {
                let mut app = Self::new(ApiClient::for_server(url), rt);
                app.server_fixed = true;
                app
            }
            StartServer::Saved(url) => Self::new(ApiClient::for_server(url), rt),
            StartServer::Ask => {
                let client = ApiClient::for_server(DEFAULT_BASE_URL.to_string());
                let mut app = Self::without_session(client, rt);
                app.show_server_screen(None);
                app
            }
        }
    }

    /// Let the player change the server, from the login screen or the list.
    pub fn open_server_screen(&mut self) {
        if self.server_fixed {
            self.status_msg = format!("The server is set by {SERVER_ENV}.");
            return;
        }
        let back = self.screen;
        self.show_server_screen(Some(back));
    }

    fn show_server_screen(&mut self, back: Option<Screen>) {
        self.server_input.clear();
        if back.is_some() {
            let address = server::display(self.client.base_url()).to_string();
            self.server_input.set_value(&address);
        }
        self.server_error.clear();
        self.server_back = back;
        self.screen = Screen::Server;
    }

    /// Check the typed address, save it, and move on to that server's login.
    pub fn connect_to_typed_server(&mut self) {
        self.server_error.clear();
        let rt = self.rt.clone();
        let found = server::candidates(self.server_input.value())
            .map_err(NotFound::Other)
            .and_then(|urls| rt.block_on(ApiClient::find_server(&urls)));
        let url = match found {
            Ok(url) => url,
            Err(e) => {
                self.core.note_not_found(&e);
                self.server_error = e.to_string();
                return;
            }
        };
        self.core.forget_not_found();

        let config = storage::Config {
            server_url: Some(url.clone()),
        };
        if let Err(e) = storage::save_config(&config) {
            self.server_error = format!("Could not save the address: {e}");
            return;
        }

        if url == self.client.base_url()
            && let Some(back) = self.server_back.take()
        {
            self.screen = back;
            return;
        }
        // A fresh app, so nothing loaded from the old server can be shown,
        // cached or sent to the new one.
        let new = Self::new(ApiClient::for_server(url), rt);
        let old = std::mem::replace(self, new);
        self.dice_screen = old.dice_screen;
        self.fx = old.fx;
        self.open_page = old.open_page;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::character::Character;
    use crate::utils::storage::Session;
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    /// A server that answers the health check with `health` and everything
    /// else with 404. Returns its address and the requests it received.
    fn fake_server(health: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                let (status, body) = if request.starts_with("GET /api/v1/check_health ") {
                    ("200 OK", health)
                } else {
                    ("404 Not Found", "")
                };
                seen.lock().unwrap().push(request);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (address, requests)
    }

    /// Runs `test` with empty storage folders of its own.
    fn with_empty_storage(test: impl FnOnce(tokio::runtime::Handle)) {
        adventure_sheet_core::test_env::ensure();
        let _lock = adventure_sheet_core::test_env::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("cad_server_{}", uuid::Uuid::new_v4()));
        let vars = ["XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME"];
        let saved = vars.map(std::env::var_os);
        for var in vars {
            // SAFETY: serialized by ENV_LOCK; restored below.
            unsafe { std::env::set_var(var, dir.join(var)) };
        }
        let rt = tokio::runtime::Runtime::new().unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            test(rt.handle().clone());
        }));
        for (var, old) in vars.iter().zip(saved) {
            // SAFETY: as above.
            unsafe {
                match old {
                    Some(old) => std::env::set_var(var, old),
                    None => std::env::remove_var(var),
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }

    fn press(app: &mut App, code: KeyCode) {
        app.handle_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
    }

    fn enter_address(app: &mut App, address: &str) {
        app.server_input.clear();
        for c in address.chars() {
            press(app, KeyCode::Char(c));
        }
        press(app, KeyCode::Enter);
    }

    #[test]
    fn environment_wins_over_saved_and_built_in_addresses() {
        let some = |s: &str| Some(s.to_string());
        assert_eq!(
            choose(
                some("http://env:1"),
                some("https://saved"),
                Some("https://built")
            ),
            Ok(StartServer::Fixed("http://env:1/api/v1".into()))
        );
        assert_eq!(
            choose(some(" "), some("https://saved"), Some("https://built")),
            Ok(StartServer::Saved("https://saved/api/v1".into()))
        );
        assert_eq!(
            choose(None, None, Some("https://built/api/v1")),
            Ok(StartServer::Saved("https://built/api/v1".into()))
        );
        assert_eq!(choose(None, None, None), Ok(StartServer::Ask));
        assert_eq!(choose(None, some("::"), None), Ok(StartServer::Ask));
        assert!(choose(some("postgres://db"), some("https://saved"), None).is_err());
    }

    #[test]
    fn first_run_asks_for_the_address_and_remembers_it() {
        with_empty_storage(|rt| {
            assert_eq!(at_startup(), Ok(StartServer::Ask));
            let mut app = App::start(StartServer::Ask, rt);
            assert!(app.screen == Screen::Server);

            let (other, _) = fake_server("<html>hello</html>");
            enter_address(&mut app, &other);
            assert!(app.screen == Screen::Server);
            assert!(app.server_error.contains("not an Adventure Sheet server"));

            enter_address(&mut app, "127.0.0.1:9");
            assert!(app.server_error.contains("Could not reach"));
            assert_eq!(at_startup(), Ok(StartServer::Ask), "nothing saved yet");

            let (ours, _) = fake_server("Server Good");
            enter_address(&mut app, &ours);
            assert!(app.screen == Screen::Login);
            let url = format!("http://{ours}/api/v1");
            assert_eq!(app.client.base_url(), url);
            assert_eq!(at_startup(), Ok(StartServer::Saved(url)));
        });
    }

    #[test]
    fn letting_go_of_a_key_types_nothing() {
        use crossterm::event::KeyEventKind;
        with_empty_storage(|rt| {
            let mut app = App::start(StartServer::Ask, rt);
            app.server_input.clear();
            for kind in [KeyEventKind::Press, KeyEventKind::Release] {
                let code = KeyCode::Char('a');
                let key = KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind);
                app.handle_event(Event::Key(key));
            }
            assert_eq!(app.server_input.value(), "a");
        });
    }

    #[test]
    fn switching_keeps_tokens_and_characters_with_their_server() {
        with_empty_storage(|rt| {
            let (first, _) = fake_server("Server Good");
            let (second, requests) = fake_server("Server Good");
            let url = format!("http://{first}/api/v1");
            let mut app = App::start(StartServer::Saved(url), rt);
            app.storage.save_session(&Session {
                token: Some("first-token".into()),
            });
            app.storage
                .save_cache("characters.json", &vec![Character::default()]);
            app.client.set_token("first-token".into());
            app.characters = vec![Character::default()];
            app.builder.name.set_value("Draft on first");
            assert!(app.save_draft());
            app.screen = Screen::CharacterList;

            press(&mut app, KeyCode::Char('s'));
            assert!(app.screen == Screen::Server);
            press(&mut app, KeyCode::Esc);
            assert!(app.screen == Screen::CharacterList, "Esc goes back");

            press(&mut app, KeyCode::Char('S'));
            enter_address(&mut app, &second);
            assert!(app.screen == Screen::Login);
            assert!(app.characters.is_empty());
            assert!(app.storage.load_session().token.is_none());
            assert!(!app.storage.draft_path().exists());
            app.fetch_characters();
            assert!(app.characters.is_empty(), "no cache from the first server");
            for request in requests.lock().unwrap().iter() {
                assert!(!request.contains("first-token"));
            }

            press(&mut app, KeyCode::F(3));
            enter_address(&mut app, &first);
            assert!(app.screen == Screen::CharacterList, "still logged in there");
            assert_eq!(app.characters.len(), 1);
            assert!(app.storage.draft_path().exists());
        });
    }

    #[test]
    fn compendium_requests_carry_the_login() {
        with_empty_storage(|rt| {
            let (address, requests) = fake_server("Server Good");
            let url = format!("http://{address}/api/v1");
            let mut app = App::start(StartServer::Fixed(url), rt);
            app.client.set_token("my-token".into());
            app.fetch_compendium_data();
            let requests = requests.lock().unwrap();
            assert!(requests.len() >= 9);
            for request in requests.iter() {
                assert!(request.contains("Bearer my-token"), "{request}");
            }
        });
    }

    #[test]
    fn address_from_the_environment_cannot_be_changed_in_the_app() {
        with_empty_storage(|rt| {
            let fixed = StartServer::Fixed("http://127.0.0.1:9/api/v1".into());
            let mut app = App::start(fixed, rt);
            press(&mut app, KeyCode::F(3));
            assert!(app.screen == Screen::Login);
            assert!(app.status_msg.contains(SERVER_ENV));
        });
    }

    #[test]
    fn data_from_before_server_addresses_moves_to_the_default_server() {
        with_empty_storage(|_| {
            let folder = |var| {
                std::path::PathBuf::from(std::env::var_os(var).unwrap()).join("cli-adventure-sheet")
            };
            let (config, cache, data) = (
                folder("XDG_CONFIG_HOME"),
                folder("XDG_CACHE_HOME"),
                folder("XDG_DATA_HOME"),
            );
            let id = uuid::Uuid::new_v4();
            for (dir, name, content) in [
                (&config, "session.json".to_string(), r#"{"token":"old"}"#),
                (&config, format!("uses_{id}.json"), r#"{"Rage":2}"#),
                (&cache, "characters.json".to_string(), "[]"),
                (&data, "builder_draft.json".to_string(), "{}"),
            ] {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(dir.join(name), content).unwrap();
            }

            let url = server::normalize(DEFAULT_BASE_URL).unwrap();
            for _ in 0..2 {
                assert_eq!(at_startup(), Ok(StartServer::Saved(url.clone())));
                let storage = storage::StorageManager::for_server(&url).unwrap();
                assert_eq!(storage.load_session().token.as_deref(), Some("old"));
                assert_eq!(storage.load_spent_uses(id)["Rage"], 2);
                assert!(storage.cache_path("characters.json").exists());
                assert!(storage.draft_path().exists());
            }
            assert!(!config.join("session.json").exists());
        });
    }

    #[cfg(unix)]
    #[test]
    fn session_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        with_empty_storage(|_| {
            let storage = storage::StorageManager::for_server("http://localhost/api/v1").unwrap();
            storage.save_session(&Session {
                token: Some("t".into()),
            });
            let mode = std::fs::metadata(storage.session_path())
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        });
    }
}
