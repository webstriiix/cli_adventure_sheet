use serde::{Deserialize, Serialize};

use crate::{Battle, Dice, Event, Kind, Phase, Save, Sheet, Side, Sight, Square, Unit, UnitId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Unit(UnitId),
    Square(Square),
}

/// What someone at the table wants to do. During a fight it is always about the
/// creature whose turn it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    Place { sheet: Sheet, at: Square },
    Put { unit: UnitId, at: Square },
    Remove(UnitId),
    Start,
    Walk(Square),
    Use { ability: usize, target: Target },
    Dash,
    Disengage,
    EndTurn,
}

/// Why something cannot be done, to show to whoever tried.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal(pub String);

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refusal {}

fn no<T>(reason: &str) -> Result<T, Refusal> {
    Err(Refusal(reason.into()))
}

/// The one copy of the battle that decides, with the dice.
#[derive(Debug)]
pub struct Host {
    battle: Battle,
    rng: u64,
    next_unit: u32,
    /// What the command being carried out has caused so far.
    events: Vec<Event>,
}

impl Host {
    /// The same seed rolls the same dice.
    pub fn new(battle: Battle, seed: u64) -> Self {
        let next_unit = battle.units.iter().map(|u| u.id.0 + 1).max().unwrap_or(0);
        Self {
            battle,
            rng: seed,
            next_unit,
            events: vec![],
        }
    }

    pub fn battle(&self) -> &Battle {
        &self.battle
    }

    /// Carries out a command and says what happened, or refuses and changes nothing.
    pub fn run(&mut self, command: Command) -> Result<Vec<Event>, Refusal> {
        match command {
            Command::Place { sheet, at } => {
                self.may_set_up(at)?;
                let id = UnitId(self.next_unit);
                self.next_unit += 1;
                let hp = sheet.max_hp;
                self.happen(Event::Placed(Unit {
                    id,
                    sheet,
                    at,
                    hp,
                    reacted: false,
                }));
            }
            Command::Put { unit, at } => {
                self.known(unit)?;
                self.may_set_up(at)?;
                self.happen(Event::Put { unit, at });
            }
            Command::Remove(unit) => {
                self.known(unit)?;
                if self.battle.phase != Phase::Setup {
                    return no("The fight has started");
                }
                self.happen(Event::Removed(unit));
            }
            Command::Start => self.start()?,
            Command::Walk(to) => self.walk(to)?,
            Command::Use { ability, target } => self.use_ability(ability, target)?,
            Command::Dash => {
                let unit = self.may_act()?.id;
                self.happen(Event::Dashed(unit));
            }
            Command::Disengage => {
                let unit = self.may_act()?.id;
                self.happen(Event::Disengaged(unit));
            }
            Command::EndTurn => {
                self.active()?;
                self.next_turn();
            }
        }
        Ok(std::mem::take(&mut self.events))
    }

    fn happen(&mut self, event: Event) {
        self.battle.take_in(&event);
        self.events.push(event);
    }

    fn known(&self, unit: UnitId) -> Result<&Unit, Refusal> {
        self.battle
            .unit(unit)
            .ok_or_else(|| Refusal("That creature is gone".into()))
    }

    fn active(&self) -> Result<&Unit, Refusal> {
        self.battle
            .active()
            .ok_or_else(|| Refusal("There is no fight".into()))
    }

    fn may_act(&self) -> Result<&Unit, Refusal> {
        let unit = self.active()?;
        if self.battle.turn.acted {
            return no("The action is already used");
        }
        Ok(unit)
    }

    fn may_set_up(&self, at: Square) -> Result<(), Refusal> {
        if self.battle.phase != Phase::Setup {
            return no("The fight has started");
        }
        if !self.battle.map.is_open(at) {
            return no("Nobody can stand there");
        }
        if self.battle.unit_at(at).is_some() {
            return no("Someone stands there");
        }
        Ok(())
    }

