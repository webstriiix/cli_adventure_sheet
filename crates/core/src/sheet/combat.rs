//! What changes during play: rests, death saves, hit dice, spell slots, limited
//! uses, conditions and coins.

use crate::Core;
use crate::models::UpdateCharacterRequest;
use crate::models::actions::ResourcePool;
use crate::refresh::{REFUSED, sync_exhaustion_name};
use crate::sheet::actions_view::{FeatureRow, Uses};
use uuid::Uuid;

/// The condition whose level is set with `+` and `-`.
pub const EXHAUSTION: &str = "Exhaustion";

pub const ALL_CONDITIONS: &[&str] = &[
    "Blinded",
    "Charmed",
    "Deafened",
    "Exhaustion",
    "Frightened",
    "Grappled",
    "Incapacitated",
    "Invisible",
    "Paralyzed",
    "Petrified",
    "Poisoned",
    "Prone",
    "Restrained",
    "Stunned",
    "Unconscious",
];

/// What happens to the hit points of the open character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HpChange {
    Damage(i32),
    Heal(i32),
    /// Set the temporary hit points, which replace the old ones.
    Temporary(i32),
}

impl HpChange {
    /// Current and temporary hit points after the change.
    pub fn apply(self, current: i32, max: i32, temporary: i32) -> (i32, i32) {
        match self {
            Self::Damage(damage) => {
                let absorbed = damage.min(temporary);
                ((current - (damage - absorbed)).max(0), temporary - absorbed)
            }
            // A maximum that was lowered by hand can be below the current HP.
            Self::Heal(healing) => ((current + healing).min(max.max(current)), temporary),
            Self::Temporary(amount) => (current, amount),
        }
    }
}

impl Core {
    /// Deal damage, heal, or set temporary hit points, and save it. Nothing
    /// changes when the server cannot be reached.
    pub fn change_hp(&mut self, change: HpChange) {
        let Some(character) = self.active_character.clone() else {
            return;
        };
        let (old, old_temp) = (character.current_hp, character.temp_hp);
        let (hp, temp) = change.apply(old, character.max_hp, old_temp);
        if (hp, temp) == (old, old_temp) {
            self.status_msg = match change {
                HpChange::Damage(_) => "Already at 0 HP.".into(),
                HpChange::Heal(_) => "HP is already full.".into(),
                HpChange::Temporary(_) => format!("Temporary HP: {temp}"),
            };
            return;
        }
        let request = UpdateCharacterRequest {
            current_hp: Some(hp),
            temp_hp: Some(temp),
            ..UpdateCharacterRequest::from_character(&character)
        };
        let rt = self.rt.clone();
        match rt.block_on(self.client.update_character(character.id, &request)) {
            Ok(updated) => self.active_character = Some(updated),
            Err(e) => {
                self.status_msg = format!("HP not saved: {e}");
                return;
            }
        }
        let max = character.max_hp;
        self.status_msg = match change {
            HpChange::Damage(damage) if self.concentrating_on.is_some() && hp > 0 => {
                let dc = (damage / 2).clamp(10, 30);
                format!("Took {damage}: {hp}/{max} HP. Concentration: CON save DC {dc}.")
            }
            HpChange::Damage(damage) => format!("Took {damage}: {hp}/{max} HP."),
            HpChange::Heal(_) => format!("Healed {}: {hp}/{max} HP.", hp - old),
            HpChange::Temporary(_) => format!("Temporary HP: {temp}"),
        };
        // Whoever regains HP stops dying.
        if old == 0 && hp > 0 && (self.death_saves_success, self.death_saves_fail) != (0, 0) {
            let before = (self.death_saves_success, self.death_saves_fail);
            (self.death_saves_success, self.death_saves_fail) = (0, 0);
            if !self.persist_death_saves() {
                (self.death_saves_success, self.death_saves_fail) = before;
            }
        }
    }

    /// Give or spend Heroic Inspiration.
    pub fn toggle_inspiration(&mut self) {
        if let Some(ref mut ch) = self.active_character {
            let new_val = !ch.inspiration;
            let character = ch.clone();
            let req = UpdateCharacterRequest {
                inspiration: Some(new_val),
                ..UpdateCharacterRequest::from_character(&character)
            };
            let rt = self.rt.clone();
            let id = character.id;
            match rt.block_on(self.client.update_character(id, &req)) {
                Ok(updated) => {
                    self.active_character = Some(updated);
                    self.status_msg = if new_val {
                        "Inspiration gained!".into()
                    } else {
                        "Inspiration spent.".into()
                    };
                }
                Err(e) => self.status_msg = format!("Inspiration not saved: {e}"),
            }
        }
    }

    /// Mark one more successful death save; past the third, none.
    pub fn cycle_death_save_successes(&mut self) {
        let before = self.death_saves_success;
        if self.death_saves_success < 3 {
            self.death_saves_success += 1;
        } else {
            self.death_saves_success = 0;
        }
        self.status_msg = format!("Death successes: {}", self.death_saves_success);
        if !self.persist_death_saves() {
            self.death_saves_success = before;
        }
    }

    /// Mark one more failed death save; past the third, none.
    pub fn cycle_death_save_failures(&mut self) {
        let before = self.death_saves_fail;
        if self.death_saves_fail < 3 {
            self.death_saves_fail += 1;
        } else {
            self.death_saves_fail = 0;
        }
        self.status_msg = format!("Death fails: {}", self.death_saves_fail);
        if !self.persist_death_saves() {
            self.death_saves_fail = before;
        }
    }

