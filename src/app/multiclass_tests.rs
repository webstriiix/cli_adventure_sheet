use crate::app::ui_state::EditSection;
use crate::app::{App, LevelUpPrompt};
use crate::client::ApiClient;
use crate::models::character::Character;
use crossterm::event::{KeyCode, KeyEvent};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

const WIZARD: i32 = 7;
const TACTICIAN: i32 = 5;
const SUBCLASS: i32 = 70;

type Patches = Arc<Mutex<Vec<(String, Value)>>>;

/// A backend that records every PATCH. Like the real one it refuses a
/// class PATCH without a level.
fn fake_backend() -> (String, Patches) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let patches = Patches::default();
    let seen = patches.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.unwrap());
            let mut head = Vec::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                head.push(line.to_lowercase());
            }
            let Some(request) = head.first().cloned() else {
                continue;
            };
            let length = head
                .iter()
                .find_map(|h| h.strip_prefix("content-length:"))
                .map_or(0, |n| n.trim().parse().unwrap());
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();

            let (status, reply) = if request.starts_with("patch") {
                let body: Value = serde_json::from_slice(&body).unwrap();
                let ok = body["level"].is_i64();
                let path = request.split(' ').nth(1).unwrap().to_string();
                seen.lock().unwrap().push((path, body));
                if ok {
                    (
                        "200 OK",
                        serde_json::to_value(Character::default()).unwrap(),
                    )
                } else {
                    (
                        "422 Unprocessable Entity",
                        json!({"error": "missing level"}),
                    )
                }
            } else {
                let taken = |id: i32, level: i32, is_primary: bool| {
                    json!({"class_id": id, "class_name": "", "class_source": "",
                           "level": level, "is_primary": is_primary})
                };
                let classes = [taken(TACTICIAN, 3, false), taken(WIZARD, 5, true)];
                ("200 OK", json!(classes))
            };
            let reply = reply.to_string();
            let _ = write!(
                reader.get_mut(),
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    (url, patches)
}

/// Wizard 5 / Tactician 3, about to pick a subclass of `class_id`.
fn wizard_5_tactician_3(rt: &tokio::runtime::Runtime, url: String, class_id: i32) -> App {
    let mut app = App::new(ApiClient::with_base_url(url), rt.handle().clone());
    let taken = |id: i32, level: i32, is_primary: bool| {
        serde_json::from_value(json!({
            "id": 0, "character_id": uuid::Uuid::nil(), "class_id": id,
            "level": level, "is_primary": is_primary, "subclass_id": null,
        }))
        .unwrap()
    };
    // The primary class is not the first one.
    app.char_classes = vec![taken(TACTICIAN, 3, false), taken(WIZARD, 5, true)];
    app.active_class_id = WIZARD;
    app.active_total_level = Some(8);
    app.active_character = Some(Character::default());
    app.class_detail = Some(
        serde_json::from_value(json!({
            "class": {
                "id": class_id, "name": "Class", "source_slug": "XPHB", "hit_die": 6,
                "proficiency_saves": [], "weapon_proficiencies": [],
                "armor_proficiencies": [], "skill_choices": [], "starting_equipment": [],
            },
            "features": [],
            "subclasses": [{"features": [], "subclass": {
                "id": SUBCLASS, "name": "Sub", "short_name": "Sub", "source_slug": "XPHB",
                "class_name": "Class", "class_source": "XPHB", "unlock_level": 3,
            }}],
        }))
        .unwrap(),
    );
    app
}

fn levels(app: &App) -> Vec<(i32, i32)> {
    app.char_classes
        .iter()
        .map(|cc| (cc.class_id, cc.level))
        .collect()
}

#[test]
fn picking_a_subclass_sends_the_level_of_that_class() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    for (class_id, level) in [(WIZARD, 5), (TACTICIAN, 3)] {
        // From the sheet, and from the level-up prompt of the edit screen.
        for from_prompt in [false, true] {
            let (url, patches) = fake_backend();
            let mut app = wizard_5_tactician_3(&rt, url, class_id);
            if from_prompt {
                app.edit_section = EditSection::LevelUpChoice;
                app.level_up_current = Some(LevelUpPrompt::SubclassChoice {
                    class_id,
                    class_name: "Class".into(),
                });
                crate::app::events::edit::handle_edit_character_key(
                    &mut app,
                    KeyEvent::from(KeyCode::Enter),
                );
            } else {
                app.subclass_picker_class_id = class_id;
                app.confirm_subclass_pick();
                assert_eq!(app.status_msg, "Subclass set: Sub");
            }

            let patches = patches.lock().unwrap();
            assert_eq!(patches.len(), 1, "{patches:?}");
            let (path, body) = &patches[0];
            assert!(path.ends_with(&format!("/classes/{class_id}")), "{path}");
            assert_eq!(body, &json!({"level": level, "subclass_id": SUBCLASS}));
            assert_eq!(levels(&app), [(TACTICIAN, 3), (WIZARD, 5)]);
        }
    }
}

#[test]
fn a_refused_subclass_is_not_reported_as_set() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (url, _patches) = fake_backend();
    let mut app = wizard_5_tactician_3(&rt, url, TACTICIAN);
    // Without the class entry there is no level to send.
    app.char_classes.clear();
    app.subclass_picker_class_id = TACTICIAN;
    app.confirm_subclass_pick();
    assert!(app.status_msg.contains("Failed"), "{}", app.status_msg);
}
