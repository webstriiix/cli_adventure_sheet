use crate::app::App;
use crate::app::ui_state::{HpKind, HpPrompt};
use adventure_sheet_core::sheet::combat::HpChange;
use crossterm::event::{KeyCode, KeyEvent};

/// Enough for any creature.
const MAX_AMOUNT: i32 = 999;

/// Keys while the amount of damage or healing is typed.
pub fn handle_hp_key(app: &mut App, key: KeyEvent) {
    let Some(prompt) = &mut app.hp_prompt else {
        return;
    };
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => app.hp_prompt = None,
        KeyCode::Char(c) if c.is_ascii_digit() => {
            let digit = c as i32 - '0' as i32;
            prompt.amount = (prompt.amount * 10 + digit).min(MAX_AMOUNT);
        }
        KeyCode::Backspace => prompt.amount /= 10,
        KeyCode::Up => prompt.amount = (prompt.amount + 1).min(MAX_AMOUNT),
        KeyCode::Down => prompt.amount = (prompt.amount - 1).max(0),
        KeyCode::Tab | KeyCode::Right => prompt.kind = prompt.kind.next(),
        KeyCode::BackTab | KeyCode::Left => prompt.kind = prompt.kind.next().next(),
        KeyCode::Char('-') => prompt.kind = HpKind::Damage,
        KeyCode::Char('+' | '=') => prompt.kind = HpKind::Heal,
        KeyCode::Char('t') => prompt.kind = HpKind::Temporary,
        KeyCode::Enter => {
            let change = prompt.change();
            app.hp_prompt = None;
            // Temporary HP can be set to nothing.
            if !matches!(change, HpChange::Damage(0) | HpChange::Heal(0)) {
                app.change_hp(change);
            }
        }
        _ => {}
    }
}

impl App {
    pub fn open_hp_prompt(&mut self, heal: bool) {
        if self.active_character.is_none() || self.refuse_while_sheet_refreshes() {
            return;
        }
        self.status_msg.clear();
        self.hp_prompt = Some(HpPrompt {
            kind: if heal { HpKind::Heal } else { HpKind::Damage },
            amount: 0,
        });
    }

    /// Add to the amount, for buttons.
    pub fn add_to_hp_prompt(&mut self, amount: i32) {
        if let Some(prompt) = &mut self.hp_prompt {
            prompt.amount = (prompt.amount + amount).min(MAX_AMOUNT);
        }
    }
}
