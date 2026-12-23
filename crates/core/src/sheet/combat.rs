//! What changes during play: rests, death saves, hit dice, spell slots, limited
//! uses, conditions and coins.

use crate::Core;
use crate::models::UpdateCharacterRequest;
use crate::sheet::actions_view::FeatureRow;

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

impl Core {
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
            if let Ok(updated) = rt.block_on(self.client.update_character(id, &req)) {
                self.active_character = Some(updated);
                self.status_msg = if new_val {
                    "Inspiration gained!".into()
                } else {
                    "Inspiration spent.".into()
                };
            }
        }
    }

    /// Mark one more successful death save; past the third, none.
    pub fn cycle_death_save_successes(&mut self) {
        if self.death_saves_success < 3 {
            self.death_saves_success += 1;
        } else {
            self.death_saves_success = 0;
        }
        self.persist_death_saves();
        self.status_msg = format!("Death successes: {}", self.death_saves_success);
    }

    /// Mark one more failed death save; past the third, none.
    pub fn cycle_death_save_failures(&mut self) {
        if self.death_saves_fail < 3 {
            self.death_saves_fail += 1;
        } else {
            self.death_saves_fail = 0;
        }
        self.persist_death_saves();
        self.status_msg = format!("Death fails: {}", self.death_saves_fail);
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
        self.hit_dice_used[idx] = used as u8;
        self.status_msg = format!("Hit dice left: {}/{total} d{size}", total - used);
        self.persist_hit_dice(size, used);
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
        if uses.on_server {
            self.change_server_uses(&uses.counter, new_val);
            self.status_msg = format!("{}: {}/{}", feature.name, new_val, uses.max);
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
        self.change_local_uses(&uses, delta);
        self.status_msg = format!("{}: {}/{}", uses.counter, new_val, uses.max);
        if let Some(pool) = refilled {
            self.change_local_uses(&pool.uses, pool.regain);
            let left = (pool.uses.current + pool.regain).min(pool.uses.max);
            self.status_msg = format!("{}: {} {left}/{}", feature.name, pool.label, pool.uses.max);
        }
    }

    fn change_server_uses(&mut self, counter: &str, new_val: i32) {
        let Some(char_id) = self.active_character.as_ref().map(|c| c.id) else {
            return;
        };
        let Some(item) = self
            .char_actions
            .as_mut()
            .and_then(|a| a.limited_use.iter_mut().find(|a| a.name == counter))
        else {
            return;
        };
        item.current_uses = Some(new_val);
        let resource_name = item.name.clone();
        let client = self.client.clone();
        self.rt.spawn(async move {
            let _ = client
                .patch_resource_uses(char_id, &resource_name, new_val)
                .await;
        });
    }

    fn persist_death_saves(&mut self) {
        let id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
        let rt = self.rt.clone();
        let s = self.death_saves_success as i32;
        let f = self.death_saves_fail as i32;
        if let Ok(updated) = rt.block_on(self.client.patch_death_saves(id, s, f)) {
            self.active_character = Some(updated);
        }
    }

    fn persist_hit_dice(&mut self, size: i32, expended: i32) {
        let id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
        let rt = self.rt.clone();
        if let Err(e) = rt.block_on(self.client.patch_hit_dice(id, size, expended)) {
            self.status_msg = format!("Hit dice not saved: {e}");
        }
    }

    pub fn long_rest(&mut self) {
        let id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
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
            }
            Err(e) => self.status_msg = format!("Long rest failed: {e}"),
        }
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

    fn persist_spell_slot(&mut self, slot_idx: usize) {
        let id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
        let rt = self.rt.clone();
        let level = (slot_idx + 1) as i32;
        let expended = self.spell_slots_used[slot_idx] as i32;
        match rt.block_on(self.client.patch_spell_slot(id, level, expended)) {
            Ok(_) => {}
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
            self.spell_slots_used[slot_idx] += 1;
            self.persist_spell_slot(slot_idx);
        } else {
            self.change_pact_slots(slot_idx, 1);
        }
    }

    /// Recover a slot of level `slot_idx` + 1.
    pub fn recover_spell_slot(&mut self, slot_idx: usize) {
        let max = self.spell_slots_max_for_slot(slot_idx);

        if max > 0 && self.spell_slots_used[slot_idx] > 0 {
            self.spell_slots_used[slot_idx] -= 1;
            self.persist_spell_slot(slot_idx);
        } else {
            self.change_pact_slots(slot_idx, -1);
        }
    }

    /// Concentrate on a spell, or stop when it is the one already.
    pub fn toggle_concentration(&mut self, sid: i32) {
        if self.concentrating_on == Some(sid) {
            self.concentrating_on = None;
            self.status_msg = "Concentration dropped.".to_string();
        } else {
            self.concentrating_on = Some(sid);
            let name = self.spell_name(sid);
            self.status_msg = format!("Concentrating on {name}.");
        }
    }

    /// Add a condition, or remove it when the character has it.
    pub fn toggle_condition(&mut self, cond: &str) {
        let cond = cond.to_string();
        if let Some(pos) = self.conditions.iter().position(|c| c == &cond) {
            self.conditions.remove(pos);
            self.status_msg = format!("Removed: {cond}");
        } else {
            self.conditions.push(cond.clone());
            self.status_msg = format!("Added: {cond}");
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
        if let Some(ref mut ch) = self.active_character {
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
            let character = ch.clone();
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