    fn start(&mut self) -> Result<(), Refusal> {
        if self.battle.phase != Phase::Setup {
            return no("The fight has started");
        }
        for side in [Side::Party, Side::Foes] {
            if !self.battle.units.iter().any(|u| u.sheet.side == side) {
                return no("Both sides need someone");
            }
        }
        let mut order = vec![];
        for i in 0..self.battle.units.len() {
            let (id, bonus) = (
                self.battle.units[i].id,
                self.battle.units[i].sheet.initiative,
            );
            order.push((id, self.roll(20) + bonus, bonus));
        }
        order.sort_by_key(|(id, total, bonus)| (-total, -bonus, *id));
        let order: Vec<_> = order
            .into_iter()
            .map(|(id, total, _)| (id, total))
            .collect();
        let first = order[0].0;
        self.happen(Event::Started { order });
        self.happen(Event::TurnBegan {
            unit: first,
            round: 1,
        });
        Ok(())
    }

    fn next_turn(&mut self) {
        let battle = &self.battle;
        let count = battle.order.len();
        let next = (1..=count).find_map(|i| {
            let at = battle.current + i;
            let unit = battle.unit(battle.order[at % count].0)?;
            unit.is_up()
                .then_some((unit.id, battle.round + u32::from(at >= count)))
        });
        if let Some((unit, round)) = next {
            self.happen(Event::TurnBegan { unit, round });
        }
    }

    fn walk(&mut self, to: Square) -> Result<(), Refusal> {
        let unit = self.active()?;
        let (id, side, start) = (unit.id, unit.sheet.side, unit.at);
        let Some(path) = self.battle.steps().path(to) else {
            return no("Too far to walk");
        };
        let mut leg = vec![];
        let mut at = start;
        for next in path {
            let attackers = if self.battle.turn.disengaged {
                vec![]
            } else {
                self.left_behind(side, at, next)
            };
            if !attackers.is_empty() {
                // The attack comes just before the step.
                if !leg.is_empty() {
                    self.happen(Event::Walked {
                        unit: id,
                        path: std::mem::take(&mut leg),
                    });
                }
                for (by, ability) in attackers {
                    self.attack(by, ability, id, true);
                    if self.battle.unit(id).is_none_or(|u| !u.is_up()) {
                        self.after_falls();
                        return Ok(());
                    }
                }
            }
            leg.push(next);
            at = next;
        }
        self.happen(Event::Walked {
            unit: id,
            path: leg,
        });
        Ok(())
    }

    /// Enemies whose reach a step leaves and who can still react.
    fn left_behind(&self, side: Side, from: Square, to: Square) -> Vec<(UnitId, usize)> {
        let others = self.battle.units.iter();
        others
            .filter(|u| u.is_up() && !u.reacted && u.sheet.side != side)
            .filter_map(|u| {
                let ability = u.sheet.abilities.iter().position(|a| {
                    let Kind::Melee { reach, .. } = a.kind else {
                        return false;
                    };
                    self.reaches(u.at, from, reach) && !self.reaches(u.at, to, reach)
                })?;
                Some((u.id, ability))
            })
            .collect()
    }

    fn reaches(&self, from: Square, to: Square, feet: u32) -> bool {
        from.feet_to(to) <= feet && self.battle.map.within_arms(from, to)
    }

    fn use_ability(&mut self, index: usize, target: Target) -> Result<(), Refusal> {
        let unit = self.may_act()?;
        let (by, from) = (unit.id, unit.at);
        let Some(ability) = unit.sheet.abilities.get(index).cloned() else {
            return no("There is no such ability");
        };
        if ability.uses == Some(0) {
            return no("No uses left");
        }
        let at = match target {
            Target::Square(at) => at,
            Target::Unit(id) => self.known(id)?.at,
        };
        self.battle.may_aim(from, at, &ability)?;
        if let Kind::Burst {
            radius, save, dc, ..
        } = ability.kind
        {
            self.happen(Event::Burst {
                by,
                ability: index,
                at,
            });
            self.burst(at, radius, save, dc, ability.damage);
        } else {
            let Target::Unit(target) = target else {
                return no("Choose a creature");
            };
            let target = self.known(target)?;
            if target.id == by || !target.is_up() {
                return no("Choose another creature");
            }
            let target = target.id;
            self.attack(by, index, target, false);
        }
        self.after_falls();
        Ok(())
    }

