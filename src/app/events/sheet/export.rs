//! Saves the open character as a file for a virtual tabletop.

use std::path::{Path, PathBuf};

use crate::app::App;

/// Saves it and says where, or what went wrong.
pub fn save(app: &App) -> String {
    match folder() {
        Some(folder) => save_in(app, &folder),
        None => "There is no folder to save the character in".into(),
    }
}

/// Downloads, or else the home folder.
fn folder() -> Option<PathBuf> {
    let folders = directories::UserDirs::new()?;
    let downloads = folders.download_dir().filter(|folder| folder.is_dir());
    Some(downloads.unwrap_or(folders.home_dir()).to_path_buf())
}

fn save_in(app: &App, folder: &Path) -> String {
    let Some((name, text)) = app.table_file() else {
        return "No character is open".into();
    };
    let file = folder.join(name);
    match std::fs::write(&file, text) {
        Ok(()) => format!("Saved for the table: {}", file.display()),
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
        assert_eq!(save_in(&app, &folder), "No character is open");
        app.active_character = Some(Character {
            name: "Biru".into(),
            max_hp: 30,
            ..Default::default()
        });
        let file = folder.join("Biru (Adventure Table).json");
        assert_eq!(
            save_in(&app, &folder),
            format!("Saved for the table: {}", file.display())
        );
        assert!(
            std::fs::read_to_string(file)
                .unwrap()
                .contains("\"max\": 30")
        );
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(save_in(&app, &folder).starts_with("Cannot save "));
    }
}
