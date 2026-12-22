//! Key handling and execution for the import-from-JSON popup.
//!
//! The file rules and the plan live in [`crate::app::import`]; this module
//! reads the file, fetches the compendium data the plan needs, and runs it.

use crossterm::event::{KeyCode, KeyEvent};

use crate::app::App;
use crate::app::events::builder::ApiPlanExecutor;
use crate::app::import::{
    ImportCatalog, ImportCharacter, PreparedImport, find_class, find_race, parse, prepare,
};
use crate::app::submission::{RunOutcome, execute_plan};
use crate::app::ui_state::ImportPrompt;
use crate::widgets::text_input::{TextInputState, handle_text_input_key};

pub fn open_import_prompt(app: &mut App) {
    app.status_msg.clear();
    app.ui.import_prompt = Some(ImportPrompt::Path {
        input: TextInputState::new(0),
        errors: Vec::new(),
    });
}

pub fn handle_import_key(app: &mut App, key: KeyEvent) {
    match (app.ui.import_prompt.take(), key.code) {
        (Some(ImportPrompt::Path { .. }), KeyCode::Esc) => {
            app.status_msg = "Import cancelled.".to_string();
        }
        (Some(ImportPrompt::Path { input, .. }), KeyCode::Enter) => {
            app.ui.import_prompt = Some(match load(app, input.value()) {
                Ok(prepared) => ImportPrompt::Review(Box::new(prepared)),
                Err(errors) => ImportPrompt::Path { input, errors },
            });
        }
        (Some(ImportPrompt::Path { mut input, errors }), _) => {
            handle_text_input_key(&mut input, key);
            app.ui.import_prompt = Some(ImportPrompt::Path { input, errors });
        }
        (Some(ImportPrompt::Review(_)), KeyCode::Esc) => open_import_prompt(app),
        (Some(ImportPrompt::Review(prepared)), KeyCode::Enter) => run(app, &prepared),
        (other, _) => app.ui.import_prompt = other,
    }
}

/// Turn typed text into a path: drops surrounding quotes and expands `~/`.
fn expand_path(typed: &str, home: Option<&std::path::Path>) -> std::path::PathBuf {
    let typed = typed.trim();
    let typed = ['"', '\'']
        .into_iter()
        .find_map(|q| typed.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(typed);
    match (typed.strip_prefix("~/"), home) {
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
    let character = parse(&text)?;

    // Ids must come from the server the character is created on, never from
    // the offline cache.
    app.fetch_compendium_data();
    if app.is_offline {
        return Err(vec![
            "Cannot load the compendium. Check that the server is running.".to_string(),
        ]);
    }
    resolve(app, &character)
}

fn resolve(app: &App, c: &ImportCharacter) -> Result<PreparedImport, Vec<String>> {
    let mut class_details = Vec::new();
    for k in c.classes.iter().filter(|k| k.subclass.is_some()) {
        // An unknown class is reported by `prepare`.
        if let Some(class) = find_class(&app.classes, &k.class) {
            let detail = app
                .rt
                .block_on(app.client.get_class_detail(&class.name, &class.source_slug))
                .map_err(|e| vec![format!("Cannot load class {}: {e}", class.name)])?;
            class_details.push(detail);
        }
    }

    let race = c.race.as_ref().and_then(|r| find_race(&app.races, r));
    let lineages = match (race, &c.race_lineage) {
        (Some(race), Some(_)) => app
            .rt
            .block_on(app.client.get_race_lineages(race.id))
            .map_err(|e| vec![format!("Cannot load lineages of {}: {e}", race.name)])?,
        _ => Vec::new(),
    };

    prepare(
        c,
        &ImportCatalog {
            classes: &app.classes,
            class_details: &class_details,
            races: &app.races,
            lineages: &lineages,
            backgrounds: &app.backgrounds,
            feats: &app.all_feats,
            optional_features: &app.optional_features,
            spells: &app.all_spells,
            items: &app.all_items,
        },
    )
}

/// Run a confirmed import, then open the new character's sheet.
fn run(app: &mut App, prepared: &PreparedImport) {
    let rt = app.rt.clone();
    let client = app.client.clone();
    let outcome = execute_plan(
        &prepared.plan,
        &mut ApiPlanExecutor {
            rt: &rt,
            client: &client,
        },
    );

    match outcome {
        RunOutcome::Success { character_id } => {
            tracing::info!("character imported: {character_id}");
            app.fetch_characters();
            if let Ok(id) = character_id.parse() {
                app.load_character_sheet(id);
            }
            app.status_msg = format!("{} imported.", prepared.name);
        }
        RunOutcome::Failed {
            character_id,
            step_name,
            error,
            ..
        } => {
            let message = error.display(&step_name);
            tracing::error!("import failed: {message}");
            // Only the character this import just created is removed, so a
            // retry does not leave a half-filled copy behind.
            let cleanup = match character_id.map(|id| id.parse()) {
                None => "Nothing was created.".to_string(),
                Some(Ok(id)) => match rt.block_on(client.delete_character(id)) {
                    Ok(()) => "The unfinished character was removed.".to_string(),
                    Err(e) => format!("The unfinished character could not be removed: {e}"),
                },
                Some(Err(_)) => "The unfinished character could not be removed.".to_string(),
            };
            app.fetch_characters();
            // The popup wraps long messages; the status bar would cut them off.
            app.ui.import_prompt = Some(ImportPrompt::Path {
                input: TextInputState::new(0),
                errors: vec![message, cleanup],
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
    }
}