    /// Spend one of the selected hit dice; past the last one, all are back.
    pub fn cycle_hit_dice_used(&mut self) {
        let dice = self.hit_dice();
        let Some(&(size, total, used)) = dice.get(self.hit_die_selected).or(dice.first()) else {
            return;
        };
        let Some(idx) = crate::hit_die_index(size) else {
            return;
        };
        let used = if used < total { used + 1 } else { 0 };
        let before = std::mem::replace(&mut self.hit_dice_used[idx], used as u8);
        self.status_msg = format!("Hit dice left: {}/{total} d{size}", total - used);
        if !self.persist_hit_dice(size, used) {
            self.hit_dice_used[idx] = before;
        }
    }

    /// Select the next hit die type of a multiclass character.
    pub fn select_next_hit_die(&mut self) {
        let dice = self.hit_dice();
        self.hit_die_selected = (self.hit_die_selected + 1) % dice.len().max(1);
        if let Some((size, ..)) = dice.get(self.hit_die_selected) {
            self.status_msg = format!("h now spends d{size}");
        }
    }

    /// Adjust the uses left of a feature by `delta` (−1 to spend, +1 to
    /// recover) and save it.
    pub fn change_limited_use(&mut self, feature: FeatureRow, delta: i32) {
        // A feature without uses of its own spends the pool it shares.
        let Some(uses) = feature
            .uses
            .clone()
            .or_else(|| feature.shares.as_ref().map(|s| s.uses.clone()))
        else {
            return;
        };
        let new_val = (uses.current + delta).clamp(0, uses.max);
        if new_val == uses.current {
            return;
        }

        // Using a feature such as Contingency Plan refills the pool it shares.
        let refilled = feature
            .shares
            .filter(|s| delta < 0 && s.regain > 0 && feature.uses.is_some());
        if let Some(pool) = &refilled
            && pool.uses.current == pool.uses.max
        {
            self.status_msg = format!("{}: no {} to regain", feature.name, pool.label);
            return;
        }
        // A failed save leaves everything else untouched, the shared pool too.
        let saved = if uses.on_server {
            self.change_server_uses(&uses, new_val)
        } else {
            self.change_local_uses(&uses, delta);
            true
        };
        if !saved {
            return;
        }
        self.status_msg = format!("{}: {}/{}", uses.counter, new_val, uses.max);

        if let Some(pool) = refilled {
            let left = (pool.uses.current + pool.regain).min(pool.uses.max);
            let saved = if pool.uses.on_server {
                self.change_server_uses(&pool.uses, left)
            } else {
                self.change_local_uses(&pool.uses, pool.regain);
                true
            };
            if !saved {
                return;
            }
            self.status_msg = format!("{}: {} {left}/{}", feature.name, pool.label, pool.uses.max);
        }
    }

    /// Save a counter on the server. Returns whether it was saved; on failure
    /// nothing that is shown or stored changes.
    fn change_server_uses(&mut self, uses: &Uses, new_val: i32) -> bool {
        let Some(char_id) = self.active_character.as_ref().map(|c| c.id) else {
            return false;
        };
        // A short rest on the server removes the counters that reset on it.
        let reset_on = if uses.reset.contains("Short") {
            "short_rest"
        } else {
            "long_rest"
        };
        let request = self
            .client
            .patch_resource_uses(char_id, &uses.counter, new_val, reset_on);
        if let Err(e) = self.rt.block_on(request) {
            self.status_msg = format!("{} not saved: {e}", uses.counter);
            return false;
        }

        if let Some(pools) = &mut self.resource_pools {
            match pools.iter_mut().find(|p| p.resource_name == uses.counter) {
                Some(pool) => {
                    pool.uses_remaining = new_val;
                    pool.reset_on = Some(reset_on.into());
                }
                None => pools.push(ResourcePool {
                    resource_name: uses.counter.clone(),
                    uses_remaining: new_val,
                    reset_on: Some(reset_on.into()),
                }),
            }
        }
        if let Some(item) = self
            .char_actions
            .as_mut()
            .and_then(|a| a.limited_use.iter_mut().find(|a| a.name == uses.counter))
        {
            item.current_uses = Some(new_val);
        }
        // The server counts it now, so the count kept on this computer goes.
        if self.spent_uses.remove(&uses.counter).is_some() {
            self.save_spent_uses();
        }
        true
    }

