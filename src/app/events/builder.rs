//! Saving the character of the builder, and the screens that follow.

use crate::app::App;
use crate::app::ui_state::Screen;
use adventure_sheet_core::builder::state::CharacterCreationStep;
use adventure_sheet_core::builder::submit::Submission;

/// Save the builder's character in the background. The outcome is taken over
/// by `App::poll_saving` once the save is done.
pub fn submit_character_from_builder(app: &mut App) {
    if let Some(outcome) = app.start_saving() {
        after_saving(app, outcome);
    }
}

/// Go to the screen that fits the outcome of a save.
pub fn after_saving(app: &mut App, outcome: Submission) {
    match outcome {
        Submission::Refused | Submission::EditFailed => {}
        Submission::NoChanges => {
            leave_edit_builder(app);
            app.status_msg = "No changes to save.".to_string();
        }
        Submission::Edited { opened, summary } => {
            app.submission_failure = None;
            if opened {
                app.show_sheet();
            }
            leave_edit_builder(app);
            app.status_msg = summary;
        }
        Submission::Created { opened } => {
            app.submission_failure = None;
            app.reset_builder();
            app.screen = Screen::CharacterList;
            if opened {
                app.show_sheet();
            }
        }
        // The draft file is kept, so the player can retry.
        Submission::Failed(failure) => app.submission_failure = Some(failure),
    }
}

/// Leave the builder from Edit mode: back to the character sheet when the edit
/// was opened from it, else to the character list. Never touches local drafts.
pub fn leave_edit_builder(app: &mut App) {
    app.screen = if app.edit_return_to_sheet {
        Screen::CharacterSheet
    } else {
        Screen::CharacterList
    };
    app.reset_builder();
    app.status_msg.clear();
}

/// Delete the partially-created character after a failed submission.
pub fn delete_partial_character(app: &mut App) {
    let Some(failure) = app.submission_failure.clone() else {
        return;
    };
    if app.core.delete_partial_character(&failure) {
        app.submission_failure = None;
    }
}

/// Go back to the Summary step to fix something and try again.
pub fn retry_from_summary(app: &mut App) {
    app.submission_failure = None;
    app.builder.step = CharacterCreationStep::Summary;
    app.builder_ui.focus_index = 0;
    app.status_msg.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::character::Character;
    use adventure_sheet_core::builder::state::BuilderClassEntry;
    use adventure_sheet_core::builder::submission::EditBaseline;

    fn wizard(level: i32) -> BuilderClassEntry {
        BuilderClassEntry {
            class_id: 28,
            class_name: "Wizard".into(),
            source_slug: "XPHB".into(),
            level,
            subclass_id: Some(133),
            subclass_short_name: None,
            subclass_unlock_level: 3,
        }
    }

    /// An Edit-mode builder whose baseline equals its live state (no changes).
    fn unchanged_edit_builder() -> adventure_sheet_core::builder::state::BuilderState {
        let mut b = adventure_sheet_core::builder::state::BuilderState {
            multiclass_entries: vec![wizard(3)],
            ..Default::default()
        };
        b.name.set_value("Biru E2E");
        b.sync_primary_fields_from_entries();
        let character = Character {
            name: "Biru E2E".into(),
            ..Character::default()
        };
        b.mode = adventure_sheet_core::builder::state::BuilderMode::Edit {
            character_id: uuid::Uuid::nil(),
            baseline: Box::new(EditBaseline {
                character_id: uuid::Uuid::nil(),
                character,
                name: "Biru E2E".into(),
                class_id: b.class_id,
                level: b.level,
                subclass_id: b.subclass_id,
                classes: b.multiclass_entries.clone(),
                proficiencies: Vec::new(),
                completed_points: Vec::new(),
                weapon_mastery_choices: Vec::new(),
                known_spells: Vec::new(),
            }),
        };
        b
    }

    #[test]
    fn edit_submit_without_changes_keeps_create_draft_and_sends_nothing() {
        adventure_sheet_core::test_env::ensure();
        let _lock = adventure_sheet_core::test_env::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // Storage is already redirected to a temp root by `test_env::ensure()`.
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        let mut app = App::new(crate::client::ApiClient::new(), rt.handle().clone());

        // A pending create draft that must survive an Edit save.
        app.reset_builder();
        app.builder.class_id = Some(28);
        app.builder.name.set_value("Create Draft");
        assert!(app.save_draft());
        let path = app.storage.draft_path();
        let before = std::fs::read_to_string(&path).expect("draft written");

        app.builder = unchanged_edit_builder();
        submit_character_from_builder(&mut app);

        assert_eq!(
            std::fs::read_to_string(&path).ok().as_deref(),
            Some(before.as_str()),
            "edit save must not touch the create draft"
        );
        assert!(
            !app.builder.is_edit_mode(),
            "builder left after a no-op save"
        );
        assert_eq!(app.status_msg, "No changes to save.");
    }
}
