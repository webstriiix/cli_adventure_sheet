//! What can be rolled from the sheet, and what a finished roll changes.
//!
//! This decides which dice to roll, not what they show: an app draws the values
//! itself, for example with animated dice, and hands the result back.

use crate::Core;
use crate::models::UpdateCharacterRequest;
use crate::models::character::CharacterSpell;
use crate::models::rules::{ABILITY_NAMES, SKILLS, format_modifier};
use crate::sheet::actions_view::{AttackRow, FeatureRow};
use crate::utils::spell_info::{
    SpellCheck, adds_spell_modifier, has_higher_dice, higher_dice_at, spell_check, spell_effect,
};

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

    /// `more` added `times` over, with its dice and its flat number, e.g. "1d6"
    /// or "5". A die of the same size is counted with the dice already there, so
    /// 8d6 with 2x 1d6 is 10d6, and "5" twice adds 10. Text without dice or a
    /// number is left as it is.
    pub fn with_more(mut self, more: &str, times: u32) -> Self {
        let times_flat = i32::try_from(times).unwrap_or(0);
        match DamageRoll::from_text(more) {
            Some(more) => {
                for (count, sides) in more.dice {
                    match self.dice.iter_mut().find(|(_, same)| *same == sides) {
                        Some((have, _)) => *have += count * times,
                        None => self.dice.push((count * times, sides)),
                    }
                }
                self.flat += more.flat * times_flat;
            }
            None => {
                if let Ok(flat) = more.trim().parse::<i32>() {
                    self.flat += flat * times_flat;
                }
            }
        }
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
    /// Why the mode is what it is, e.g. "Disadvantage: Poisoned". Cleared when
    /// the player picks a mode by hand.
    pub mode_note: String,
    /// Damage to roll after an attack that hits.
    pub damage: Option<DamageRoll>,
    /// Damage when a Versatile weapon is held in two hands.
    pub two_handed: Option<DamageRoll>,
    /// Whether the two-handed damage is the one chosen.
    pub both_hands: bool,
}

impl RollRequest {
    pub fn new(title: impl Into<String>, kind: RollKind) -> Self {
        Self {
            title: title.into(),
            kind,
            mode: D20Mode::Normal,
            note: String::new(),
            mode_note: String::new(),
            damage: None,
            two_handed: None,
            both_hands: false,
        }
    }

    /// The damage currently chosen: the two-handed damage when it is active,
    /// otherwise the normal damage.
    pub fn active_damage(&self) -> Option<&DamageRoll> {
        if self.both_hands
            && let Some(damage) = &self.two_handed
        {
            return Some(damage);
        }
        self.damage.as_ref()
    }

    /// The reasons shown with the roll: the note, the reason for the mode, and
    /// the two-handed damage when chosen, joined by " • ".
    pub fn shown_note(&self) -> String {
        let mut parts = Vec::new();
        if !self.note.is_empty() {
            parts.push(self.note.clone());
        }
        if !self.mode_note.is_empty() {
            parts.push(self.mode_note.clone());
        }
        if self.both_hands
            && let Some(damage) = &self.two_handed
        {
            let text = format!("{} {}", damage.expr(false), damage.kind);
            parts.push(format!("Two hands: {}", text.trim_end()));
        }
        parts.join(" • ")
    }

    pub fn is_d20(&self) -> bool {
        matches!(self.kind, RollKind::D20(_) | RollKind::DeathSave)
    }

    /// Roll with `mode` instead of the one the conditions gave. Only d20 rolls
    /// have a mode, and the reason for the old one no longer applies.
    pub fn set_mode(&mut self, mode: D20Mode) {
        if self.is_d20() {
            self.mode = mode;
            self.mode_note.clear();
        }
    }

    /// The roll as a list shows it: like `label`, with the mode in one word.
    pub fn short_label(&self) -> String {
        match (&self.kind, self.mode) {
            (RollKind::D20(m), D20Mode::Advantage) => format!("d20{} advantage", bonus(*m)),
            (RollKind::D20(m), D20Mode::Disadvantage) => {
                format!("d20{} disadvantage", bonus(*m))
            }
            _ => self.label(),
        }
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

/// A level of spell slot that a spell can be cast with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotChoice {
    pub level: i32,
    /// Slots left at this level. Casting a roll does not use one.
    pub left: i32,
    pub max: i32,
    /// Pact Magic slots, which a Warlock has at one level only.
    pub pact: bool,
}

/// The d20 rolls that conditions change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConditionRoll {
    Attack,
    /// Ability and skill checks, and initiative.
    Check,
    /// The Dexterity saving throw.
    DexSave,
    /// Any other saving throw, and the death save.
    Save,
}

/// The conditions that give advantage and disadvantage on each kind of roll.
fn condition_rules(roll: ConditionRoll) -> (&'static [&'static str], &'static [&'static str]) {
    match roll {
        ConditionRoll::Attack => (
            &["Invisible"],
            &["Blinded", "Frightened", "Poisoned", "Prone", "Restrained"],
        ),
        ConditionRoll::Check => (&[], &["Frightened", "Poisoned"]),
        ConditionRoll::DexSave => (&[], &["Restrained"]),
        ConditionRoll::Save => (&[], &[]),
    }
}