    /// Returns whether they were saved.
    fn persist_death_saves(&mut self) -> bool {
        let id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return true,
        };
        let rt = self.rt.clone();
        let s = self.death_saves_success as i32;
        let f = self.death_saves_fail as i32;
        match rt.block_on(self.client.patch_death_saves(id, s, f)) {
            Ok(updated) => {
                self.active_character = Some(updated);
                true
            }
            Err(e) => {
                self.status_msg = format!("Death saves not saved: {e}");
                false
            }
        }
    }

    /// Returns whether they were saved.
    fn persist_hit_dice(&mut self, size: i32, expended: i32) -> bool {
        let id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return true,
        };
        let rt = self.rt.clone();
        if let Err(e) = rt.block_on(self.client.patch_hit_dice(id, size, expended)) {
            self.status_msg = format!("Hit dice not saved: {e}");
            return false;
        }
        true
    }

    pub fn long_rest(&mut self) {
        let id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
        let had_exhaustion = self.exhaustion > 0;
        let rt = self.rt.clone();
        match rt.block_on(self.client.long_rest(id)) {
            Ok(updated) => {
                self.death_saves_success = 0;
                self.death_saves_fail = 0;
                self.spell_slots_used = [0u8; 9];
                self.hit_dice_used = [0u8; 4];
                self.active_character = Some(updated);
                self.refill_local_uses(true);
                self.status_msg = "Long rest complete! HP and spell slots restored.".to_string();
                if had_exhaustion {
                    self.lower_exhaustion_after_rest(id);
                }
            }
            Err(e) => self.status_msg = format!("Long rest failed: {e}"),
        }
    }

    /// A long rest takes one level of Exhaustion off. A server that keeps the
    /// level says what it is now, so it is read again; otherwise the level goes
    /// down here and is saved like any other change.
    fn lower_exhaustion_after_rest(&mut self, id: Uuid) {
        if self.exhaustion_on_server && self.conditions_on_server {
            let rt = self.rt.clone();
            if let Ok(answer) = rt.block_on(self.client.get_conditions(id))
                && let Some(level) = answer.exhaustion
            {
                self.conditions = answer.conditions;
                sync_exhaustion_name(&mut self.conditions, level);
                self.exhaustion = level;
                self.status_msg = format!("{} Exhaustion now {level}.", self.status_msg);
                self.save_open_sheet();
                return;
            }
        }
        let level = (self.exhaustion - 1).max(0);
        let message = format!("{} Exhaustion now {level}.", self.status_msg);
        self.save_conditions(id, self.conditions.clone(), level, message);
    }

    pub fn short_rest(&mut self) {
        let id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
        let rt = self.rt.clone();
        match rt.block_on(self.client.short_rest(id)) {
            Ok(updated) => {
                self.active_character = Some(updated);
                self.refill_local_uses(false);
                self.status_msg = "Short rest complete! Short-rest resources restored.".to_string();
            }
            Err(e) => self.status_msg = format!("Short rest failed: {e}"),
        }
    }

    fn save_spell_slots(&mut self, slot_idx: usize, used: u8) {
        let id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
        let rt = self.rt.clone();
        let level = (slot_idx + 1) as i32;
        match rt.block_on(self.client.patch_spell_slot(id, level, used.into())) {
            Ok(_) => self.spell_slots_used[slot_idx] = used,
            Err(e) => {
                self.status_msg = format!("Failed to save spell slot: {e}");
            }
        }
    }

    /// Spend (+1) or recover (-1) a Pact Magic slot when the pressed level is
    /// the warlock's slot level and no regular slot was used for it.
    fn change_pact_slots(&mut self, slot_idx: usize, delta: i32) {
        let Some(id) = self.active_character.as_ref().map(|c| c.id) else {
            return;
        };
        let expended = match self.pact_magic() {
            Some(pact) if pact.slot_level == slot_idx as i32 + 1 => pact.expended + delta,
            _ => return,
        };
        if expended < 0 || self.pact_magic().is_some_and(|pact| expended > pact.max) {
            return;
        }
        let rt = self.rt.clone();
        match rt.block_on(self.client.patch_pact_slots(id, expended)) {
            Ok(slots) => self.char_spellcasting_slots = Some(slots),
            Err(e) => self.status_msg = format!("Failed to save pact slot: {e}"),
        }
    }

    /// Spend a slot of level `slot_idx` + 1: a regular one, or else a Pact Magic one.
    pub fn spend_spell_slot(&mut self, slot_idx: usize) {
        let max = self.spell_slots_max_for_slot(slot_idx);

        if max > 0 && self.spell_slots_used[slot_idx] < max {
            self.save_spell_slots(slot_idx, self.spell_slots_used[slot_idx] + 1);
        } else {
            self.change_pact_slots(slot_idx, 1);
        }
    }

    /// Recover a slot of level `slot_idx` + 1.
    pub fn recover_spell_slot(&mut self, slot_idx: usize) {
        let max = self.spell_slots_max_for_slot(slot_idx);

        if max > 0 && self.spell_slots_used[slot_idx] > 0 {
            self.save_spell_slots(slot_idx, self.spell_slots_used[slot_idx] - 1);
        } else {
            self.change_pact_slots(slot_idx, -1);
        }
    }

    /// Concentrate on a spell, or stop when it is the one already.
    pub fn toggle_concentration(&mut self, sid: i32) {
        let Some(id) = self.active_character.as_ref().map(|c| c.id) else {
            return;
        };
        if self.refuse_sheet_change(self.concentration_on_server) {
            return;
        }
        let (next, message) = if self.concentrating_on == Some(sid) {
            (None, "Concentration dropped.".to_string())
        } else {
            (
                Some(sid),
                format!("Concentrating on {}.", self.spell_name(sid)),
            )
        };
        match self.save_concentration(id, next) {
            Ok(()) => self.status_msg = message,
            Err(e) => self.status_msg = format!("Concentration not saved: {e}"),
        }
    }

    /// Whether a change to the open sheet must wait. A server that keeps the
    /// value needs confirmed data; an older one only needs the copy not to be
    /// refreshing, because a running refresh would write back what it read first.
    pub(crate) fn refuse_sheet_change(&mut self, on_server: bool) -> bool {
        if on_server {
            self.refuse_while_sheet_refreshes()
        } else if self.sheet_refreshing() {
            self.status_msg = REFUSED.into();
            true
        } else {
            false
        }
    }

    /// Set the concentration of `id`. A server that keeps it stores it first and
    /// the stored value is kept; an older one saves it on this computer. On
    /// failure nothing changes and the error is returned.
    pub(crate) fn save_concentration(&mut self, id: Uuid, next: Option<i32>) -> Result<(), String> {
        if self.concentration_on_server {
            let rt = self.rt.clone();
            let stored = rt
                .block_on(self.client.put_concentration(id, next))
                .map_err(|e| e.to_string())?;
            self.concentrating_on = stored;
        } else {
            self.concentrating_on = next;
        }
        self.save_open_sheet();
        Ok(())
    }

    /// Add a condition, or remove it when the character has it. Exhaustion
    /// goes from level 0 to 1 and back. A server that keeps conditions gets the
    /// whole new list; an older one keeps it on this computer only. Nothing
    /// changes when the server refuses it.
    pub fn toggle_condition(&mut self, cond: &str) {
        if cond == EXHAUSTION {
            let next = if self.exhaustion > 0 { 0 } else { 1 };
            self.set_exhaustion(next);
            return;
        }
        let Some(id) = self.active_character.as_ref().map(|c| c.id) else {
            return;
        };
        if self.refuse_sheet_change(self.conditions_on_server) {
            return;
        }

        let mut conditions = self.conditions.clone();
        let cond = cond.to_string();
        let message = if let Some(pos) = conditions.iter().position(|c| c == &cond) {
            conditions.remove(pos);
            format!("Removed: {cond}")
        } else {
            conditions.push(cond.clone());
            format!("Added: {cond}")
        };
        self.save_conditions(id, conditions, self.exhaustion, message);
    }

    /// Set the Exhaustion level, from 0 to 6, and save it with the other
    /// conditions. Nothing changes when the server refuses it.
    pub fn set_exhaustion(&mut self, level: i32) {
        let Some(id) = self.active_character.as_ref().map(|c| c.id) else {
            return;
        };
        if self.refuse_sheet_change(self.conditions_on_server) {
            return;
        }
        let level = level.clamp(0, 6);
        if level == self.exhaustion {
            self.status_msg = format!("Exhaustion is {level}.");
            return;
        }
        let message = match level {
            0 => "Exhaustion removed.".to_string(),
            n => format!("Exhaustion: {n}"),
        };
        self.save_conditions(id, self.conditions.clone(), level, message);
    }

    /// Raise or lower the Exhaustion level by `delta`, within 0 to 6.
    pub fn change_exhaustion(&mut self, delta: i32) {
        self.set_exhaustion(self.exhaustion + delta);
    }

    /// Save the conditions and the Exhaustion level together. A server that
    /// keeps them gets both, and its answer is what is shown; an older one keeps
    /// them on this computer. On failure nothing changes.
    fn save_conditions(
        &mut self,
        id: Uuid,
        mut conditions: Vec<String>,
        level: i32,
        message: String,
    ) {
        sync_exhaustion_name(&mut conditions, level);
        if !self.conditions_on_server {
            self.conditions = conditions;
            self.exhaustion = level;
            self.status_msg = message;
            self.save_open_sheet();
            return;
        }
        let rt = self.rt.clone();
        match rt.block_on(self.client.put_conditions(id, &conditions, level)) {
            Ok(answer) => {
                // A server without the level answers without it: the level sent stays.
                let level = answer.exhaustion.unwrap_or(level);
                self.conditions = answer.conditions;
                sync_exhaustion_name(&mut self.conditions, level);
                self.exhaustion = level;
                self.exhaustion_on_server = answer.exhaustion.is_some();
                self.status_msg = message;
                self.save_open_sheet();
            }
            Err(e) => self.status_msg = format!("Conditions not saved: {e}"),
        }
    }

    /// Choose a weapon for Weapon Mastery, or drop it. Two at most.
    pub fn toggle_weapon_mastery(&mut self, name: String) {
        if let Some(pos) = self.char_weapon_masteries.iter().position(|w| w == &name) {
            self.char_weapon_masteries.remove(pos);
            self.status_msg = format!("Removed Weapon Mastery: {}", name);
        } else if self.char_weapon_masteries.len() < 2 {
            self.char_weapon_masteries.push(name.clone());
            self.status_msg = format!("Added Weapon Mastery: {}", name);
        } else {
            self.status_msg = "Maximum 2 Weapon Masteries selected.".to_string();
        }
    }

    /// Add `delta` coins of a kind: 0 = platinum, 1 = gold, 2 = electrum,
    /// 3 = silver, 4 = copper.
    pub fn adjust_currency(&mut self, currency_idx: usize, delta: i32) {
        let currency_name = ["PP", "GP", "EP", "SP", "CP"][currency_idx];
        // Changed in a copy, so a failed request leaves the coins as they were.
        if let Some(mut character) = self.active_character.clone() {
            let ch = &mut character;
            let field = match currency_idx {
                0 => &mut ch.pp,
                1 => &mut ch.gp,
                2 => &mut ch.ep,
                3 => &mut ch.sp,
                4 => &mut ch.cp,
                _ => return,
            };
            *field = (*field + delta).max(0);
            let new_val = *field;

            // Persist via API
            let req = UpdateCharacterRequest {
                pp: Some(character.pp),
                gp: Some(character.gp),
                ep: Some(character.ep),
                sp: Some(character.sp),
                cp: Some(character.cp),
                ..UpdateCharacterRequest::from_character(&character)
            };
            let rt = self.rt.clone();
            let id = character.id;
            match rt.block_on(self.client.update_character(id, &req)) {
                Ok(updated) => {
                    self.active_character = Some(updated);
                    self.status_msg = format!("{}: {}", currency_name, new_val);
                }
                Err(e) => {
                    self.status_msg = format!("Failed to update currency: {e}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::HpChange::{Damage, Heal, Temporary};

    #[test]
    fn hp_stays_between_zero_and_the_maximum() {
        // Current, maximum and temporary HP before; current and temporary after.
        for (change, (current, max, temporary), expected) in [
            (Damage(7), (20, 30, 0), (13, 0)),
            (Damage(7), (20, 30, 5), (18, 0)),
            (Damage(3), (20, 30, 5), (20, 2)),
            (Damage(99), (20, 30, 5), (0, 0)),
            (Heal(7), (20, 30, 5), (27, 5)),
            (Heal(99), (20, 30, 0), (30, 0)),
            (Heal(5), (35, 30, 0), (35, 0)),
            (Temporary(8), (20, 30, 5), (20, 8)),
        ] {
            assert_eq!(
                change.apply(current, max, temporary),
                expected,
                "{change:?} at {current}/{max} +{temporary}"
            );
        }
    }
}

/// Conditions against a fake server. Each route is one request line with its
/// answer; a request without a route gets a 404, as an older server answers.
#[cfg(test)]
pub(crate) mod condition_tests {
    use crate::Core;
    use crate::client::ApiClient;
    use crate::models::character::Character;
    use crate::refresh::sheet_file;
    use crate::utils::storage::FullCharacterCache;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::mpsc::{Receiver, channel};
    use uuid::Uuid;

    /// Request line without the version, the status and the body to answer with.
    pub(crate) type Route = (String, u16, String);

    /// Returns the server's address and a receiver of (request line, body) for
    /// every request it gets.
    pub(crate) fn routed_server(routes: Vec<Route>) -> (String, Receiver<(String, String)>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/v1", listener.local_addr().unwrap());
        let (sent, received) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let mut head = String::new();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    head.push_str(&line);
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();

                let request = head
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim_end_matches(" HTTP/1.1")
                    .to_string();
                let (status, reply) = match routes.iter().find(|(line, ..)| *line == request) {
                    Some((_, status, reply)) => (*status, reply.clone()),
                    None => (404, String::new()),
                };
                let _ = sent.send((request, String::from_utf8_lossy(&body).into_owned()));

                let mut stream = reader.into_inner();
                let reason = match status {
                    200 => "OK",
                    400 => "Bad Request",
                    _ => "Not Found",
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            }
        });
        (url, received)
    }

    pub(crate) fn active(id: Uuid) -> Character {
        Character {
            id,
            max_hp: 30,
            current_hp: 30,
            ..Default::default()
        }
    }

    /// The character route, which every sheet needs.
    pub(crate) fn character_route(id: Uuid) -> Route {
        (
            format!("GET /api/v1/characters/{id}"),
            200,
            serde_json::to_string(&active(id)).unwrap(),
        )
    }

    fn conditions_route(method: &str, id: Uuid, status: u16, body: &str) -> Route {
        (
            format!("{method} /api/v1/characters/{id}/conditions"),
            status,
            body.into(),
        )
    }

    pub(crate) fn concentration_route(method: &str, id: Uuid, status: u16, body: &str) -> Route {
        (
            format!("{method} /api/v1/characters/{id}/concentration"),
            status,
            body.into(),
        )
    }

    pub(crate) fn core_for(url: String) -> (Core, tokio::runtime::Runtime) {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let core = Core::new(ApiClient::for_server(url), rt.handle().clone());
        (core, rt)
    }

    #[test]
    fn the_list_of_a_server_that_keeps_conditions_is_used() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![
            character_route(id),
            conditions_route("GET", id, 200, r#"{"conditions":["Poisoned"]}"#),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        assert_eq!(core.conditions, ["Poisoned"]);
        assert!(core.conditions_on_server);
    }

    #[test]
    fn an_older_server_keeps_the_saved_list() {
        let id = Uuid::new_v4();
        // No conditions route: the server answers 404.
        let (url, _sent) = routed_server(vec![character_route(id)]);
        let (mut core, _rt) = core_for(url);
        core.storage.save_cache(
            &sheet_file(id),
            &FullCharacterCache {
                character: active(id),
                conditions: vec!["Prone".into()],
                conditions_on_server: true,
                ..Default::default()
            },
        );
        assert!(core.load_character_sheet(id));
        assert_eq!(core.conditions, ["Prone"]);
        assert!(!core.conditions_on_server);
    }

    #[test]
    fn a_cache_from_before_conditions_still_loads() {
        let id = Uuid::new_v4();
        let mut old = serde_json::to_value(FullCharacterCache {
            character: active(id),
            ..Default::default()
        })
        .unwrap();
        let fields = old.as_object_mut().unwrap();
        fields.remove("conditions");
        fields.remove("conditions_on_server");
        let (url, _sent) = routed_server(vec![]);
        let (core, _rt) = core_for(url);
        core.storage.save_cache(&sheet_file(id), &old);

        let loaded: FullCharacterCache = core
            .storage
            .load_cache(&sheet_file(id))
            .expect("the old cache still reads");
        assert!(loaded.conditions.is_empty());
        assert!(!loaded.conditions_on_server);
    }

    #[test]
    fn another_character_does_not_carry_the_conditions() {
        let (url, _sent) = routed_server(vec![]);
        let (mut core, _rt) = core_for(url);
        core.conditions = vec!["Poisoned".into()];
        core.conditions_on_server = true;
        core.apply_character_data(FullCharacterCache {
            character: active(Uuid::new_v4()),
            ..Default::default()
        });
        assert!(core.conditions.is_empty());
        assert!(!core.conditions_on_server);
    }

    #[test]
    fn choosing_a_condition_sends_the_whole_list() {
        let id = Uuid::new_v4();
        let (url, sent) = routed_server(vec![
            character_route(id),
            conditions_route("GET", id, 200, r#"{"conditions":["Prone"]}"#),
            conditions_route("PUT", id, 200, r#"{"conditions":["Prone","Poisoned"]}"#),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        core.toggle_condition("Poisoned");

        let (request, body) = sent
            .try_iter()
            .find(|(request, _)| request.starts_with("PUT"))
            .expect("a PUT was sent");
        assert_eq!(request, format!("PUT /api/v1/characters/{id}/conditions"));
        let sent_list: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            sent_list,
            json!({"conditions": ["Prone", "Poisoned"], "exhaustion": 0})
        );
        assert_eq!(core.conditions, ["Prone", "Poisoned"]);
        assert_eq!(core.status_msg, "Added: Poisoned");
    }

    #[test]
    fn a_refused_change_restores_the_list_and_says_why() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![
            character_route(id),
            conditions_route("GET", id, 200, r#"{"conditions":["Prone"]}"#),
            conditions_route("PUT", id, 400, "unknown condition: Bogus"),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        core.toggle_condition("Bogus");
        assert_eq!(core.conditions, ["Prone"]);
        assert!(
            core.status_msg.starts_with("Conditions not saved:"),
            "{}",
            core.status_msg
        );
    }

    #[test]
    fn with_an_older_server_a_condition_comes_back_after_reloading() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![character_route(id)]);
        let (mut core, _rt) = core_for(url.clone());
        assert!(core.load_character_sheet(id));
        core.toggle_condition("Poisoned");
        assert_eq!(core.conditions, ["Poisoned"]);
        assert!(!core.conditions_on_server);

        // Another run of the app, opening the same saved copy.
        let (mut reopened, _rt2) = core_for(url);
        assert!(reopened.load_character_sheet(id));
        assert_eq!(reopened.conditions, ["Poisoned"]);
    }

    #[test]
    fn the_concentration_of_a_server_that_keeps_it_is_used() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![
            character_route(id),
            concentration_route("GET", id, 200, r#"{"spell_id":12}"#),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        assert_eq!(core.concentrating_on, Some(12));
        assert!(core.concentration_on_server);
    }

    #[test]
    fn an_older_server_keeps_the_saved_concentration() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![character_route(id)]);
        let (mut core, _rt) = core_for(url);
        core.storage.save_cache(
            &sheet_file(id),
            &FullCharacterCache {
                character: active(id),
                concentration: Some(5),
                concentration_on_server: true,
                ..Default::default()
            },
        );
        assert!(core.load_character_sheet(id));
        assert_eq!(core.concentrating_on, Some(5));
        assert!(!core.concentration_on_server);
    }

    #[test]
    fn a_cache_from_before_concentration_still_loads() {
        let id = Uuid::new_v4();
        let mut old = serde_json::to_value(FullCharacterCache {
            character: active(id),
            ..Default::default()
        })
        .unwrap();
        let fields = old.as_object_mut().unwrap();
        fields.remove("concentration");
        fields.remove("concentration_on_server");
        let (url, _sent) = routed_server(vec![]);
        let (core, _rt) = core_for(url);
        core.storage.save_cache(&sheet_file(id), &old);

        let loaded: FullCharacterCache = core
            .storage
            .load_cache(&sheet_file(id))
            .expect("the old cache still reads");
        assert_eq!(loaded.concentration, None);
        assert!(!loaded.concentration_on_server);
    }

    #[test]
    fn another_character_does_not_carry_the_concentration() {
        let (url, _sent) = routed_server(vec![]);
        let (mut core, _rt) = core_for(url);
        core.concentrating_on = Some(12);
        core.concentration_on_server = true;
        core.apply_character_data(FullCharacterCache {
            character: active(Uuid::new_v4()),
            ..Default::default()
        });
        assert_eq!(core.concentrating_on, None);
        assert!(!core.concentration_on_server);
    }

    #[test]
    fn z_sends_the_spell_and_z_again_sends_null() {
        let id = Uuid::new_v4();
        let (url, sent) = routed_server(vec![
            character_route(id),
            concentration_route("GET", id, 200, r#"{"spell_id":null}"#),
            concentration_route("PUT", id, 200, r#"{"spell_id":12}"#),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        core.toggle_concentration(12);
        let (request, body) = sent
            .try_iter()
            .find(|(request, _)| request.starts_with("PUT"))
            .expect("a PUT was sent");
        assert_eq!(
            request,
            format!("PUT /api/v1/characters/{id}/concentration")
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            json!({"spell_id": 12})
        );
        assert_eq!(core.concentrating_on, Some(12));
    }

    #[test]
    fn z_on_the_spell_you_concentrate_on_sends_null() {
        let id = Uuid::new_v4();
        let (url, sent) = routed_server(vec![
            character_route(id),
            concentration_route("GET", id, 200, r#"{"spell_id":12}"#),
            concentration_route("PUT", id, 200, r#"{"spell_id":null}"#),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        core.toggle_concentration(12);
        let (_, body) = sent
            .try_iter()
            .find(|(request, _)| request.starts_with("PUT"))
            .expect("a PUT was sent");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            json!({"spell_id": null})
        );
        assert_eq!(core.concentrating_on, None);
        assert_eq!(core.status_msg, "Concentration dropped.");
    }

    #[test]
    fn a_refused_concentration_comes_back_with_its_message() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![
            character_route(id),
            concentration_route("GET", id, 200, r#"{"spell_id":12}"#),
            concentration_route("PUT", id, 400, "unknown spell: Bogus"),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        core.toggle_concentration(13);
        assert_eq!(core.concentrating_on, Some(12));
        assert!(
            core.status_msg.starts_with("Concentration not saved:"),
            "{}",
            core.status_msg
        );
    }

    #[test]
    fn with_an_older_server_a_concentration_comes_back_after_reloading() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![character_route(id)]);
        let (mut core, _rt) = core_for(url.clone());
        assert!(core.load_character_sheet(id));
        core.toggle_concentration(12);
        assert_eq!(core.concentrating_on, Some(12));

        let (mut reopened, _rt2) = core_for(url);
        assert!(reopened.load_character_sheet(id));
        assert_eq!(reopened.concentrating_on, Some(12));
    }

    fn long_rest_route(id: Uuid) -> Route {
        (
            format!("POST /api/v1/characters/{id}/long-rest"),
            200,
            serde_json::to_string(&active(id)).unwrap(),
        )
    }

    /// A saved copy of a character with the given conditions and level.
    fn saved_with(id: Uuid, conditions: &[&str], exhaustion: i32) -> FullCharacterCache {
        FullCharacterCache {
            character: active(id),
            conditions: conditions.iter().map(|c| c.to_string()).collect(),
            conditions_on_server: true,
            exhaustion,
            exhaustion_on_server: true,
            ..Default::default()
        }
    }

    #[test]
    fn the_level_of_a_server_that_keeps_it_is_used() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![
            character_route(id),
            conditions_route(
                "GET",
                id,
                200,
                r#"{"conditions":["Exhaustion"],"exhaustion":3}"#,
            ),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        assert_eq!(core.exhaustion, 3);
        assert!(core.exhaustion_on_server);
        assert_eq!(core.conditions, ["Exhaustion"]);
    }

    #[test]
    fn a_server_without_the_level_keeps_the_saved_one() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![
            character_route(id),
            conditions_route("GET", id, 200, r#"{"conditions":["Prone","Exhaustion"]}"#),
        ]);
        let (mut core, _rt) = core_for(url);
        core.storage.save_cache(
            &sheet_file(id),
            &saved_with(id, &["Prone", "Exhaustion"], 2),
        );
        assert!(core.load_character_sheet(id));
        assert_eq!(core.exhaustion, 2);
        assert!(!core.exhaustion_on_server);
        assert_eq!(core.conditions, ["Prone", "Exhaustion"]);
    }

    #[test]
    fn a_name_on_the_server_without_a_saved_level_counts_as_one() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![
            character_route(id),
            conditions_route("GET", id, 200, r#"{"conditions":["Exhaustion"]}"#),
        ]);
        let (mut core, _rt) = core_for(url);
        core.storage
            .save_cache(&sheet_file(id), &saved_with(id, &[], 0));
        assert!(core.load_character_sheet(id));
        assert_eq!(core.exhaustion, 1);
        assert_eq!(core.conditions, ["Exhaustion"]);
    }

    #[test]
    fn no_name_on_the_server_clears_the_saved_level() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![
            character_route(id),
            conditions_route("GET", id, 200, r#"{"conditions":["Prone"]}"#),
        ]);
        let (mut core, _rt) = core_for(url);
        core.storage
            .save_cache(&sheet_file(id), &saved_with(id, &["Exhaustion"], 2));
        assert!(core.load_character_sheet(id));
        assert_eq!(core.exhaustion, 0);
        assert_eq!(core.conditions, ["Prone"]);
    }

    #[test]
    fn an_older_server_keeps_the_level_on_this_computer() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![character_route(id)]);
        let (mut core, _rt) = core_for(url);
        core.storage
            .save_cache(&sheet_file(id), &saved_with(id, &["Exhaustion"], 4));
        assert!(core.load_character_sheet(id));
        assert_eq!(core.exhaustion, 4);
        assert!(!core.exhaustion_on_server);
    }

    #[test]
    fn a_saved_name_without_a_level_counts_as_one() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![character_route(id)]);
        let (mut core, _rt) = core_for(url);
        core.storage
            .save_cache(&sheet_file(id), &saved_with(id, &["Exhaustion"], 0));
        assert!(core.load_character_sheet(id));
        assert_eq!(core.exhaustion, 1);
    }

    #[test]
    fn another_character_does_not_carry_the_level() {
        let (url, _sent) = routed_server(vec![]);
        let (mut core, _rt) = core_for(url);
        core.exhaustion = 3;
        core.exhaustion_on_server = true;
        core.apply_character_data(FullCharacterCache {
            character: active(Uuid::new_v4()),
            ..Default::default()
        });
        assert_eq!(core.exhaustion, 0);
        assert!(!core.exhaustion_on_server);
    }

    #[test]
    fn plus_sends_the_level_with_the_list() {
        let id = Uuid::new_v4();
        let (url, sent) = routed_server(vec![
            character_route(id),
            conditions_route("GET", id, 200, r#"{"conditions":[],"exhaustion":0}"#),
            conditions_route(
                "PUT",
                id,
                200,
                r#"{"conditions":["Exhaustion"],"exhaustion":1}"#,
            ),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        core.change_exhaustion(1);

        let (_, body) = sent
            .try_iter()
            .find(|(request, _)| request.starts_with("PUT"))
            .expect("a PUT was sent");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            json!({"conditions": ["Exhaustion"], "exhaustion": 1})
        );
        assert_eq!(core.exhaustion, 1);
        assert!(core.exhaustion_on_server);
        assert_eq!(core.conditions, ["Exhaustion"]);
        assert_eq!(core.status_msg, "Exhaustion: 1");
    }

    #[test]
    fn the_level_stays_between_0_and_6_without_a_request() {
        let id = Uuid::new_v4();
        let (url, sent) = routed_server(vec![
            character_route(id),
            conditions_route(
                "GET",
                id,
                200,
                r#"{"conditions":["Exhaustion"],"exhaustion":6}"#,
            ),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        core.change_exhaustion(1);
        assert_eq!(
            (core.exhaustion, core.status_msg.as_str()),
            (6, "Exhaustion is 6.")
        );
        core.set_exhaustion(9);
        assert_eq!(core.exhaustion, 6);

        let (url, sent_low) = routed_server(vec![
            character_route(id),
            conditions_route("GET", id, 200, r#"{"conditions":[],"exhaustion":0}"#),
        ]);
        let (mut low, _rt2) = core_for(url);
        assert!(low.load_character_sheet(id));
        low.change_exhaustion(-1);
        assert_eq!(
            (low.exhaustion, low.status_msg.as_str()),
            (0, "Exhaustion is 0.")
        );

        assert!(
            sent.try_iter()
                .all(|(request, _)| !request.starts_with("PUT"))
        );
        assert!(
            sent_low
                .try_iter()
                .all(|(request, _)| !request.starts_with("PUT"))
        );
    }

    #[test]
    fn enter_on_the_exhaustion_row_toggles_level_one() {
        let id = Uuid::new_v4();
        let (url, sent) = routed_server(vec![
            character_route(id),
            conditions_route("GET", id, 200, r#"{"conditions":[],"exhaustion":0}"#),
            conditions_route(
                "PUT",
                id,
                200,
                r#"{"conditions":["Exhaustion"],"exhaustion":1}"#,
            ),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        core.toggle_condition("Exhaustion");

        let (_, body) = sent
            .try_iter()
            .find(|(request, _)| request.starts_with("PUT"))
            .expect("a PUT was sent");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap()["exhaustion"],
            1
        );
        assert_eq!(core.exhaustion, 1);
    }

    #[test]
    fn a_refused_level_stays_as_it_was() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![
            character_route(id),
            conditions_route("GET", id, 200, r#"{"conditions":[],"exhaustion":0}"#),
            conditions_route("PUT", id, 400, "exhaustion out of range"),
        ]);
        let (mut core, _rt) = core_for(url);
        assert!(core.load_character_sheet(id));
        core.change_exhaustion(1);
        assert_eq!(core.exhaustion, 0);
        assert!(core.conditions.is_empty());
        assert!(
            core.status_msg.starts_with("Conditions not saved:"),
            "{}",
            core.status_msg
        );
    }

    #[test]
    fn a_long_rest_takes_a_level_off_what_the_server_says() {
        let id = Uuid::new_v4();
        let (url, _sent) = routed_server(vec![
            long_rest_route(id),
            conditions_route(
                "GET",
                id,
                200,
                r#"{"conditions":["Exhaustion"],"exhaustion":1}"#,
            ),
        ]);
        let (mut core, _rt) = core_for(url);
        core.active_character = Some(active(id));
        core.conditions = vec!["Exhaustion".into()];
        core.conditions_on_server = true;
        core.exhaustion = 2;
        core.exhaustion_on_server = true;
        core.long_rest();
        assert_eq!(core.exhaustion, 1);
        assert_eq!(core.conditions, ["Exhaustion"]);
        assert!(
            core.status_msg.ends_with("Exhaustion now 1."),
            "{}",
            core.status_msg
        );
    }

    #[test]
    fn a_long_rest_lowers_the_level_and_saves_it_when_the_server_does_not_keep_it() {
        let id = Uuid::new_v4();
        let (url, sent) = routed_server(vec![
            long_rest_route(id),
            conditions_route("PUT", id, 200, r#"{"conditions":["Exhaustion"]}"#),
        ]);
        let (mut core, _rt) = core_for(url);
        core.active_character = Some(active(id));
        core.conditions = vec!["Exhaustion".into()];
        core.conditions_on_server = true;
        core.exhaustion = 2;
        core.long_rest();

        let (_, body) = sent
            .try_iter()
            .find(|(request, _)| request.starts_with("PUT"))
            .expect("a PUT was sent");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            json!({"conditions": ["Exhaustion"], "exhaustion": 1})
        );
        assert_eq!(core.exhaustion, 1);
        assert!(!core.exhaustion_on_server);
    }

    #[test]
    fn a_long_rest_on_an_older_server_lowers_the_level_here() {
        let id = Uuid::new_v4();
        let (url, sent) = routed_server(vec![long_rest_route(id)]);
        let (mut core, _rt) = core_for(url);
        core.active_character = Some(active(id));
        core.conditions = vec!["Exhaustion".into()];
        core.exhaustion = 2;
        core.long_rest();
        assert_eq!(core.exhaustion, 1);
        assert!(core.status_msg.ends_with("Exhaustion now 1."));
        assert!(
            sent.try_iter()
                .all(|(request, _)| !request.starts_with("PUT"))
        );
    }
}
