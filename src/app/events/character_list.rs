use crate::app::App;
use crate::models::app_state::Screen;
use crossterm::event::{KeyCode, KeyEvent};

pub fn handle_char_list_key(app: &mut App, key: KeyEvent) {
    // Handle the "resume or discard local draft?" prompt first.
    if let Some(prompt) = app.ui.draft_resume_prompt.clone() {
        handle_draft_prompt_key(app, key, prompt);
        return;
    }

    if app.ui.import_prompt.is_some() {
        crate::app::events::import::handle_import_key(app, key);
        return;
    }

    // Handle delete confirmation popup
    if app.delete_confirm {
        match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                app.delete_confirm = false;
                delete_selected_character(app);
            }
            _ => {
                app.delete_confirm = false;
                app.status_msg = "Delete cancelled".to_string();
            }
        }
        return;
    }

    // These save to the server or start from what the list says.
    if matches!(key.code, KeyCode::Char(c) if "nNiIeEdD".contains(c))
        && app.refuse_while_list_refreshes()
    {
        return;
    }

    match key.code {
        KeyCode::Esc => app.should_quit = true,
        KeyCode::Char('n') | KeyCode::Char('N') => {
            start_new_character(app);
        }
        KeyCode::Char('i') | KeyCode::Char('I') => {
            crate::app::events::import::open_import_prompt(app);
        }
        KeyCode::Up => {
            if app.selected_char > 0 {
                app.selected_char -= 1;
                let idx = app.selected_char;
                app.char_list_state.select(Some(idx));
            }
        }
        KeyCode::Down => {
            if !app.characters.is_empty() && app.selected_char + 1 < app.characters.len() {
                app.selected_char += 1;
                let idx = app.selected_char;
                app.char_list_state.select(Some(idx));
            }
        }
        KeyCode::Enter => {
            if !app.characters.is_empty() {
                let character = app.characters[app.selected_char].clone();
                if character.name.starts_with("[DRAFT]") {
                    // Legacy server-side drafts are no longer supported: the
                    // builder drafts are local files now. Tell the user how to
                    // proceed instead of resuming a server draft.
                    app.status_msg =
                        "Legacy server draft: delete it (D) and start a new character.".to_string();
                } else {
                    app.open_character(character.id);
                }
            }
        }
        KeyCode::Char('e') => {
            if !app.characters.is_empty() {
                let character_id = app.characters[app.selected_char].id;
                app.open_builder_edit(character_id, false);
            }
        }
        KeyCode::Char('E') => {
            if !app.characters.is_empty() {
                let character = app.characters[app.selected_char].clone();
                app.open_edit_character(&character, false);
            }
        }
        KeyCode::Char('d') | KeyCode::Char('D') => {
            if !app.characters.is_empty() {
                app.delete_confirm = true;
                app.status_msg.clear();
            }
        }
        KeyCode::Char('r') | KeyCode::Char('R') => {
            app.status_msg.clear();
            app.refresh_everything();
        }
        KeyCode::Char('l') | KeyCode::Char('L') => {
            app.logout();
        }
        KeyCode::Char('s') | KeyCode::Char('S') => app.open_server_screen(),
        _ => {}
    }

    pub fn delete_selected_character(app: &mut App) {
        if app.characters.is_empty() {
            return;
        }
        let id = app.characters[app.selected_char].id;
        let rt = app.rt.clone();
        match rt.block_on(app.client.delete_character(id)) {
            Ok(()) => {
                app.characters.remove(app.selected_char);
                if app.selected_char > 0 && app.selected_char >= app.characters.len() {
                    app.selected_char -= 1;
                }
                let idx = app.selected_char;
                app.char_list_state.select(Some(idx));
                app.status_msg = "Character deleted.".to_string();
            }
            Err(e) => {
                app.status_msg = format!("Delete failed: {e}");
            }
        }
    }
}

/// Begin (or resume) the character builder.
///
/// If a local draft file exists it is loaded: a usable draft shows the
/// Resume/Discard prompt; a corrupt or unknown-version draft shows an
/// "unusable" prompt that only offers Discard (never panics).
fn start_new_character(app: &mut App) {
    app.status_msg.clear();
    app.builder = crate::models::app_state::BuilderState::default();
    app.screen = Screen::CharacterBuilder;

    let path = app.storage.draft_path();
    match crate::app::draft::load_from(&path) {
        Ok(draft) => {
            // Stash it on the builder so Resuming needs no second read.
            app.builder.pending_draft = Some(draft);
            app.ui.draft_resume_prompt = Some(crate::app::ui_state::DraftResumePrompt::Found);
        }
        Err(crate::app::draft::DraftLoadError::NotFound) => {
            // Nothing to resume — start fresh, load compendium if needed.
            app.builder.pending_draft = None;
            if app.all_items.is_empty() {
                app.fetch_compendium_data();
            }
        }
        Err(e) => {
            app.builder.pending_draft = None;
            app.ui.draft_resume_prompt = Some(crate::app::ui_state::DraftResumePrompt::Unusable(
                e.to_string(),
            ));
        }
    }
}

/// Keys while the resume/discard prompt is open.
fn handle_draft_prompt_key(
    app: &mut App,
    key: KeyEvent,
    prompt: crate::app::ui_state::DraftResumePrompt,
) {
    use crate::app::ui_state::DraftResumePrompt;
    match (&prompt, key.code) {
        // A clean draft: Resume with R/Enter.
        (DraftResumePrompt::Found, KeyCode::Char('r') | KeyCode::Char('R') | KeyCode::Enter) => {
            app.ui.draft_resume_prompt = None;
            if let Some(draft) = app.builder.pending_draft.take() {
                app.apply_draft(&draft);
                app.status_msg = "Draft resumed.".to_string();
            }
            if app.all_items.is_empty() || app.classes.is_empty() {
                app.fetch_compendium_data();
            }
            // The manifest needs the resumed class/levels; classes must be
            // loaded first, so refresh only after the compendium fetch.
            if app.builder.class_id.is_some() {
                app.refresh_progression_manifest();
            }
        }
        // Found: Discard with D.
        (DraftResumePrompt::Found, KeyCode::Char('d') | KeyCode::Char('D')) => {
            app.discard_draft();
            app.builder.pending_draft = None;
            app.ui.draft_resume_prompt = None;
            app.builder = crate::models::app_state::BuilderState::default();
            app.status_msg = "Draft discarded. Starting fresh.".to_string();
            if app.all_items.is_empty() {
                app.fetch_compendium_data();
            }
        }
        // Unusable: only Discard is meaningful.
        (
            DraftResumePrompt::Unusable(_),
            KeyCode::Char('d') | KeyCode::Char('D') | KeyCode::Enter,
        ) => {
            app.discard_draft();
            app.ui.draft_resume_prompt = None;
            app.builder = crate::models::app_state::BuilderState::default();
            app.status_msg = "Discarded unusable draft. Starting fresh.".to_string();
            if app.all_items.is_empty() {
                app.fetch_compendium_data();
            }
        }
        // Esc backs out of the whole builder.
        (_, KeyCode::Esc) => {
            app.ui.draft_resume_prompt = None;
            app.builder = crate::models::app_state::BuilderState::default();
            app.screen = Screen::CharacterList;
            app.status_msg = "Character creation cancelled.".to_string();
        }
        _ => {}
    }
}
