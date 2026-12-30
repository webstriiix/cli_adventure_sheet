//! Dice rolls on the table. What can be rolled from the sheet, and what a
//! finished roll changes, is in the core library.
//!
//! The physics and the random numbers come from `tinhorn-core`. The values are
//! drawn before the dice move, so the animation never changes a result.

use glam::Quat;
use tinhorn_core::app::App as Tray;
use tinhorn_core::parse;

use crate::app::App;
use crate::app::dice_table::{Surface, Throw};
use crate::dice_scene::shape::{Piece, Shape, pieces};
use adventure_sheet_core::sheet::actions_view::ActionRow;
use adventure_sheet_core::sheet::dice::SlotChoice;
pub use adventure_sheet_core::sheet::dice::{D20Mode, RollKind, RollRequest};

/// Results kept for the roll menu.
const LOG_LEN: usize = 5;
/// Seconds the camera takes to move in on dice that stopped.
const ZOOM_SECS: f32 = 0.6;
/// Longest part of a throw, in seconds, that one frame can leave out.
const MAX_TICK: f32 = 0.05;
/// Longest roll in simulation steps. The simulation stops every die after 8
/// seconds; exploding dice can follow one another.
const MAX_STEPS: usize = 40_000;

// ── The roll on the table ────────────────────────────────────────────────────

/// Roll until all dice lie still.
fn settle(tray: &mut Tray) {
    for _ in 0..MAX_STEPS {
        if tray.all_settled() {
            break;
        }
        tray.update(tinhorn_core::physics::STEP);
    }
}

/// A roll in progress or finished, shown in a popup.
pub struct DiceTray {
    pub request: RollRequest,
    seed: u64,
    pub tray: Tray,
    /// For each piece, how its faces are turned inside its body so that the rolled
    /// value is on top in the end. Has exploding dice too.
    pub turns: Vec<Quat>,
    /// 0 while the dice roll, 1 once the camera is close to them.
    pub zoom: f32,
    /// The roll is over and its effect applied.
    pub finished: bool,
    /// What the roll changed on the sheet.
    pub effect: String,
    /// The dice roll over the whole app instead of in a popup. `tray` then only
    /// has the values.
    pub throw: Option<Throw>,
}

impl DiceTray {
    pub fn new(request: RollRequest) -> Self {
        Self::with_seed(request, uuid::Uuid::new_v4().as_u64_pair().0)
    }

    fn with_seed(request: RollRequest, seed: u64) -> Self {
        // The same seed rolls the same way, so a second tray tells how the dice
        // will lie.
        let mut ahead = Tray::with_seed(request.expr(), seed);
        settle(&mut ahead);
        let turn = |piece: Piece| {
            let shape = Shape::get(piece.kind);
            shape.turn(piece.value, ahead.dice[piece.die].rot)
        };
        Self {
            tray: Tray::with_seed(request.expr(), seed),
            turns: pieces(&ahead.dice).map(turn).collect(),
            request,
            seed,
            zoom: 0.0,
            finished: false,
            effect: String::new(),
            throw: None,
        }
    }

    /// A roll over the whole app.
    pub fn over_app(request: RollRequest, surface: Surface) -> Self {
        let seed = uuid::Uuid::new_v4().as_u64_pair().0;
        let mut tray = Tray::with_seed(request.expr(), seed);
        let thrown = tray.dice.len();
        settle(&mut tray);
        tray.take_sounds();
        tray.particles.clear();
        let throw = Throw::new(&tray.dice, thrown, surface, seed);
        Self {
            tray,
            turns: Vec::new(),
            request,
            seed,
            zoom: 1.0,
            finished: false,
            effect: String::new(),
            throw: Some(throw),
        }
    }

    /// Go on without Bevy, which has failed. The values stay the same.
    fn move_to_popup(&mut self) {
        if self.finished {
            self.throw = None;
        } else {
            *self = Self::with_seed(self.request.clone(), self.seed);
        }
    }

    pub fn total(&self) -> i32 {
        self.tray.total()
    }

    /// The d20 that counts, without modifiers.
    pub fn natural(&self) -> Option<u32> {
        if !self.request.is_d20() {
            return None;
        }
        self.tray
            .dice
            .iter()
            .find(|d| d.kept)
            .map(|d| d.final_value)
    }

    pub fn is_critical(&self) -> bool {
        self.natural() == Some(20)
    }

    fn animating(&self) -> bool {
        !self.finished || self.zoom < 1.0 || !self.tray.particles.is_empty()
    }
}

/// The searchable list of rolls.
#[derive(Debug, Default)]
pub struct RollMenu {
    pub query: String,
    pub selected: usize,
    /// The mode picked for every d20 in the list. `None` follows the conditions.
    pub mode: Option<D20Mode>,
}

