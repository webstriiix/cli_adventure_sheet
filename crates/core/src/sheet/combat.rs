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

    /// Lose hit points, temporary ones first. Returns whether it was saved.
    pub fn take_damage(&mut self, amount: i32) -> bool {
        let Some(character) = &self.active_character else {
            return false;
        };
        let amount = amount.max(0);
        let absorbed = amount.min(character.temp_hp.max(0));
        let request = UpdateCharacterRequest {
            temp_hp: Some(character.temp_hp - absorbed),
            current_hp: Some((character.current_hp - (amount - absorbed)).max(0)),
            ..UpdateCharacterRequest::from_character(character)
        };
        self.save_hit_points(&request, format!("Took {amount} damage"))
    }

    /// Regain hit points up to the maximum, which also ends death saves.
    /// Returns whether it was saved.
    pub fn heal(&mut self, amount: i32) -> bool {
        let Some(character) = &self.active_character else {
            return false;
        };
        let hp = character
            .current_hp
            .saturating_add(amount.max(0))
            .min(character.max_hp);
        let healed = hp - character.current_hp;
        if healed <= 0 {
            self.status_msg = "HP is already full.".into();
            return false;
        }
        let request = UpdateCharacterRequest {
            current_hp: Some(hp),
            death_saves_successes: Some(0),
            death_saves_failures: Some(0),
            ..UpdateCharacterRequest::from_character(character)
        };
        self.save_hit_points(&request, format!("Healed {healed}"))
    }

    /// Gain temporary hit points. They do not add up: the higher amount stays.
    /// Returns whether it was saved.
    pub fn gain_temp_hp(&mut self, amount: i32) -> bool {
        let Some(character) = &self.active_character else {
            return false;
        };
        if amount <= character.temp_hp {
            self.status_msg = format!("Kept the {} temporary HP you have.", character.temp_hp);
            return false;
        }
        let request = UpdateCharacterRequest {
            temp_hp: Some(amount),
            ..UpdateCharacterRequest::from_character(character)
        };
        self.save_hit_points(&request, format!("Gained {amount} temporary HP"))
    }

    fn save_hit_points(&mut self, request: &UpdateCharacterRequest, done: String) -> bool {
        let Some(id) = self.active_character.as_ref().map(|c| c.id) else {
            return false;
        };
        if self.refuse_while_sheet_refreshes() {
            return false;
        }
        let rt = self.rt.clone();
        match rt.block_on(self.client.update_character(id, request)) {
            Ok(updated) => {
                self.status_msg = format!("{done}: {}/{} HP.", updated.current_hp, updated.max_hp);
                self.death_saves_success = updated.death_saves_successes.clamp(0, 3) as u8;
                self.death_saves_fail = updated.death_saves_failures.clamp(0, 3) as u8;
                self.active_character = Some(updated);
                true
            }
            Err(e) => {
                self.status_msg = format!("HP not saved: {e}");
                false
            }
        }
    }

    /// Mark one more successful death save; past the third, none.
    pub fn cycle_death_save_successes(&mut self) {
        self.mark_death_saves(true, (self.death_saves_success + 1) % 4);
    }

    /// Mark one more failed death save; past the third, none.
    pub fn cycle_death_save_failures(&mut self) {
        self.mark_death_saves(false, (self.death_saves_fail + 1) % 4);
    }

    /// Set how many death saves succeeded, or failed, up to three.
    pub fn mark_death_saves(&mut self, success: bool, marks: u8) {
        let before = (self.death_saves_success, self.death_saves_fail);
        let marks = marks.min(3);
        if success {
            self.death_saves_success = marks;
            self.status_msg = format!("Death successes: {marks}");
        } else {
            self.death_saves_fail = marks;
            self.status_msg = format!("Death fails: {marks}");
        }
        if !self.persist_death_saves() {
            (self.death_saves_success, self.death_saves_fail) = before;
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
        if uses.on_server {
            self.status_msg = format!("{}: {}/{}", feature.name, new_val, uses.max);
            self.change_server_uses(&uses.counter, new_val);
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
        let request = self
            .client
            .patch_resource_uses(char_id, &item.name, new_val);
        match self.rt.block_on(request) {
            Ok(_) => item.current_uses = Some(new_val),
            Err(e) => self.status_msg = format!("{counter} not saved: {e}"),
        }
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

    /// Spend (+1) or recover (-1) a Pact Magic slot, if `slot_idx` + 1 is the
    /// level they have.
    pub fn change_pact_slots(&mut self, slot_idx: usize, delta: i32) {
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
    use std::io::{BufRead, BufReader, Read, Write};

    use crate::Core;
    use crate::client::ApiClient;
    use crate::models::character::Character;

    /// A character on a server that stores what it is sent and sends it back.
    fn core(current_hp: i32, temp_hp: i32) -> (tokio::runtime::Runtime, Core) {
        crate::test_env::ensure();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let character = Character {
            max_hp: 20,
            current_hp,
            temp_hp,
            death_saves_failures: 2,
            ..Default::default()
        };
        let mut stored = serde_json::to_value(&character).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = BufReader::new(stream.unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    stream.read_line(&mut line).unwrap();
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                }
                let mut body = vec![0; length];
                stream.read_exact(&mut body).unwrap();
                let sent: serde_json::Value = serde_json::from_slice(&body).unwrap();
                for (key, value) in sent.as_object().unwrap() {
                    let key = match key.as_str() {
                        "successes" | "failures" => &format!("death_saves_{key}"),
                        _ => key,
                    };
                    stored[key] = value.clone();
                }
                let body = stored.to_string();
                write!(
                    stream.get_mut(),
                    "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });

        let rt = tokio::runtime::Runtime::new().unwrap();
        let client = ApiClient::for_server(format!("http://{address}/api/v1"));
        let mut core = Core::new(client, rt.handle().clone());
        core.active_character = Some(character);
        core.death_saves_fail = 2;
        (rt, core)
    }

    fn hit_points(core: &Core) -> (i32, i32) {
        let character = core.active_character.as_ref().unwrap();
        (character.current_hp, character.temp_hp)
    }

    #[test]
    fn damage_takes_temporary_hit_points_first() {
        let (_rt, mut core) = core(15, 5);
        assert!(core.take_damage(3), "{}", core.status_msg);
        assert_eq!(hit_points(&core), (15, 2));
        assert!(core.take_damage(6));
        assert_eq!(hit_points(&core), (11, 0));
        assert!(core.take_damage(100));
        assert_eq!(hit_points(&core), (0, 0));
        assert_eq!(core.death_saves_fail, 2);
    }

    #[test]
    fn healing_stops_at_the_maximum_and_ends_death_saves() {
        let (_rt, mut core) = core(0, 0);
        assert!(core.heal(7), "{}", core.status_msg);
        assert_eq!(hit_points(&core), (7, 0));
        assert_eq!(core.death_saves_fail, 0);
        assert!(core.heal(i32::MAX));
        assert_eq!(hit_points(&core), (20, 0));
        assert!(!core.heal(1));
    }

    #[test]
    fn death_saves_can_be_marked_by_hand() {
        let (_rt, mut core) = core(0, 0);
        let saved = |core: &Core| {
            let character = core.active_character.as_ref().unwrap();
            let saved = (
                character.death_saves_successes,
                character.death_saves_failures,
            );
            let shown = (core.death_saves_success, core.death_saves_fail);
            assert_eq!((shown.0.into(), shown.1.into()), saved);
            shown
        };
        core.mark_death_saves(true, 3);
        assert_eq!(saved(&core), (3, 2), "{}", core.status_msg);
        core.mark_death_saves(false, 1);
        assert_eq!(saved(&core), (3, 1));
        core.mark_death_saves(false, 9);
        assert_eq!(saved(&core), (3, 3));
        core.cycle_death_save_successes();
        assert_eq!(saved(&core), (0, 3));
        core.cycle_death_save_successes();
        assert_eq!(saved(&core), (1, 3));
    }

    #[test]
    fn temporary_hit_points_do_not_add_up() {
        let (_rt, mut core) = core(10, 4);
        assert!(!core.gain_temp_hp(3));
        assert_eq!(hit_points(&core), (10, 4));
        assert!(core.gain_temp_hp(9), "{}", core.status_msg);
        assert_eq!(hit_points(&core), (10, 9));
    }

    #[test]
    fn hit_points_stay_when_the_server_is_gone() {
        let (_rt, mut core) = core(10, 0);
        core.client = ApiClient::for_server("http://127.0.0.1:9/api/v1".into());
        assert!(!core.take_damage(4));
        assert_eq!(hit_points(&core), (10, 0));
        assert!(core.status_msg.starts_with("HP not saved"));
    }
}