/// The rules of a death save: only Exhaustion changes it, not the conditions.
const NO_CONDITION_RULES: (&[&str], &[&str]) = (&[], &[]);

impl Core {
    /// Whether Exhaustion gives disadvantage on this roll. The 2014 rules only:
    /// checks from level 1, attacks and saves from level 3.
    fn exhaustion_disadvantage(&self, roll: ConditionRoll) -> bool {
        if self.sheet_uses_2024_rules() {
            return false;
        }
        let from = match roll {
            ConditionRoll::Check => 1,
            ConditionRoll::Attack | ConditionRoll::DexSave | ConditionRoll::Save => 3,
        };
        self.exhaustion >= from
    }

    /// Set the advantage or disadvantage that the character's conditions and
    /// Exhaustion give a d20 roll, and say why in `mode_note`. `has_advantage` is
    /// set when another source already gives advantage, such as initiative.
    /// Nothing changes when no condition applies.
    fn apply_conditions(
        &self,
        request: &mut RollRequest,
        roll: ConditionRoll,
        has_advantage: bool,
    ) {
        if !request.is_d20() {
            return;
        }
        let (advantage_of, disadvantage_of) = if matches!(request.kind, RollKind::DeathSave) {
            NO_CONDITION_RULES
        } else {
            condition_rules(roll)
        };
        let active = |rules: &[&'static str]| -> Vec<&'static str> {
            rules
                .iter()
                .copied()
                .filter(|rule| self.conditions.iter().any(|c| c.as_str() == *rule))
                .collect()
        };
        let advantage = active(advantage_of);
        let mut disadvantage: Vec<String> = active(disadvantage_of)
            .into_iter()
            .map(String::from)
            .collect();
        if self.exhaustion_disadvantage(roll) {
            disadvantage.push(format!("Exhaustion {}", self.exhaustion));
        }
        if advantage.is_empty() && disadvantage.is_empty() {
            return;
        }

        let gives_advantage = has_advantage || !advantage.is_empty();
        let (mode, why) = if gives_advantage && !disadvantage.is_empty() {
            let named: Vec<String> = advantage
                .iter()
                .map(|a| a.to_string())
                .chain(disadvantage.iter().cloned())
                .collect();
            (
                D20Mode::Normal,
                format!(
                    "Advantage and disadvantage cancel out: {}",
                    named.join(", ")
                ),
            )
        } else if !disadvantage.is_empty() {
            (
                D20Mode::Disadvantage,
                format!("Disadvantage: {}", disadvantage.join(", ")),
            )
        } else {
            (
                D20Mode::Advantage,
                format!("Advantage: {}", advantage.join(", ")),
            )
        };
        request.mode = mode;
        request.mode_note = why;
    }

    /// Take the Exhaustion penalty off a d20 roll (2024 rules). The penalty goes
    /// into the modifier and is named in `note`, which a picked mode does not
    /// replace. A death save gets only the note: its penalty is taken in
    /// `apply_death_save`.
    fn apply_exhaustion_penalty(&self, request: &mut RollRequest) {
        let penalty = self.exhaustion_d20_penalty();
        if penalty == 0 {
            return;
        }
        match &mut request.kind {
            RollKind::D20(modifier) => *modifier += penalty,
            RollKind::DeathSave => {}
            _ => return,
        }
        let text = format!("Exhaustion {}: {penalty}", self.exhaustion);
        request.note = if request.note.is_empty() {
            text
        } else {
            format!("{} • {text}", request.note)
        };
    }

    pub fn skill_roll(&self, index: usize) -> Option<RollRequest> {
        let character = self.active_character.as_ref()?;
        let (skill, ability, _) = *SKILLS.get(index)?;
        let (_, _, modifier) = self.skill_check(character, skill, ability);
        let mut request = RollRequest::new(format!("{skill} check"), RollKind::D20(modifier));
        self.apply_exhaustion_penalty(&mut request);
        self.apply_conditions(&mut request, ConditionRoll::Check, false);
        Some(request)
    }

    pub fn initiative_roll(&self) -> RollRequest {
        let initiative = self.initiative();
        let mut request = RollRequest::new("Initiative", RollKind::D20(initiative.modifier));
        if initiative.advantage {
            request.mode = D20Mode::Advantage;
        }
        self.apply_exhaustion_penalty(&mut request);
        self.apply_conditions(&mut request, ConditionRoll::Check, initiative.advantage);
        request
    }

    pub fn attack_roll(&self, attack: &AttackRow) -> Result<RollRequest, String> {
        let mut request = roll_for(&attack.name, &attack.hit_dc, &attack.damage, 0)?;
        request.two_handed = attack.two_handed.as_deref().and_then(DamageRoll::from_text);
        self.apply_exhaustion_penalty(&mut request);
        self.apply_conditions(&mut request, ConditionRoll::Attack, false);
        Ok(request)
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

    /// The levels of slot a spell can be cast with, lowest first. Empty when a
    /// higher level adds nothing (a cantrip, or a spell without `higher_dice`), or
    /// when the character has no slot for it.
    pub fn slot_choices(&self, spell_id: i32) -> Vec<SlotChoice> {
        let Some(spell) = self.all_spells.iter().find(|s| s.id == spell_id) else {
            return Vec::new();
        };
        if spell.level < 1 || !has_higher_dice(spell) {
            return Vec::new();
        }
        let mut choices: Vec<SlotChoice> = (spell.level..=9)
            .filter_map(|level| {
                let index = level as usize - 1;
                let max: i32 = self.spell_slots_max_for_slot(index).into();
                let used: i32 = self.spell_slots_used[index].into();
                (max > 0).then(|| SlotChoice {
                    level,
                    left: (max - used).max(0),
                    max,
                    pact: false,
                })
            })
            .collect();
        if let Some(pact) = self
            .pact_magic()
            .filter(|pact| pact.slot_level >= spell.level)
            && !choices.iter().any(|c| c.level == pact.slot_level)
        {
            choices.push(SlotChoice {
                level: pact.slot_level,
                left: (pact.max - pact.expended).max(0),
                max: pact.max,
                pact: true,
            });
        }
        choices.sort_by_key(|c| c.level);
        choices
    }

    /// The roll of a spell cast with a slot of `level`. The dice the spell adds at
    /// that level are added, which can be none for a list of levels that has not
    /// been reached. Any slot above the spell's own level is named in the title.
    pub fn upcast(&self, mut request: RollRequest, spell_id: i32, level: i32) -> RollRequest {
        let Some(spell) = self.all_spells.iter().find(|s| s.id == spell_id) else {
            return request;
        };
        if spell.level < 1 || level <= spell.level {
            return request;
        }
        let Some((more, times)) = higher_dice_at(spell, level) else {
            return request;
        };
        if times > 0 {
            if let RollKind::Damage(damage) = &mut request.kind {
                *damage = damage.clone().with_more(&more, times);
            }
            if let Some(damage) = &mut request.damage {
                *damage = damage.clone().with_more(&more, times);
            }
        }
        request.title = format!("{} (level {level})", request.title);
        request
    }

    /// The roll of one of the character's spells, cast with its lowest slot. A
    /// spell with no slot to use is rolled at its own level.
    pub fn spell_roll(&self, entry: &CharacterSpell) -> Result<RollRequest, String> {
        match self.slot_choices(entry.spell_id).first() {
            Some(choice) => self.spell_roll_at(entry, choice.level),
            None => self.spell_base_roll(entry),
        }
    }

    /// The roll of one of the character's spells, cast with a slot of `level`.
    pub fn spell_roll_at(&self, entry: &CharacterSpell, level: i32) -> Result<RollRequest, String> {
        let base = self.spell_base_roll(entry)?;
        Ok(self.upcast(base, entry.spell_id, level))
    }

    /// The roll of one of the character's spells at its own level.
    pub fn spell_base_roll(&self, entry: &CharacterSpell) -> Result<RollRequest, String> {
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
        let mut request = roll_for(&spell.name, &hit_dc, &effect, ability)?;
        self.apply_exhaustion_penalty(&mut request);
        self.apply_conditions(&mut request, ConditionRoll::Attack, false);
        Ok(request)
    }

    /// Every roll the sheet offers whose title matches the search.
    pub fn roll_choices(&self, query: &str) -> Vec<RollRequest> {
        let Some(character) = &self.active_character else {
            return Vec::new();
        };

        let mut all = vec![self.initiative_roll()];
        let mut death = RollRequest::new("Death save", RollKind::DeathSave);
        self.apply_exhaustion_penalty(&mut death);
        self.apply_conditions(&mut death, ConditionRoll::Save, false);
        all.push(death);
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
            let mut request = RollRequest::new(title, RollKind::D20(modifier));
            self.apply_exhaustion_penalty(&mut request);
            self.apply_conditions(&mut request, ConditionRoll::Check, false);
            all.push(request);
        }
        for ability in ABILITY_NAMES {
            let (_, _, modifier) = self.saving_throw(character, ability);
            let title = format!("{ability} save");
            let mut request = RollRequest::new(title, RollKind::D20(modifier));
            self.apply_exhaustion_penalty(&mut request);
            let roll = if ability == "DEX" {
                ConditionRoll::DexSave
            } else {
                ConditionRoll::Save
            };
            self.apply_conditions(&mut request, roll, false);
            all.push(request);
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
        let total = death_save_total(natural, self.exhaustion_d20_penalty());
        let effect = match natural {
            20 => {
                (successes, failures) = (0, 0);
                "Back up with 1 HP!".to_string()
            }
            _ if total >= 10 => {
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

/// What a death save counts for the marks: the die with the Exhaustion penalty
/// taken off. A natural 1 or 20 keeps its own value.
fn death_save_total(natural: u32, penalty: i32) -> i32 {
    match natural {
        1 | 20 => natural as i32,
        _ => natural as i32 + penalty,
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

    fn with_conditions(conditions: &[&str]) -> Core {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.conditions = conditions.iter().map(|c| c.to_string()).collect();
        core
    }

    /// A plain d20 roll with the conditions of `conditions` applied.
    fn rolled(conditions: &[&str], roll: ConditionRoll) -> RollRequest {
        let core = with_conditions(conditions);
        let mut request = RollRequest::new("Test", RollKind::D20(0));
        core.apply_conditions(&mut request, roll, false);
        request
    }

    #[test]
    fn attacks_have_disadvantage_from_the_usual_conditions() {
        for condition in ["Blinded", "Frightened", "Poisoned", "Prone", "Restrained"] {
            let request = rolled(&[condition], ConditionRoll::Attack);
            assert_eq!(request.mode, D20Mode::Disadvantage, "{condition}");
            assert_eq!(request.mode_note, format!("Disadvantage: {condition}"));
        }
    }

    #[test]
    fn invisible_gives_attacks_advantage() {
        let request = rolled(&["Invisible"], ConditionRoll::Attack);
        assert_eq!(request.mode, D20Mode::Advantage);
        assert_eq!(request.mode_note, "Advantage: Invisible");
    }

    #[test]
    fn checks_only_have_disadvantage_from_frightened_and_poisoned() {
        assert_eq!(
            rolled(&["Prone"], ConditionRoll::Check).mode,
            D20Mode::Normal
        );
        for condition in ["Frightened", "Poisoned"] {
            let request = rolled(&[condition], ConditionRoll::Check);
            assert_eq!(request.mode, D20Mode::Disadvantage, "{condition}");
        }
    }

    #[test]
    fn dex_saves_have_disadvantage_only_from_restrained() {
        let request = rolled(&["Restrained"], ConditionRoll::DexSave);
        assert_eq!(request.mode, D20Mode::Disadvantage);
        let request = rolled(&["Poisoned"], ConditionRoll::DexSave);
        assert_eq!(request, RollRequest::new("Test", RollKind::D20(0)));
    }

    #[test]
    fn advantage_and_disadvantage_cancel_out() {
        let request = rolled(&["Invisible", "Prone"], ConditionRoll::Attack);
        assert_eq!(request.mode, D20Mode::Normal);
        assert_eq!(
            request.mode_note,
            "Advantage and disadvantage cancel out: Invisible, Prone"
        );
    }

    #[test]
    fn initiative_advantage_cancels_out_with_poisoned() {
        let core = with_conditions(&["Poisoned"]);
        let mut request = RollRequest::new("Initiative", RollKind::D20(0));
        request.mode = D20Mode::Advantage;
        core.apply_conditions(&mut request, ConditionRoll::Check, true);
        assert_eq!(request.mode, D20Mode::Normal);
        assert_eq!(
            request.mode_note,
            "Advantage and disadvantage cancel out: Poisoned"
        );
    }

    #[test]
    fn two_disadvantages_still_give_one_disadvantage() {
        let request = rolled(&["Poisoned", "Prone"], ConditionRoll::Attack);
        assert_eq!(request.mode, D20Mode::Disadvantage);
        assert_eq!(request.mode_note, "Disadvantage: Poisoned, Prone");
    }

    #[test]
    fn the_note_keeps_what_it_said_before() {
        let core = with_conditions(&["Prone"]);
        let mut request = roll_for("Unarmed Strike", "+5", "4 Bludgeoning", 0).unwrap();
        core.apply_conditions(&mut request, ConditionRoll::Attack, false);
        assert_eq!(request.mode, D20Mode::Disadvantage);
        assert_eq!(request.note, "Damage: 4 Bludgeoning");
        assert_eq!(request.mode_note, "Disadvantage: Prone");
        assert_eq!(
            request.shown_note(),
            "Damage: 4 Bludgeoning • Disadvantage: Prone"
        );
    }

    #[test]
    fn without_conditions_a_roll_is_unchanged() {
        assert_eq!(
            rolled(&[], ConditionRoll::Attack),
            RollRequest::new("Test", RollKind::D20(0))
        );
        let core = with_conditions(&[]);
        let mut initiative = RollRequest::new("Initiative", RollKind::D20(0));
        initiative.mode = D20Mode::Advantage;
        core.apply_conditions(&mut initiative, ConditionRoll::Check, true);
        assert_eq!(initiative.mode, D20Mode::Advantage);
        assert_eq!(initiative.mode_note, "");
    }

    #[test]
    fn a_picked_mode_replaces_the_one_from_conditions() {
        let mut request = rolled(&["Poisoned"], ConditionRoll::Check);
        assert_eq!(request.mode, D20Mode::Disadvantage);
        request.set_mode(D20Mode::Advantage);
        assert_eq!(request.mode, D20Mode::Advantage);
        assert_eq!(request.mode_note, "");
    }

    #[test]
    fn a_picked_mode_does_nothing_for_damage() {
        let damage = DamageRoll::from_text("1d8 fire").unwrap();
        let mut request = RollRequest::new("Fire bolt damage", RollKind::Damage(damage));
        request.set_mode(D20Mode::Advantage);
        assert_eq!(request.mode, D20Mode::Normal);
    }

    #[test]
    fn the_list_names_the_mode_in_one_word() {
        let mut request = RollRequest::new("Stealth check", RollKind::D20(-1));
        request.set_mode(D20Mode::Disadvantage);
        assert_eq!(request.short_label(), "d20-1 disadvantage");
        assert_eq!(request.label(), "d20-1 with Disadvantage");
        request.set_mode(D20Mode::Advantage);
        assert_eq!(request.short_label(), "d20-1 advantage");
        request.set_mode(D20Mode::Normal);
        assert_eq!(request.short_label(), "1d20-1");
    }

    #[test]
    fn spell_saves_and_death_saves_are_not_changed() {
        let core = with_conditions(&["Blinded", "Invisible", "Poisoned"]);
        let mut save = roll_for("Fireball", "DEX 16", "8d6 fire", 0).unwrap();
        core.apply_conditions(&mut save, ConditionRoll::Attack, false);
        assert_eq!(save.mode, D20Mode::Normal);
        assert_eq!(save.note, "Target: DEX save DC 16");

        let mut death = RollRequest::new("Death save", RollKind::DeathSave);
        core.apply_conditions(&mut death, ConditionRoll::Check, false);
        assert_eq!(death.mode, D20Mode::Normal);
        assert_eq!(death.note, "");
    }

    fn weapon_core(
        name: &str,
        dmg1: &str,
        dmg2: Option<&str>,
        properties: &[&str],
        feat: Option<&str>,
    ) -> Core {
        use serde_json::json;

        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.active_character = Some(crate::models::character::Character {
            strength: 12,
            dexterity: 14,
            ..Default::default()
        });
        core.active_total_level = Some(5);
        core.active_proficiency_bonus = Some(3);
        let mut damage = json!({"dmg1": dmg1, "dmgType": "S"});
        if let Some(dmg2) = dmg2 {
            damage["dmg2"] = json!(dmg2);
        }
        core.all_items = vec![
            serde_json::from_value(json!({
                "id": 1, "name": name, "source_id": 1, "type": "M|XPHB",
                "damage": damage, "properties": properties,
            }))
            .unwrap(),
        ];
        core.char_inventory = vec![
            serde_json::from_value(json!({
                "id": 1, "character_id": uuid::Uuid::nil(), "item_id": 1,
                "quantity": 1, "is_equipped": true, "is_attuned": false,
            }))
            .unwrap(),
        ];
        if let Some(name) = feat {
            core.all_feats = vec![
                serde_json::from_value(json!({
                    "id": 1, "name": name, "source_id": 1, "source_slug": "XPHB",
                    "prerequisite": null, "ability": null, "entries": [], "has_uses": false,
                }))
                .unwrap(),
            ];
            core.char_feats = vec![
                serde_json::from_value(json!({
                    "id": 1, "character_id": uuid::Uuid::nil(), "feat_id": 1,
                    "uses_remaining": null,
                }))
                .unwrap(),
            ];
        }
        core
    }

    #[test]
    fn versatile_weapon_rolls_two_handed_damage_without_dueling_bonus() {
        let core = weapon_core(
            "Longsword",
            "1d8",
            Some("1d10"),
            &["V|XPHB"],
            Some("Dueling"),
        );
        let row = core
            .attack_rows()
            .into_iter()
            .find(|r| r.name == "Longsword")
            .unwrap();
        // STR 12 (+1) and Dueling (+2) one-handed; two-handed drops Dueling.
        assert_eq!(row.damage, "1d8+3 Slashing");
        assert_eq!(row.two_handed.as_deref(), Some("1d10+1 Slashing"));

        let mut attack = core.attack_roll(&row).unwrap();
        assert!(!attack.both_hands);
        assert_eq!(attack.active_damage().unwrap().expr(false), "1d8+3");
        attack.both_hands = true;
        assert_eq!(attack.active_damage().unwrap().expr(false), "1d10+1");
        assert_eq!(attack.shown_note(), "Two hands: 1d10+1 Slashing");
        attack.mode_note = "Disadvantage: Prone".into();
        assert_eq!(
            attack.shown_note(),
            "Disadvantage: Prone • Two hands: 1d10+1 Slashing"
        );
    }

    #[test]
    fn a_weapon_without_versatile_has_no_two_handed_choice() {
        let core = weapon_core("Longsword", "1d8", Some("1d10"), &["H|XPHB"], None);
        let row = core
            .attack_rows()
            .into_iter()
            .find(|r| r.name == "Longsword")
            .unwrap();
        assert_eq!(row.two_handed, None);
        let attack = core.attack_roll(&row).unwrap();
        assert_eq!(attack.two_handed, None);
        assert_eq!(attack.active_damage().unwrap().expr(false), "1d8+1");
    }

    /// A spell of `level` that deals 2d6 and one more 1d6 per level above it.
    fn blast(level: i32, higher: serde_json::Value) -> crate::models::compendium::Spell {
        use serde_json::json;
        serde_json::from_value(json!({
            "id": 7, "name": "Test Blast", "source_id": 1, "level": level, "school": "V",
            "entries": ["Deal {@damage 2d6} Fire damage."], "entries_higher_lvl": higher,
        }))
        .unwrap()
    }

    fn scaled() -> serde_json::Value {
        serde_json::json!([{"type": "entries", "entries": ["More: {@scaledamage 1d6|2-9|1d6}."]}])
    }

    /// A character with slots of levels 1 to 3 (4, 3 and 2 of them), casting `spell`.
    fn slotted(spell: crate::models::compendium::Spell) -> Core {
        let mut core = with_conditions(&[]);
        core.active_character = Some(crate::models::character::Character::default());
        core.all_spells = vec![spell];
        core.char_spell_slots = vec![vec![4, 3, 2]; 5];
        core
    }

    fn cast(id: i32) -> CharacterSpell {
        CharacterSpell {
            spell_id: id,
            is_prepared: true,
            ..Default::default()
        }
    }

    #[test]
    fn the_dice_of_each_higher_level_join_the_same_size() {
        let damage = DamageRoll::from_text("8d6 fire").unwrap();
        assert_eq!(damage.clone().with_more("1d6", 2).expr(false), "10d6");
        assert_eq!(damage.clone().with_more("1d4", 1).expr(false), "8d6+1d4");
        assert_eq!(damage.with_more("1d6", 0).expr(false), "8d6");
        let flat = DamageRoll::from_text("1d4+4").unwrap();
        assert_eq!(flat.clone().with_more("5", 2).expr(false), "1d4+14");
        assert_eq!(flat.with_more("1d4+1", 1).expr(false), "2d4+5");
    }

    #[test]
    fn every_slot_level_from_the_spell_up_is_a_choice() {
        let core = slotted(blast(1, scaled()));
        let choices = core.slot_choices(7);
        let levels: Vec<_> = choices.iter().map(|c| (c.level, c.left, c.max)).collect();
        assert_eq!(levels, [(1, 4, 4), (2, 3, 3), (3, 2, 2)]);
        assert!(choices.iter().all(|c| !c.pact));
    }

    #[test]
    fn a_used_up_level_stays_listed_with_nothing_left() {
        let mut core = slotted(blast(1, scaled()));
        core.spell_slots_used[0] = 4;
        let first = core.slot_choices(7)[0];
        assert_eq!((first.level, first.left, first.max), (1, 0, 4));
    }

    #[test]
    fn cantrips_and_spells_without_higher_dice_have_no_choice() {
        assert!(slotted(blast(0, scaled())).slot_choices(7).is_empty());
        assert!(
            slotted(blast(1, serde_json::json!(null)))
                .slot_choices(7)
                .is_empty()
        );
    }

    #[test]
    fn a_spell_rolls_at_the_lowest_slot_and_names_the_level_above_its_own() {
        let core = slotted(blast(1, scaled()));
        let entry = cast(7);
        let lowest = core.spell_roll(&entry).unwrap();
        assert_eq!(lowest.title, "Test Blast damage");
        assert_eq!(lowest.expr(), "2d6");

        let third = core.spell_roll_at(&entry, 3).unwrap();
        assert_eq!(third.title, "Test Blast damage (level 3)");
        assert_eq!(third.expr(), "4d6");
    }

    #[test]
    fn without_slots_a_spell_rolls_at_its_own_level() {
        let mut core = slotted(blast(1, scaled()));
        core.char_spell_slots = Vec::new();
        assert!(core.slot_choices(7).is_empty());
        let roll = core.spell_roll(&cast(7)).unwrap();
        assert_eq!(roll.title, "Test Blast damage");
        assert_eq!(roll.expr(), "2d6");
    }

    #[test]
    fn an_upcast_attack_adds_damage_and_keeps_its_mode() {
        let core = slotted(blast(1, scaled()));
        let mut attack = RollRequest::new("Test Blast attack", RollKind::D20(5));
        attack.damage = DamageRoll::from_text("2d6 fire");
        attack.mode = D20Mode::Advantage;
        let upcast = core.upcast(attack, 7, 2);
        assert_eq!(upcast.title, "Test Blast attack (level 2)");
        assert_eq!(upcast.kind, RollKind::D20(5));
        assert_eq!(upcast.mode, D20Mode::Advantage);
        assert_eq!(upcast.damage.unwrap().expr(false), "3d6");
    }

    #[test]
    fn martial_arts_die_still_replaces_a_smaller_two_handed_die() {
        use serde_json::json;

        let mut core = weapon_core("Quarterstaff", "1d4", Some("1d6"), &["V|XPHB"], None);
        core.char_class_sections.push(crate::ClassFeatureSection {
            class_name: "Monk".into(),
            class_level: 5,
            features: vec![
                serde_json::from_value(json!({
                    "id": 1, "name": "Martial Arts", "source_slug": "XPHB",
                    "class_name": "Monk", "level": 1, "is_subclass_gate": false,
                    "entries": [""],
                }))
                .unwrap(),
            ],
            ..Default::default()
        });
        let row = core
            .attack_rows()
            .into_iter()
            .find(|r| r.name == "Quarterstaff")
            .unwrap();
        // Level 5 Martial Arts d8 replaces the smaller two-handed d6. A Monk's
        // monk weapon uses DEX (14, +2), not STR.
        assert_eq!(row.two_handed.as_deref(), Some("1d8+2 Slashing"));
    }

    /// A spell of `level` that deals `base` damage, with `tag` for its higher levels.
    fn tagged(level: i32, base: &str, tag: &str) -> crate::models::compendium::Spell {
        use serde_json::json;
        serde_json::from_value(json!({
            "id": 7, "name": "Test Blast", "source_id": 1, "level": level, "school": "V",
            "entries": [format!("Deal {{@damage {base}}} Fire damage.")],
            "entries_higher_lvl": [{"type": "entries", "entries": [format!("More: {tag}.")]}],
        }))
        .unwrap()
    }

    /// A character with one slot of every level from 1 to 9.
    fn every_level(spell: crate::models::compendium::Spell) -> Core {
        let mut core = slotted(spell);
        core.char_spell_slots = vec![vec![1; 9]; 5];
        core
    }

    #[test]
    fn a_list_of_levels_adds_dice_only_at_the_listed_levels() {
        let core = every_level(tagged(1, "3d6", "{@scaledamage 3d6|2,4,6,8|1d6}"));
        let entry = cast(7);
        let dice: Vec<String> = (1..=9)
            .map(|slot| core.spell_roll_at(&entry, slot).unwrap().expr())
            .collect();
        assert_eq!(
            dice,
            [
                "3d6", "3d6", "3d6", "4d6", "4d6", "5d6", "5d6", "6d6", "6d6"
            ]
        );
        let levels: Vec<i32> = core.slot_choices(7).iter().map(|c| c.level).collect();
        assert_eq!(levels, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn a_list_that_starts_higher_adds_nothing_below_its_first_level() {
        let core = every_level(tagged(1, "2d6", "{@scaledamage 1d6|3,5,7,9|1d6}"));
        let dice: Vec<String> = (1..=9)
            .map(|slot| core.spell_roll_at(&cast(7), slot).unwrap().expr())
            .collect();
        assert_eq!(
            dice,
            [
                "2d6", "2d6", "2d6", "2d6", "3d6", "3d6", "4d6", "4d6", "5d6"
            ]
        );
    }

    #[test]
    fn a_range_still_adds_at_every_level_above_the_spells_own() {
        let core = every_level(tagged(3, "8d6", "{@scaledamage 8d6|3-9|1d6}"));
        let roll = core.spell_roll_at(&cast(7), 5).unwrap();
        assert_eq!(roll.title, "Test Blast damage (level 5)");
        assert_eq!(roll.expr(), "10d6");
        assert_eq!(core.spell_roll_at(&cast(7), 3).unwrap().expr(), "8d6");
    }

    #[test]
    fn an_attack_spell_offers_each_level_with_its_own_dice() {
        let core = every_level(tagged(1, "3d6", "{@scaledamage 3d6|2,4,6,8|1d6}"));
        let mut attack = RollRequest::new("Test Blast attack", RollKind::D20(5));
        attack.damage = DamageRoll::from_text("3d6 fire");
        let dice: Vec<String> = core
            .slot_choices(7)
            .iter()
            .map(|c| {
                core.upcast(attack.clone(), 7, c.level)
                    .damage
                    .unwrap()
                    .expr(false)
            })
            .collect();
        assert_eq!(
            dice,
            [
                "3d6", "3d6", "3d6", "4d6", "4d6", "5d6", "5d6", "6d6", "6d6"
            ]
        );
    }

    #[test]
    fn a_broken_tag_rolls_the_base_dice_without_a_panic() {
        let core = every_level(tagged(1, "3d6", "{@scaledamage 3d6|two,four|1d6}"));
        let roll = core.spell_roll_at(&cast(7), 5).unwrap();
        assert_eq!(roll.expr(), "3d6");
        let empty = every_level(tagged(1, "3d6", "{@scaledamage |2,4|}"));
        assert!(empty.slot_choices(7).is_empty());
    }

    /// A character of the 2024 rules (`XPHB`) or the 2014 rules, at an Exhaustion
    /// level, with nothing else that changes its rolls.
    fn exhausted(source: &str, level: i32) -> Core {
        let mut core = with_conditions(&[]);
        core.classes = vec![
            serde_json::from_value(serde_json::json!({
                "id": 1, "name": "Fighter", "source_slug": source, "hit_die": 10,
                "skill_choices": null, "starting_equipment": null,
            }))
            .unwrap(),
        ];
        core.active_class_id = 1;
        core.active_character = Some(crate::models::character::Character::default());
        core.exhaustion = level;
        if level > 0 {
            core.conditions = vec!["Exhaustion".into()];
        }
        core
    }

    /// The d20 rolls of the sheet with their modifiers, in the order of the list.
    fn d20s(core: &Core) -> Vec<(String, i32)> {
        core.roll_choices("")
            .into_iter()
            .filter_map(|r| match &r.kind {
                RollKind::D20(modifier) => Some((r.title.clone(), *modifier)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_2024_rules_take_two_per_level_off_every_d20_roll() {
        let plain = d20s(&exhausted("XPHB", 0));
        let tired = d20s(&exhausted("XPHB", 2));
        assert!(plain.iter().any(|(title, _)| title == "Initiative"));
        assert_eq!(plain.len(), tired.len());
        for ((title, before), (_, after)) in plain.iter().zip(&tired) {
            assert_eq!(*after, before - 4, "{title}");
        }
    }

    #[test]
    fn the_2024_penalty_is_named_and_stays_when_a_mode_is_picked() {
        let core = exhausted("XPHB", 2);
        let mut roll = core.initiative_roll();
        assert_eq!(roll.note, "Exhaustion 2: -4");
        roll.set_mode(D20Mode::Advantage);
        assert_eq!(roll.mode, D20Mode::Advantage);
        assert!(roll.shown_note().contains("Exhaustion 2: -4"));
    }

    #[test]
    fn the_2024_rules_keep_the_conditions_as_they_are() {
        let mut core = exhausted("XPHB", 3);
        core.conditions.push("Poisoned".into());
        let check = core.skill_roll(0).unwrap();
        assert_eq!(check.mode, D20Mode::Disadvantage);
        assert_eq!(check.mode_note, "Disadvantage: Poisoned");

        let mut plain = exhausted("XPHB", 0);
        plain.conditions.push("Poisoned".into());
        let (RollKind::D20(tired), RollKind::D20(before)) =
            (check.kind, plain.skill_roll(0).unwrap().kind)
        else {
            panic!("a skill check is a d20 roll");
        };
        assert_eq!(tired, before - 6);
    }

    #[test]
    fn the_2014_rules_give_disadvantage_by_level() {
        let mode = |level, roll| {
            let core = exhausted("PHB", level);
            let mut request = RollRequest::new("Test", RollKind::D20(0));
            core.apply_conditions(&mut request, roll, false);
            request.mode
        };
        assert_eq!(mode(0, ConditionRoll::Check), D20Mode::Normal);
        assert_eq!(mode(1, ConditionRoll::Check), D20Mode::Disadvantage);
        // Attacks and saves only from level 3.
        assert_eq!(mode(2, ConditionRoll::Attack), D20Mode::Normal);
        assert_eq!(mode(3, ConditionRoll::Attack), D20Mode::Disadvantage);
        assert_eq!(mode(3, ConditionRoll::Save), D20Mode::Disadvantage);
        assert_eq!(mode(3, ConditionRoll::DexSave), D20Mode::Disadvantage);
        assert_eq!(mode(2, ConditionRoll::Save), D20Mode::Normal);
    }

    #[test]
    fn the_2014_reason_names_the_level_with_the_other_conditions() {
        let mut core = exhausted("PHB", 1);
        core.conditions.push("Poisoned".into());
        let check = core.skill_roll(0).unwrap();
        assert_eq!(check.mode, D20Mode::Disadvantage);
        assert_eq!(check.mode_note, "Disadvantage: Poisoned, Exhaustion 1");

        let mut core = exhausted("PHB", 3);
        core.conditions.push("Invisible".into());
        let mut attack = RollRequest::new("Test", RollKind::D20(0));
        core.apply_conditions(&mut attack, ConditionRoll::Attack, false);
        assert_eq!(attack.mode, D20Mode::Normal);
        assert_eq!(
            attack.mode_note,
            "Advantage and disadvantage cancel out: Invisible, Exhaustion 3"
        );
    }

    #[test]
    fn a_death_save_counts_the_2024_penalty_but_not_a_natural_one_or_twenty() {
        assert_eq!(death_save_total(10, -4), 6);
        assert_eq!(death_save_total(15, -4), 11);
        assert_eq!(death_save_total(1, -4), 1);
        assert_eq!(death_save_total(20, -6), 20);
        assert_eq!(death_save_total(12, 0), 12);
    }

    #[test]
    fn the_death_save_roll_names_its_penalty_and_its_disadvantage() {
        let death = |source, level| {
            let mut rolls = exhausted(source, level).roll_choices("Death save");
            rolls.remove(0)
        };
        let tired = death("XPHB", 2);
        assert_eq!(tired.kind, RollKind::DeathSave);
        assert_eq!(tired.note, "Exhaustion 2: -4");
        assert_eq!(death("PHB", 2).mode, D20Mode::Normal);
        assert_eq!(death("PHB", 3).mode, D20Mode::Disadvantage);
    }

    #[test]
    fn exhaustion_takes_speed_by_the_rules_of_the_edition() {
        let speed = |source, level| exhausted(source, level).speed();
        assert_eq!(speed("XPHB", 0), 30);
        assert_eq!(
            (speed("XPHB", 1), speed("XPHB", 2), speed("XPHB", 6)),
            (25, 20, 0)
        );
        assert_eq!(
            (speed("PHB", 1), speed("PHB", 2), speed("PHB", 5)),
            (30, 15, 0)
        );
        // Exports read the speed without Exhaustion.
        assert_eq!(exhausted("PHB", 2).base_speed(), 30);
    }

    #[test]
    fn the_effects_are_named_in_short() {
        assert_eq!(
            exhausted("XPHB", 2).exhaustion_effects(),
            "d20 -4, speed -10 ft"
        );
        assert_eq!(exhausted("XPHB", 0).exhaustion_effects(), "");
        assert_eq!(
            exhausted("PHB", 1).exhaustion_effects(),
            "disadvantage on checks"
        );
        assert_eq!(
            exhausted("PHB", 6).exhaustion_effects(),
            "disadvantage on all d20 rolls, speed 0, max HP halved, death"
        );
        assert_eq!(
            exhausted("PHB", 2).exhaustion_effects(),
            "disadvantage on checks, speed halved"
        );
    }
}