/// The mode the list shows, and cycles through with Tab.
pub fn next_menu_mode(mode: Option<D20Mode>, back: bool) -> Option<D20Mode> {
    // Auto, Advantage, Disadvantage, Normal, and back to Auto.
    const ORDER: [Option<D20Mode>; 4] = [
        None,
        Some(D20Mode::Advantage),
        Some(D20Mode::Disadvantage),
        Some(D20Mode::Normal),
    ];
    let at = ORDER.iter().position(|m| *m == mode).unwrap_or(0);
    let next = if back {
        (at + ORDER.len() - 1) % ORDER.len()
    } else {
        (at + 1) % ORDER.len()
    };
    ORDER[next]
}

/// The slot levels a spell can be cast with, for the player to pick one.
#[derive(Debug)]
pub struct SlotMenu {
    /// The spell's roll, as its title shows it.
    pub title: String,
    /// Each level with its roll, lowest first.
    pub options: Vec<(SlotChoice, RollRequest)>,
    pub selected: usize,
}

impl SlotMenu {
    /// Starts on the lowest level that still has a slot, or the lowest when all are used.
    fn new(title: String, options: Vec<(SlotChoice, RollRequest)>) -> Self {
        let selected = options
            .iter()
            .position(|(choice, _)| choice.left > 0)
            .unwrap_or(0);
        Self {
            title,
            options,
            selected,
        }
    }
}

impl App {
    // ── Building requests ──────────────────────────────────────────────────