    fn attack(&mut self, by: UnitId, index: usize, target: UnitId, opportunity: bool) {
        let (Some(a), Some(t)) = (self.battle.unit(by), self.battle.unit(target)) else {
            return;
        };
        let ability = a.sheet.abilities[index].clone();
        let to_hit = match ability.kind {
            Kind::Melee { to_hit, .. } | Kind::Ranged { to_hit, .. } => to_hit,
            Kind::Burst { .. } => return,
        };
        let cover = self.battle.map.sight(a.at, t.at) == Sight::Cover;
        let ac = t.sheet.ac + if cover { 2 } else { 0 };
        let hampered = self.battle.hampered(a, &ability);
        let mut roll = self.roll(20);
        let mut dropped = None;
        if hampered {
            let other = self.roll(20);
            dropped = Some(roll.max(other));
            roll = roll.min(other);
        }
        let critical = roll == 20;
        let hit = critical || (roll != 1 && roll + to_hit >= ac);
        self.happen(Event::Attacked {
            by,
            ability: index,
            target,
            roll,
            dropped,
            total: roll + to_hit,
            ac,
            hit,
            critical,
            opportunity,
        });
        if hit {
            let mut dice = ability.damage;
            if critical {
                dice.count *= 2;
            }
            let damage = self.roll_all(dice);
            self.hurt(target, damage);
        }
    }

    fn burst(&mut self, at: Square, radius: u32, save: Save, dc: i32, damage: Dice) {
        let damage = self.roll_all(damage);
        for id in self.battle.caught(at, radius) {
            let Some(unit) = self.battle.unit(id) else {
                continue;
            };
            let mut bonus = unit.sheet.save(save);
            if save == Save::Dexterity && self.battle.map.sight(at, unit.at) == Sight::Cover {
                bonus += 2;
            }
            let roll = self.roll(20);
            let total = roll + bonus;
            let success = total >= dc;
            self.happen(Event::Saved {
                unit: id,
                roll,
                total,
                dc,
                success,
            });
            self.hurt(id, if success { damage / 2 } else { damage });
        }
    }

    fn hurt(&mut self, id: UnitId, damage: i32) {
        let Some(unit) = self.battle.unit(id) else {
            return;
        };
        let hp = (unit.hp - damage).max(0);
        self.happen(Event::Hurt {
            unit: id,
            damage,
            hp,
        });
        if hp == 0 {
            self.happen(Event::Fell(id));
        }
    }

    /// Ends the fight when one side is down, or the turn of a creature that fell.
    fn after_falls(&mut self) {
        let up = |side| {
            self.battle
                .units
                .iter()
                .any(|u| u.is_up() && u.sheet.side == side)
        };
        match (up(Side::Party), up(Side::Foes)) {
            (true, false) => self.happen(Event::Won(Side::Party)),
            (false, _) => self.happen(Event::Won(Side::Foes)),
            _ if self.battle.active().is_some_and(|u| !u.is_up()) => self.next_turn(),
            _ => {}
        }
    }

    fn roll_all(&mut self, dice: Dice) -> i32 {
        let sum: i32 = (0..dice.count).map(|_| self.roll(dice.sides)).sum();
        (sum + dice.plus).max(0)
    }

    fn roll(&mut self, sides: u32) -> i32 {
        // SplitMix64.
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z % u64::from(sides.max(1))) as i32 + 1
    }
}
