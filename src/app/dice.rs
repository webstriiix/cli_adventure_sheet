//! Dice rolls: what can be rolled from the sheet, the roll on the table, and
//! what a finished roll changes.
//!
//! The physics and the random numbers come from `tinhorn-core`. The values are
//! drawn before the dice move, so the animation never changes a result.

use glam::Quat;
use tinhorn_core::app::{App as Tray, Die};
use tinhorn_core::parse;

use crate::app::App;
use crate::app::actions_view::{ActionRow, AttackRow, FeatureRow};
use crate::app::dice_table::{Surface, Throw};
use crate::dice_scene::shape::{Kind, Shape};
use crate::models::UpdateCharacterRequest;
use crate::models::rules::{ABILITY_NAMES, format_modifier};
use crate::ui::sheet::skills::SKILLS;
use crate::utils::spell_info::{SpellCheck, adds_spell_modifier, spell_check, spell_effect};

/// Results kept for the roll menu.
const LOG_LEN: usize = 5;
/// Seconds the camera takes to move in on dice that stopped.
const ZOOM_SECS: f32 = 0.6;
/// Longest roll in simulation steps. The simulation stops every die after 8
/// seconds; exploding dice can follow one another.
const MAX_STEPS: usize = 40_000;

// ── Dice in text ─────────────────────────────────────────────────────────────

/// Dice and a flat bonus with what they stand for, e.g. "2d6+3 Slashing".
#[derive(Debug, Clone, PartialEq)]
pub struct DamageRoll {
    /// (count, sides)
    dice: Vec<(u32, u32)>,
    flat: i32,
    /// "Slashing", "fire", "healing"
    pub kind: String,
}

impl DamageRoll {
    /// Reads the dice a text starts with. `None` when there are no dice, such
    /// as the "4 Bludgeoning" of an Unarmed Strike. The "2x" in front of a
    /// cantrip with several beams is skipped: each beam is its own roll.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut rest = text.trim();
        if let Some((count, after)) = rest.split_once("x ")
            && !count.is_empty()
            && count.chars().all(|c| c.is_ascii_digit())
        {
            rest = after;
        }
        let mut roll = Self {
            dice: Vec::new(),
            flat: 0,
            kind: String::new(),
        };
        let mut first = true;
        while let Some((sign, term, after)) = next_term(rest, first) {
            match term {
                Term::Flat(n) => roll.flat += sign * n,
                Term::Dice(count, sides) => roll.dice.push((count, sides)),
            }
            rest = after;
            first = false;
        }
        roll.kind = rest.trim().to_string();
        (!roll.dice.is_empty()).then_some(roll)
    }

    pub fn plus(mut self, bonus: i32) -> Self {
        self.flat += bonus;
        self
    }

    /// The dice in tinhorn's notation. A critical hit rolls all dice twice and
    /// adds the bonus once.
    pub fn expr(&self, critical: bool) -> String {
        let times = if critical { 2 } else { 1 };
        let dice: Vec<String> = self
            .dice
            .iter()
            .map(|(count, sides)| format!("{}d{sides}", count * times))
            .collect();
        dice.join("+") + &bonus(self.flat)
    }
}

enum Term {
    Flat(i32),
    Dice(u32, u32),
}

/// The next "+2d6" or "-1" of a formula, and the text after it.
fn next_term(text: &str, first: bool) -> Option<(i32, Term, &str)> {
    let mut rest = text.trim_start();
    let mut sign = 1;
    if let Some(after) = rest.strip_prefix('+') {
        rest = after.trim_start();
    } else if let Some(after) = rest.strip_prefix('-') {
        sign = -1;
        rest = after.trim_start();
    } else if !first {
        return None;
    }
    let (count, after) = split_digits(rest);
    if let Some((sides, end)) = after
        .strip_prefix(['d', 'D'])
        .map(split_digits)
        .filter(|(sides, _)| !sides.is_empty())
    {
        let count = if count.is_empty() {
            1
        } else {
            count.parse().ok()?
        };
        // Nothing on the sheet subtracts dice.
        return (sign > 0).then_some((sign, Term::Dice(count, sides.parse().ok()?), end));
    }
    Some((sign, Term::Flat(count.parse().ok()?), after))
}

fn split_digits(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text.split_at(end)
}

/// "+3", "-1" or nothing for 0.
fn bonus(n: i32) -> String {
    if n == 0 {
        String::new()
    } else {
        format_modifier(n)
    }
}