    /// The roll of whatever is selected on the open tab.
    pub(super) fn selected_roll(&self) -> Result<Option<RollRequest>, String> {
        use crate::app::ui_state::SheetTab;
        match self.sheet_tab {
            SheetTab::Skills => Ok(self.skill_roll(self.selected_list_index)),
            SheetTab::Spells => {
                let spells = self.char_spells_filtered();
                let entry = spells
                    .get(self.selected_list_index)
                    .ok_or("No spell selected.")?;
                self.spell_base_roll(entry).map(Some)
            }
            SheetTab::Actions => match self.selected_action_row() {
                Some(ActionRow::Attack(attack)) => self.attack_roll(&attack).map(Some),
                Some(ActionRow::Feature(feature)) => match self.feature_roll(&feature) {
                    Some(request) => Ok(Some(request)),
                    None => Err(format!("{}: no dice to roll.", feature.name)),
                },
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }

    /// Every roll of the menu that matches the search. Typed dice such as
    /// "2d6+3" come first.
    pub fn roll_choices(&self, query: &str) -> Vec<RollRequest> {
        let query = query.trim();
        let mut choices = Vec::new();
        if parse::parse(query).is_ok() {
            choices.push(RollRequest::new("Roll", RollKind::Custom(query.into())));
        }
        choices.extend(self.core.roll_choices(query));
        choices
    }

    /// The rolls of the open menu, with the mode picked for it on every d20.
    pub fn menu_choices(&self) -> Vec<RollRequest> {
        let Some(menu) = &self.roll_menu else {
            return Vec::new();
        };
        let mut choices = self.roll_choices(&menu.query);
        if let Some(mode) = menu.mode {
            for choice in &mut choices {
                choice.set_mode(mode);
            }
        }
        choices
    }

    // ── Rolling ────────────────────────────────────────────────────────────

    /// Roll what is selected; the menu opens when that has no roll of its own.
    /// `mode` is the d20 mode picked by the key, or `None` to follow the
    /// conditions. A row without a d20, such as damage, ignores it.
    pub fn roll_selected(&mut self, mode: Option<D20Mode>) {
        match self.selected_roll() {
            Ok(Some(mut request)) => {
                if let Some(mode) = mode {
                    request.set_mode(mode);
                }
                match self.selected_spell_id() {
                    Some(spell_id) => self.roll_spell(request, spell_id),
                    None => self.start_roll(request),
                }
            }
            Ok(None) => self.open_roll_menu(),
            Err(reason) => self.status_msg = reason,
        }
    }

    /// The spell of the selected row, when the row is one of the character's spells.
    fn selected_spell_id(&self) -> Option<i32> {
        use crate::app::ui_state::SheetTab;
        match self.sheet_tab {
            SheetTab::Spells => self
                .char_spells_filtered()
                .get(self.selected_list_index)
                .map(|entry| entry.spell_id),
            SheetTab::Actions => match self.selected_action_row() {
                Some(ActionRow::Attack(attack)) => attack.spell_id,
                _ => None,
            },
            _ => None,
        }
    }

    /// Roll a spell cast at its base level. When a higher slot adds dice, the
    /// player picks the slot level in a list; with one level it rolls at once.
    fn roll_spell(&mut self, base: RollRequest, spell_id: i32) {
        let choices = self.slot_choices(spell_id);
        match choices.len() {
            0 => self.start_roll(base),
            1 => {
                let request = self.upcast(base, spell_id, choices[0].level);
                self.start_roll(request);
            }
            _ => {
                let title = base.title.clone();
                let options = choices
                    .into_iter()
                    .map(|choice| (choice, self.upcast(base.clone(), spell_id, choice.level)))
                    .collect();
                self.status_msg.clear();
                self.dice_screen.start();
                self.slot_menu = Some(SlotMenu::new(title, options));
            }
        }
    }

    /// Roll the option of the slot list at `index`.
    pub fn pick_slot(&mut self, index: usize) {
        let Some(menu) = self.slot_menu.take() else {
            return;
        };
        if let Some((_, request)) = menu.options.into_iter().nth(index) {
            self.start_roll(request);
        }
    }

    pub fn open_roll_menu(&mut self) {
        self.status_msg.clear();
        // Takes a moment, so it is ready when a roll is chosen.
        self.dice_screen.start();
        self.roll_menu = Some(RollMenu::default());
    }

    pub fn start_roll(&mut self, request: RollRequest) {
        if let RollKind::HitDie { size, .. } = request.kind
            && let Err(reason) = self.can_spend_hit_die(size)
        {
            self.dice = None;
            self.status_msg = reason;
            return;
        }
        self.status_msg.clear();
        self.roll_menu = None;
        self.slot_menu = None;
        self.dice_screen.start();
        self.dice = Some(match self.dice_screen.surface() {
            Some(surface) => DiceTray::over_app(request, surface),
            None => DiceTray::new(request),
        });
    }

    /// Throw the same dice again. A death save or hit die counts again too.
    pub fn roll_again(&mut self, mode: Option<D20Mode>) {
        let Some(tray) = &self.dice else { return };
        let mut request = tray.request.clone();
        if let Some(mode) = mode {
            // A death save is already marked, so it cannot be taken back.
            if !matches!(request.kind, RollKind::D20(_)) {
                return;
            }
            request.set_mode(mode);
        }
        self.start_roll(request);
    }

    /// Switch a Versatile weapon between one and two hands. The d20 already
    /// rolled is not thrown again.
    pub fn toggle_two_hands(&mut self) {
        let Some(tray) = &mut self.dice else { return };
        if !tray.finished || tray.request.two_handed.is_none() {
            return;
        }
        tray.request.both_hands = !tray.request.both_hands;
    }

    /// Roll the damage of the attack on the table.
    pub fn roll_damage(&mut self, critical: bool) {
        let Some(tray) = &self.dice else { return };
        let two_hands = tray.request.both_hands;
        let Some(mut damage) = tray.request.active_damage().cloned() else {
            return;
        };
        // "Fire Bolt attack (level 5)" names the spell "Fire Bolt".
        let name = tray
            .request
            .title
            .split(" attack")
            .next()
            .unwrap_or_default();
        let grip = if two_hands { " two-handed" } else { "" };
        let title = if critical {
            damage.double_dice();
            format!("{name}{grip} critical damage")
        } else {
            format!("{name}{grip} damage")
        };
        self.start_roll(RollRequest::new(title, RollKind::Damage(damage)));
    }

    /// Whether the screen has to be drawn again without a key press.
    pub fn dice_animating(&self) -> bool {
        self.dice.as_ref().is_some_and(DiceTray::animating)
    }

    /// Move the dice on by `dt` seconds.
    pub fn tick_dice(&mut self, dt: f32) {
        // Without a picture the start of the roll would never be seen.
        if self.dice_screen.waiting() {
            return;
        }
        let Some(dice) = &mut self.dice else { return };
        if dice.throw.is_some() && self.dice_screen.failed() {
            dice.move_to_popup();
            return;
        }
        if let Some(throw) = &mut dice.throw {
            throw.advance(dt.min(MAX_TICK));
            if !dice.finished && throw.finished() {
                self.finish_roll();
            }
            return;
        }
        dice.tray.update(dt);
        dice.tray.take_sounds();
        if dice.finished {
            dice.zoom = (dice.zoom + dt / ZOOM_SECS).min(1.0);
        } else if dice.tray.all_settled() {
            self.finish_roll();
        }
    }

    /// Skip the rest of the animation.
    pub fn skip_dice(&mut self) {
        let Some(dice) = &mut self.dice else { return };
        if let Some(throw) = &mut dice.throw {
            throw.skip();
        }
        settle(&mut dice.tray);
        dice.tray.particles.clear();
        dice.zoom = 1.0;
        if !dice.finished {
            self.finish_roll();
        }
    }

    /// Close the popup. A roll that is still moving counts.
    pub fn close_dice(&mut self) {
        self.skip_dice();
        if let Some(dice) = self.dice.take() {
            self.status_msg = format!("{}: {}", dice.request.title, dice.total());
            if !dice.effect.is_empty() {
                self.status_msg = format!("{}. {}", self.status_msg, dice.effect);
            }
        }
    }

    fn finish_roll(&mut self) {
        let Some(dice) = &mut self.dice else { return };
        dice.finished = true;
        let total = dice.total();
        let natural = dice.natural().unwrap_or(0);
        let kind = dice.request.kind.clone();
        let title = dice.request.title.clone();
        let effect = match kind {
            RollKind::DeathSave => self.apply_death_save(natural),
            RollKind::HitDie { size, .. } => self.apply_hit_die(size, total),
            _ => String::new(),
        };
        if let Some(dice) = &mut self.dice {
            dice.effect = effect;
        }
        self.roll_log.insert(0, (title, total));
        self.roll_log.truncate(LOG_LEN);
    }
}

#[cfg(test)]
#[path = "dice_tests.rs"]
mod tests;
