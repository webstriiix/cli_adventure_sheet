//! Key handling for the import-from-JSON popup. The import itself is in the core
//! library.

use crossterm::event::{KeyCode, KeyEvent};

use crate::app::App;
use crate::app::ui_state::ImportPrompt;
use crate::widgets::text_input::{TextInputState, handle_text_input_key};
use adventure_sheet_core::import::PreparedImport;

pub fn open_import_prompt(app: &mut App) {
    app.status_msg.clear();
    app.import_prompt = Some(ImportPrompt::Path {
        input: TextInputState::new(0),
        errors: Vec::new(),
    });
}

pub fn handle_import_key(app: &mut App, key: KeyEvent) {
    match (app.import_prompt.take(), key.code) {
        (Some(ImportPrompt::Path { .. }), KeyCode::Esc) => {
            app.status_msg = "Import cancelled.".to_string();
        }
        (Some(ImportPrompt::Path { input, .. }), KeyCode::Enter) => {
            app.import_prompt = Some(match load(app, input.value()) {
                Ok(prepared) => ImportPrompt::Review(Box::new(prepared)),
                Err(errors) => ImportPrompt::Path { input, errors },
            });
        }
        (Some(ImportPrompt::Path { mut input, errors }), _) => {
            handle_text_input_key(&mut input, key);
            app.import_prompt = Some(ImportPrompt::Path { input, errors });
        }
        (Some(ImportPrompt::Review(_)), KeyCode::Esc) => open_import_prompt(app),
        (Some(ImportPrompt::Review(prepared)), KeyCode::Enter) => run(app, &prepared),
        (other, _) => app.import_prompt = other,
    }
}

/// Turn typed text into a path: drops surrounding quotes and expands `~/`.
fn expand_path(typed: &str, home: Option<&std::path::Path>) -> std::path::PathBuf {
    let typed = typed.trim();
    let typed = ['"', '\'']
        .into_iter()
        .find_map(|q| typed.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(typed);
    let in_home = typed
        .strip_prefix("~/")
        .or_else(|| typed.strip_prefix("~\\").filter(|_| cfg!(windows)));
    match (in_home, home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => typed.into(),
    }
}

fn load(app: &mut App, typed: &str) -> Result<PreparedImport, Vec<String>> {
    if typed.trim().is_empty() {
        return Err(vec!["Type the path of a JSON file".to_string()]);
    }
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf());
    let path = expand_path(typed, home.as_deref());
    let text = std::fs::read_to_string(&path)
        .map_err(|e| vec![format!("Cannot read {}: {e}", path.display())])?;
    app.prepare_import(&text)
}

/// Run a confirmed import, then open the new character's sheet.
fn run(app: &mut App, prepared: &PreparedImport) {
    let imported = app.run_import(prepared);
    app.fetch_characters();
    match imported {
        Ok(character_id) => {
            if let Some(id) = character_id {
                app.load_character_sheet(id);
            }
            app.status_msg = format!("{} imported.", prepared.name);
        }
        // The popup wraps long messages; the status bar would cut them off.
        Err(errors) => {
            app.import_prompt = Some(ImportPrompt::Path {
                input: TextInputState::new(0),
                errors,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    #[test]
    fn typed_path_is_cleaned_up() {
        let home = Some(Path::new("/home/user"));
        for (typed, expected) in [
            ("biru.json", "biru.json"),
            ("  /tmp/a b.json ", "/tmp/a b.json"),
            ("'/tmp/a b.json'", "/tmp/a b.json"),
            ("~/Downloads/biru.json", "/home/user/Downloads/biru.json"),
            ("\"~/biru.json\"", "/home/user/biru.json"),
        ] {
            assert_eq!(expand_path(typed, home), PathBuf::from(expected), "{typed}");
        }
        if cfg!(windows) {
            let path = expand_path("~\\Downloads\\biru.json", home);
            assert_eq!(path, PathBuf::from("/home/user/Downloads/biru.json"));
        }
    }
}