// ── What to roll ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum D20Mode {
    Normal,
    Advantage,
    Disadvantage,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RollKind {
    /// A d20 plus this modifier.
    D20(i32),
    /// Marks a success or failure on the sheet at 0 HP.
    DeathSave,
    /// Spends one hit die and heals.
    HitDie {
        size: i32,
        con: i32,
    },
    Damage(DamageRoll),
    /// Typed by the player, in tinhorn's notation.
    Custom(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RollRequest {
    /// "Stealth check", "Longsword attack"
    pub title: String,
    pub kind: RollKind,
    pub mode: D20Mode,
    /// What to compare the roll with, e.g. "Target: DEX save DC 16".
    pub note: String,
    /// Damage to roll after an attack that hits.
    pub damage: Option<DamageRoll>,
}

impl RollRequest {
    fn new(title: impl Into<String>, kind: RollKind) -> Self {
        Self {
            title: title.into(),
            kind,
            mode: D20Mode::Normal,
            note: String::new(),
            damage: None,
        }
    }

    pub fn is_d20(&self) -> bool {
        matches!(self.kind, RollKind::D20(_) | RollKind::DeathSave)
    }

    /// The roll in tinhorn's notation.
    pub fn expr(&self) -> String {
        let d20 = match self.mode {
            D20Mode::Normal => "1d20",
            D20Mode::Advantage => "2d20kh1",
            D20Mode::Disadvantage => "2d20kl1",
        };
        match &self.kind {
            RollKind::D20(modifier) => format!("{d20}{}", bonus(*modifier)),
            RollKind::DeathSave => d20.to_string(),
            RollKind::HitDie { size, con } => format!("1d{size}{}", bonus(*con)),
            RollKind::Damage(damage) => damage.expr(false),
            RollKind::Custom(expr) => expr.clone(),
        }
    }

    /// The roll as shown to the player.
    pub fn label(&self) -> String {
        match (&self.kind, self.mode) {
            (RollKind::D20(m), D20Mode::Advantage) => format!("d20{} with Advantage", bonus(*m)),
            (RollKind::D20(m), D20Mode::Disadvantage) => {
                format!("d20{} with Disadvantage", bonus(*m))
            }
            (RollKind::Damage(damage), _) => format!("{} {}", self.expr(), damage.kind)
                .trim_end()
                .to_string(),
            _ => self.expr(),
        }
    }
}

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
    pub tray: Tray,
    /// For each die, how its faces are turned inside its body so that the rolled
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
        let seed = uuid::Uuid::new_v4().as_u64_pair().0;
        // The same seed rolls the same way, so a second tray tells how the dice
        // will lie.
        let mut ahead = Tray::with_seed(request.expr(), seed);
        settle(&mut ahead);
        let turn = |die: &Die| {
            let shape = Shape::get(Kind::new(die.sides, die.final_value));
            shape.turn(die.final_value, die.rot)
        };
        Self {
            tray: Tray::with_seed(request.expr(), seed),
            turns: ahead.dice.iter().map(turn).collect(),
            request,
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
            zoom: 1.0,
            finished: false,
            effect: String::new(),
            throw: Some(throw),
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
}

impl App {
    // ── Building requests ──────────────────────────────────────────────────

    fn skill_roll(&self, index: usize) -> Option<RollRequest> {
        let character = self.active_character.as_ref()?;
        let (skill, ability, _) = *SKILLS.get(index)?;
        let (_, _, modifier) = self.skill_check(character, skill, ability);
        Some(RollRequest::new(
            format!("{skill} check"),
            RollKind::D20(modifier),
        ))
    }

    fn initiative_roll(&self) -> RollRequest {
        let initiative = self.initiative();
        let mut request = RollRequest::new("Initiative", RollKind::D20(initiative.modifier));
        if initiative.advantage {
            request.mode = D20Mode::Advantage;
        }
        request
    }

    fn attack_roll(&self, attack: &AttackRow) -> Result<RollRequest, String> {
        roll_for(&attack.name, &attack.hit_dc, &attack.damage, 0)
    }

    fn feature_roll(&self, feature: &FeatureRow) -> Option<RollRequest> {
        let own_die = feature.uses.as_ref().and_then(|u| u.die.as_ref());
        let shared_die = feature.shares.as_ref().and_then(|s| s.uses.die.as_ref());
        let text = feature.temp_hp.as_ref().or(own_die).or(shared_die)?;
        let damage = DamageRoll::from_text(text)?;
        Some(RollRequest::new(
            feature.name.clone(),
            RollKind::Damage(damage),
        ))
    }

    /// The roll of the spell selected on the Spells tab.
    fn spell_roll(&self) -> Result<RollRequest, String> {
        let spells = self.char_spells_filtered();
        let entry = spells
            .get(self.selected_list_index)
            .ok_or("No spell selected.")?;
        let spell = self
            .all_spells
            .iter()
            .find(|s| s.id == entry.spell_id)
            .ok_or("No data for this spell.")?;
        let stats = self.spell_cast_stats(entry);
        let hit_dc = match (spell_check(spell), stats) {
            (Some(SpellCheck::Attack), Some((attack, _))) => format_modifier(attack),
            (Some(SpellCheck::Save(ability)), Some((_, dc))) => format!("{ability} {dc}"),
            _ => String::new(),
        };
        let effect = spell_effect(spell, self.total_level())
            .map(|e| self.cantrip_bonus(spell, e))
            .unwrap_or_default();
        let ability = match stats {
            Some((attack, _)) if adds_spell_modifier(spell) => attack - self.proficiency(),
            _ => 0,
        };
        roll_for(&spell.name, &hit_dc, &effect, ability)
    }

    /// The roll of whatever is selected on the open tab.
    fn selected_roll(&self) -> Result<Option<RollRequest>, String> {
        use crate::models::app_state::SheetTab;
        match self.sheet_tab {
            SheetTab::Skills => Ok(self.skill_roll(self.selected_list_index)),
            SheetTab::Spells => self.spell_roll().map(Some),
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
        let Some(character) = &self.active_character else {
            return choices;
        };

        let mut all = vec![self.initiative_roll()];
        all.push(RollRequest::new("Death save", RollKind::DeathSave));
        for (size, total, used) in self.hit_dice() {
            if used < total {
                let title = format!("Hit die d{size}");
                let con = character.ability_modifier("con");
                all.push(RollRequest::new(title, RollKind::HitDie { size, con }));
            }
        }
        all.extend((0..SKILLS.len()).filter_map(|i| self.skill_roll(i)));
        for ability in ABILITY_NAMES {
            let modifier = character.ability_modifier(&ability.to_lowercase());
            let title = format!("{ability} check");
            all.push(RollRequest::new(title, RollKind::D20(modifier)));
        }
        for ability in ABILITY_NAMES {
            let (_, _, modifier) = self.saving_throw(character, ability);
            let title = format!("{ability} save");
            all.push(RollRequest::new(title, RollKind::D20(modifier)));
        }
        let attacks = self.attack_rows();
        all.extend(attacks.iter().filter_map(|a| self.attack_roll(a).ok()));

        let wanted = query.to_lowercase();
        choices.extend(
            all.into_iter()
                .filter(|r| r.title.to_lowercase().contains(&wanted)),
        );
        choices
    }

    // ── Rolling ────────────────────────────────────────────────────────────

    /// Roll what is selected; the menu opens when that has no roll of its own.
    pub fn roll_selected(&mut self) {
        match self.selected_roll() {
            Ok(Some(request)) => self.start_roll(request),
            Ok(None) => self.open_roll_menu(),
            Err(reason) => self.status_msg = reason,
        }
    }

    pub fn open_roll_menu(&mut self) {
        self.status_msg.clear();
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
            request.mode = mode;
        }
        self.start_roll(request);
    }

    /// Roll the damage of the attack on the table.
    pub fn roll_damage(&mut self, critical: bool) {
        let Some(tray) = &self.dice else { return };
        let Some(mut damage) = tray.request.damage.clone() else {
            return;
        };
        let name = tray.request.title.trim_end_matches(" attack");
        let title = if critical {
            for (count, _) in &mut damage.dice {
                *count *= 2;
            }
            format!("{name} critical damage")
        } else {
            format!("{name} damage")
        };
        self.start_roll(RollRequest::new(title, RollKind::Damage(damage)));
    }

    /// Whether the screen has to be drawn again without a key press.
    pub fn dice_animating(&self) -> bool {
        self.dice.as_ref().is_some_and(DiceTray::animating)
    }

    /// Move the dice on by `dt` seconds.
    pub fn tick_dice(&mut self, dt: f32) {
        let Some(dice) = &mut self.dice else { return };
        if let Some(throw) = &mut dice.throw {
            throw.advance(dt);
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

    // ── What a roll changes ────────────────────────────────────────────────

    fn apply_death_save(&mut self, natural: u32) -> String {
        let Some(character) = self.active_character.clone() else {
            return String::new();
        };
        if character.current_hp > 0 {
            return "Not at 0 HP, so nothing was marked.".into();
        }
        if self.sheet_refreshing() {
            return "Not saved: still getting the latest data from the server.".into();
        }
        let (mut successes, mut failures) = (self.death_saves_success, self.death_saves_fail);
        if successes >= 3 || failures >= 3 {
            return "Already three marks, so nothing was marked.".into();
        }
        let effect = match natural {
            20 => {
                (successes, failures) = (0, 0);
                "Back up with 1 HP!".to_string()
            }
            10.. => {
                successes += 1;
                match successes {
                    3 => "Third success: stable.".into(),
                    n => format!("Success {n} of 3."),
                }
            }
            _ => {
                failures = (failures + if natural == 1 { 2 } else { 1 }).min(3);
                match failures {
                    3 => "Third failure: dead.".into(),
                    n => format!("Failure {n} of 3."),
                }
            }
        };

        let rt = self.rt.clone();
        let saved = rt.block_on(self.client.patch_death_saves(
            character.id,
            successes.into(),
            failures.into(),
        ));
        let result = match saved {
            Ok(updated) if natural == 20 => self.save_current_hp(updated, 1),
            Ok(updated) => {
                self.active_character = Some(updated);
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        };
        match result {
            Ok(()) => {
                self.death_saves_success = successes;
                self.death_saves_fail = failures;
                effect
            }
            Err(e) => format!("Not saved: {e}"),
        }
    }

    fn can_spend_hit_die(&self, size: i32) -> Result<(), String> {
        let left = self
            .hit_dice()
            .iter()
            .find(|(die, ..)| *die == size)
            .map_or(0, |(_, total, used)| total - used);
        if left < 1 {
            return Err(format!("No d{size} hit dice left."));
        }
        match &self.active_character {
            _ if self.sheet_refreshing() => {
                Err("Still getting the latest data from the server.".into())
            }
            Some(c) if c.current_hp >= c.max_hp => Err("HP is already full.".into()),
            _ => Ok(()),
        }
    }

    fn apply_hit_die(&mut self, size: i32, total: i32) -> String {
        let Some(character) = self.active_character.clone() else {
            return String::new();
        };
        let used = self
            .hit_dice()
            .iter()
            .find(|(die, ..)| *die == size)
            .map(|(_, _, used)| used + 1);
        let (Some(used), Some(index)) = (used, crate::app::hit_die_index(size)) else {
            return String::new();
        };
        let healed = total.max(1);
        let hp = (character.current_hp + healed).min(character.max_hp);
        let max_hp = character.max_hp;

        let rt = self.rt.clone();
        if let Err(e) = rt.block_on(self.client.patch_hit_dice(character.id, size, used)) {
            return format!("Not saved: {e}");
        }
        self.hit_dice_used[index] = used as u8;
        match self.save_current_hp(character, hp) {
            Ok(()) => format!("Healed {healed}: {hp}/{max_hp} HP."),
            Err(e) => format!("Hit die spent, but HP not saved: {e}"),
        }
    }

    fn save_current_hp(
        &mut self,
        character: crate::models::character::Character,
        hp: i32,
    ) -> Result<(), String> {
        let request = UpdateCharacterRequest {
            current_hp: Some(hp),
            ..UpdateCharacterRequest::from_character(&character)
        };
        let rt = self.rt.clone();
        let updated = rt
            .block_on(self.client.update_character(character.id, &request))
            .map_err(|e| e.to_string())?;
        self.active_character = Some(updated);
        Ok(())
    }
}

/// The roll for something with a "+8" or "DEX 16" and a damage text. `ability`
/// is added to the damage.
fn roll_for(name: &str, hit_dc: &str, damage: &str, ability: i32) -> Result<RollRequest, String> {
    let dice = DamageRoll::from_text(damage).map(|d| d.plus(ability));
    let beams = damage
        .split_once("x ")
        .and_then(|(n, _)| n.parse::<u32>().ok())
        .unwrap_or(1);

    if let Ok(modifier) = hit_dc.parse::<i32>()
        && hit_dc.starts_with(['+', '-'])
    {
        let mut request = RollRequest::new(format!("{name} attack"), RollKind::D20(modifier));
        request.note = match &dice {
            Some(_) if beams > 1 => format!("{beams} beams, each with its own attack and damage"),
            None if !damage.is_empty() && damage != "--" => format!("Damage: {damage}"),
            _ => String::new(),
        };
        request.damage = dice;
        return Ok(request);
    }

    let save = hit_dc
        .split_once(' ')
        .map(|(ability, dc)| format!("{ability} save DC {dc}"));
    match (dice, save) {
        (Some(dice), save) => {
            let what = if dice.kind == "healing" {
                "healing"
            } else {
                "damage"
            };
            let mut request = RollRequest::new(format!("{name} {what}"), RollKind::Damage(dice));
            request.note = save.map(|s| format!("Target: {s}")).unwrap_or_default();
            Ok(request)
        }
        (None, Some(save)) => Err(format!("{name}: the target rolls a {save}.")),
        (None, None) => Err(format!("{name}: no dice to roll.")),
    }
}

#[cfg(test)]
#[path = "dice_tests.rs"]
mod tests;
