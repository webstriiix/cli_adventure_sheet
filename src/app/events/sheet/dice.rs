use crate::app::App;
use crate::app::dice::{D20Mode, next_menu_mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Keys while dice are on the table.
pub fn handle_dice_key(app: &mut App, key: KeyEvent) {
    let Some(dice) = &app.dice else { return };
    let critical = dice.is_critical();
    if !dice.finished {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => app.close_dice(),
            KeyCode::Enter | KeyCode::Char(' ') => app.skip_dice(),
            _ => {}
        }
        return;
    }
    match key.code {
        KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => app.close_dice(),
        KeyCode::Char('r') => app.roll_again(None),
        KeyCode::Char('n') => app.roll_again(Some(D20Mode::Normal)),
        KeyCode::Char('a') => app.roll_again(Some(D20Mode::Advantage)),
        KeyCode::Char('s') => app.roll_again(Some(D20Mode::Disadvantage)),
        KeyCode::Char('d') => app.roll_damage(critical),
        KeyCode::Char('c') => app.roll_damage(true),
        KeyCode::Char('v') => app.toggle_two_hands(),
        _ => {}
    }
}

/// Keys of the slot list of a spell: the arrows choose, Enter rolls the chosen
/// level, and 1-9 roll at that level straight away.
pub fn handle_slot_menu_key(app: &mut App, key: KeyEvent) {
    let Some(menu) = &mut app.slot_menu else {
        return;
    };
    let index = match key.code {
        KeyCode::Esc => {
            app.slot_menu = None;
            return;
        }
        KeyCode::Up => {
            menu.selected = menu.selected.saturating_sub(1);
            return;
        }
        KeyCode::Down => {
            menu.selected = (menu.selected + 1).min(menu.options.len().saturating_sub(1));
            return;
        }
        KeyCode::Enter => menu.selected,
        KeyCode::Char(c @ '1'..='9') => {
            let level = c as i32 - '0' as i32;
            match menu
                .options
                .iter()
                .position(|(choice, _)| choice.level == level)
            {
                Some(index) => index,
                None => return,
            }
        }
        _ => return,
    };
    app.pick_slot(index);
}

/// Keys of the roll menu: typing searches, so only the arrows and Tab move.
pub fn handle_roll_menu_key(app: &mut App, key: KeyEvent) {
    if app.roll_menu.is_none() {
        return;
    }
    let mut choices = app.menu_choices();
    let Some(menu) = &mut app.roll_menu else {
        return;
    };
    match key.code {
        KeyCode::Esc => app.roll_menu = None,
        KeyCode::Up => menu.selected = menu.selected.saturating_sub(1),
        KeyCode::Down => {
            menu.selected = (menu.selected + 1).min(choices.len().saturating_sub(1));
        }
        KeyCode::Tab => menu.mode = next_menu_mode(menu.mode, false),
        KeyCode::BackTab => menu.mode = next_menu_mode(menu.mode, true),
        KeyCode::Backspace => {
            menu.query.pop();
            menu.selected = 0;
        }
        KeyCode::Enter if menu.selected < choices.len() => {
            let request = choices.swap_remove(menu.selected);
            app.start_roll(request);
        }
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            menu.query.push(c);
            menu.selected = 0;
        }
        _ => {}
    }
}
