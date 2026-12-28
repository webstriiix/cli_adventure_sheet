//! Saves the open character as a file: a PDF, or JSON for a virtual tabletop.

use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent};

use crate::app::App;
use crate::app::ui_state::ExportKind;

pub fn open(app: &mut App) {
    if app.active_character.is_some() {
        app.status_msg.clear();
        app.export_menu = Some(0);
    }
}

/// Keys while the menu is open.
pub fn handle_key(app: &mut App, key: KeyEvent) {
    let Some(selected) = &mut app.export_menu else {
        return;
    };
    let count = ExportKind::ALL.len();
    let kind = match key.code {
        KeyCode::Esc | KeyCode::Char('q' | 'x') => {
            app.export_menu = None;
            return;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            *selected = (*selected + count - 1) % count;
            return;
        }
        KeyCode::Down => {
            *selected = (*selected + 1) % count;
            return;
        }
        KeyCode::Enter => ExportKind::ALL[*selected],
        KeyCode::Char(c) => match ExportKind::ALL.into_iter().find(|kind| kind.key() == c) {
            Some(kind) => kind,
            None => return,
        },
        _ => return,
    };
    app.export_menu = None;
    app.status_msg = match folder() {
        Some(folder) => save_in(app, kind, &folder),
        None => "There is no folder to save the character in".into(),
    };
}

/// Downloads, or else the home folder.
fn folder() -> Option<PathBuf> {
    let folders = directories::UserDirs::new()?;
    let downloads = folders.download_dir().filter(|folder| folder.is_dir());
    Some(downloads.unwrap_or(folders.home_dir()).to_path_buf())
}

/// Saves it and says where, or what went wrong.
fn save_in(app: &App, kind: ExportKind, folder: &Path) -> String {
    let made = match kind {
        ExportKind::Pdf => app
            .character_pdf()
            .map(|pdf| (pdf.name, pdf.bytes, pdf.loses_letters)),
        ExportKind::TableFile => app
            .table_file()
            .map(|(name, text)| (name, text.into_bytes(), false)),
    };
    let Some((name, bytes, loses_letters)) = made else {
        return "No character is open".into();
    };
    let file = folder.join(name);
    let note = if loses_letters {
        " (some letters cannot be printed)"
    } else {
        ""
    };
    match std::fs::write(&file, bytes) {
        Ok(()) => format!("Saved{note}: {}", file.display()),
        Err(error) => format!("Cannot save {}: {error}", file.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ApiClient;
    use crate::models::character::Character;

    #[test]
    fn saves_the_open_character() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let client = ApiClient::with_base_url("http://127.0.0.1:1".into());
        let mut app = App::new(client, rt.handle().clone());
        let folder = std::env::temp_dir().join(format!("table-file-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(
            save_in(&app, ExportKind::TableFile, &folder),
            "No character is open"
        );
        app.active_character = Some(Character {
            name: "Biru".into(),
            max_hp: 30,
            ..Default::default()
        });
        let file = folder.join("Biru (Adventure Table).json");
        assert_eq!(
            save_in(&app, ExportKind::TableFile, &folder),
            format!("Saved: {}", file.display())
        );
        assert!(
            std::fs::read_to_string(file)
                .unwrap()
                .contains("\"max\": 30")
        );
        app.active_character.as_mut().unwrap().name = "曹操".into();
        let saved = save_in(&app, ExportKind::Pdf, &folder);
        let file = folder.join("曹操 (Character Sheet).pdf");
        let note = "Saved (some letters cannot be printed)";
        assert_eq!(saved, format!("{note}: {}", file.display()));
        assert!(std::fs::read(file).unwrap().starts_with(b"%PDF-"));
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(save_in(&app, ExportKind::TableFile, &folder).starts_with("Cannot save "));
    }

    #[test]
    fn the_menu_opens_moves_and_closes() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let client = ApiClient::with_base_url("http://127.0.0.1:1".into());
        let mut app = App::new(client, rt.handle().clone());
        open(&mut app);
        assert_eq!(app.export_menu, None);
        app.active_character = Some(Character::default());
        open(&mut app);
        for (key, selected) in [
            (KeyCode::Down, Some(1)),
            (KeyCode::Down, Some(0)),
            (KeyCode::Up, Some(1)),
            (KeyCode::Char('z'), Some(1)),
            (KeyCode::Esc, None),
        ] {
            handle_key(&mut app, key.into());
            assert_eq!(app.export_menu, selected, "{key:?}");
        }
    }
}
