//! What can be rolled from the sheet, and what a finished roll changes.
//!
//! This decides which dice to roll, not what they show: an app draws the values
//! itself, for example with animated dice, and hands the result back.

use crate::Core;
use crate::models::UpdateCharacterRequest;
use crate::models::character::{Character, CharacterSpell};
use crate::models::rules::{ABILITY_NAMES, SKILLS, format_modifier};
use crate::sheet::actions_view::{AttackRow, FeatureRow};
use crate::utils::spell_info::{SpellCheck, adds_spell_modifier, spell_check, spell_effect};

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

    /// Roll every die twice, for a critical hit.
    pub fn double_dice(&mut self) {
        for (count, _) in &mut self.dice {
            *count *= 2;
        }
    }

    pub fn plus(mut self, bonus: i32) -> Self {
        self.flat += bonus;
        self
    }

    /// The dice as an expression, such as "2d6+3". A critical hit rolls all dice twice and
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
    /// Typed by the player, such as "4d6kh3".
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
    pub fn new(title: impl Into<String>, kind: RollKind) -> Self {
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

    /// The dice to roll as an expression: "1d20+5", or "2d20kh1+5" for the
    /// higher of two.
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

    /// The damage of an attack that hit.
    pub fn damage_roll(&self, critical: bool) -> Option<Self> {
        let mut damage = self.damage.clone()?;
        let name = self.title.trim_end_matches(" attack");
        let title = if critical {
            damage.double_dice();
            format!("{name} critical damage")
        } else {
            format!("{name} damage")
        };
        Some(Self::new(title, RollKind::Damage(damage)))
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

/// The check of an ability such as "DEX".
pub fn ability_roll(character: &Character, ability: &str) -> RollRequest {
    let modifier = character.ability_modifier(&ability.to_lowercase());
    RollRequest::new(format!("{ability} check"), RollKind::D20(modifier))
}

/// Spends a hit die of this size.
pub fn hit_die_roll(character: &Character, size: i32) -> RollRequest {
    let con = character.ability_modifier("con");
    RollRequest::new(format!("Hit die d{size}"), RollKind::HitDie { size, con })
}

impl Core {
    pub fn skill_roll(&self, index: usize) -> Option<RollRequest> {
        let character = self.active_character.as_ref()?;
        let (skill, ability, _) = *SKILLS.get(index)?;
        let (_, _, modifier) = self.skill_check(character, skill, ability);
        Some(RollRequest::new(
            format!("{skill} check"),
            RollKind::D20(modifier),
        ))
    }

    /// The saving throw of an ability such as "DEX".
    pub fn save_roll(&self, character: &Character, ability: &str) -> RollRequest {
        let (_, _, modifier) = self.saving_throw(character, ability);
        RollRequest::new(format!("{ability} save"), RollKind::D20(modifier))
    }

    pub fn initiative_roll(&self) -> RollRequest {
        let initiative = self.initiative();
        let mut request = RollRequest::new("Initiative", RollKind::D20(initiative.modifier));
        if initiative.advantage {
            request.mode = D20Mode::Advantage;
        }
        request
    }

    pub fn attack_roll(&self, attack: &AttackRow) -> Result<RollRequest, String> {
        roll_for(&attack.name, &attack.hit_dc, &attack.damage, 0)
    }

    pub fn feature_roll(&self, feature: &FeatureRow) -> Option<RollRequest> {
        let own_die = feature.uses.as_ref().and_then(|u| u.die.as_ref());
        let shared_die = feature.shares.as_ref().and_then(|s| s.uses.die.as_ref());
        let text = feature.temp_hp.as_ref().or(own_die).or(shared_die)?;
        let damage = DamageRoll::from_text(text)?;
        Some(RollRequest::new(
            feature.name.clone(),
            RollKind::Damage(damage),
        ))
    }

    /// The attack roll or the damage of one of the character's spells.
    pub fn spell_roll(&self, entry: &CharacterSpell) -> Result<RollRequest, String> {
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

    /// Every roll the sheet offers whose title matches the search.
    pub fn roll_choices(&self, query: &str) -> Vec<RollRequest> {
        let Some(character) = &self.active_character else {
            return Vec::new();
        };

        let mut all = vec![self.initiative_roll()];
        all.push(RollRequest::new("Death save", RollKind::DeathSave));
        for (size, total, used) in self.hit_dice() {
            if used < total {
                all.push(hit_die_roll(character, size));
            }
        }
        all.extend((0..SKILLS.len()).filter_map(|i| self.skill_roll(i)));
        for ability in ABILITY_NAMES {
            all.push(ability_roll(character, ability));
        }
        for ability in ABILITY_NAMES {
            all.push(self.save_roll(character, ability));
        }
        let attacks = self.attack_rows();
        all.extend(attacks.iter().filter_map(|a| self.attack_roll(a).ok()));

        let wanted = query.trim().to_lowercase();
        all.retain(|r| r.title.to_lowercase().contains(&wanted));
        all
    }

    // ── What a roll changes ────────────────────────────────────────────────

    /// Mark a death save that showed `natural`. Returns what it did, for the
    /// player.
    pub fn apply_death_save(&mut self, natural: u32) -> String {
        let Some(character) = self.active_character.clone() else {
            return String::new();
        };
        if character.current_hp > 0 {
            return "Not at 0 HP, so nothing was marked.".into();
        }
        if self.sheet_unconfirmed() {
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

    /// Why a hit die of this size cannot be spent, if so.
    pub fn can_spend_hit_die(&self, size: i32) -> Result<(), String> {
        let left = self
            .hit_dice()
            .iter()
            .find(|(die, ..)| *die == size)
            .map_or(0, |(_, total, used)| total - used);
        if left < 1 {
            return Err(format!("No d{size} hit dice left."));
        }
        match &self.active_character {
            _ if self.sheet_unconfirmed() => {
                Err("Still getting the latest data from the server.".into())
            }
            Some(c) if c.current_hp >= c.max_hp => Err("HP is already full.".into()),
            _ => Ok(()),
        }
    }

    /// Spend a hit die that rolled `total` with its bonus, and heal. Returns what
    /// it did, for the player.
    pub fn apply_hit_die(&mut self, size: i32, total: i32) -> String {
        let Some(character) = self.active_character.clone() else {
            return String::new();
        };
        let used = self
            .hit_dice()
            .iter()
            .find(|(die, ..)| *die == size)
            .map(|(_, _, used)| used + 1);
        let (Some(used), Some(index)) = (used, crate::hit_die_index(size)) else {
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
mod tests {
    use super::*;

    #[test]
    fn damage_text_becomes_dice() {
        let expr = |text| DamageRoll::from_text(text).map(|d| (d.expr(false), d.kind));
        let some = |e: &str, k: &str| Some((e.to_string(), k.to_string()));
        assert_eq!(expr("1d8+3 Slashing"), some("1d8+3", "Slashing"));
        assert_eq!(expr("8d6 fire"), some("8d6", "fire"));
        assert_eq!(expr("2x 1d10+5 Force"), some("1d10+5", "Force"));
        assert_eq!(expr("1d4 - 1 damage"), some("1d4-1", "damage"));
        assert_eq!(expr("1d6+1d4+2"), some("1d6+1d4+2", ""));
        assert_eq!(expr("d4"), some("1d4", ""));
        assert_eq!(expr("4 Bludgeoning"), None);
        assert_eq!(expr("--"), None);
    }

    #[test]
    fn a_critical_hit_doubles_the_dice_only() {
        let damage = DamageRoll::from_text("2d6+3 Slashing").unwrap();
        assert_eq!(damage.expr(true), "4d6+3");
    }

    #[test]
    fn spells_without_an_attack_roll_their_effect() {
        let save = roll_for("Fireball", "DEX 16", "8d6 fire", 0).unwrap();
        assert_eq!(save.title, "Fireball damage");
        assert_eq!(save.note, "Target: DEX save DC 16");
        let heal = roll_for("Cure Wounds", "", "2d8 healing", 4).unwrap();
        assert_eq!(heal.label(), "2d8+4 healing");
        let hold = roll_for("Hold Person", "WIS 16", "", 0).unwrap_err();
        assert_eq!(hold, "Hold Person: the target rolls a WIS save DC 16.");
    }

    #[test]
    fn an_attack_without_damage_dice_names_its_damage() {
        let punch = roll_for("Unarmed Strike", "+5", "4 Bludgeoning", 0).unwrap();
        assert_eq!(punch.damage, None);
        assert_eq!(punch.note, "Damage: 4 Bludgeoning");
    }
}
