use serde::{Deserialize, Serialize};

use crate::map::FEET;
use crate::{Ability, Kind, Map, Refusal, Side, Sight, Square, Steps, Unit, UnitId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// The GM places creatures.
    Setup,
    Fight,
    Won(Side),
}

/// What the creature whose turn it is has done so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    /// In feet.
    pub walked: u32,
    pub acted: bool,
    pub dashed: bool,
    pub disengaged: bool,
}

/// Everything that everyone at the table can see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battle {
    pub map: Map,
    pub units: Vec<Unit>,
    pub phase: Phase,
    pub round: u32,
    /// Initiative order, with what each creature rolled.
    pub order: Vec<(UnitId, i32)>,
    pub turn: Turn,
    pub(crate) current: usize,
}

/// Something that happened, with every roll in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    Placed(Unit),
    /// Put somewhere else by the GM.
    Put {
        unit: UnitId,
        at: Square,
    },
    Removed(UnitId),
    Started {
        order: Vec<(UnitId, i32)>,
    },
    TurnBegan {
        unit: UnitId,
        round: u32,
    },
    Walked {
        unit: UnitId,
        path: Vec<Square>,
    },
    Dashed(UnitId),
    Disengaged(UnitId),
    Attacked {
        by: UnitId,
        ability: usize,
        target: UnitId,
        /// The die that counts.
        roll: i32,
        /// The other die with advantage or disadvantage.
        dropped: Option<i32>,
        total: i32,
        /// With cover.
        ac: i32,
        hit: bool,
        critical: bool,
        /// An attack because the target walked away, outside the attacker's turn.
        opportunity: bool,
    },
    Burst {
        by: UnitId,
        ability: usize,
        at: Square,
    },
    Saved {
        unit: UnitId,
        roll: i32,
        total: i32,
        dc: i32,
        success: bool,
    },
    Hurt {
        unit: UnitId,
        damage: i32,
        hp: i32,
    },
    Fell(UnitId),
    Won(Side),
}

impl Battle {
    pub fn new(map: Map) -> Self {
        Self {
            map,
            units: vec![],
            phase: Phase::Setup,
            round: 0,
            order: vec![],
            turn: Turn::default(),
            current: 0,
        }
    }

    pub fn unit(&self, id: UnitId) -> Option<&Unit> {
        self.units.iter().find(|u| u.id == id)
    }

    /// Who stands on a square.
    pub fn unit_at(&self, at: Square) -> Option<&Unit> {
        self.units.iter().find(|u| u.is_up() && u.at == at)
    }

    /// Whose turn it is, during a fight.
    pub fn active(&self) -> Option<&Unit> {
        (self.phase == Phase::Fight)
            .then(|| self.unit(self.order.get(self.current)?.0))
            .flatten()
    }

    /// The feet that the active creature can still walk.
    pub fn feet_left(&self) -> u32 {
        let Some(unit) = self.active() else { return 0 };
        let speed = unit.sheet.speed * if self.turn.dashed { 2 } else { 1 };
        speed.saturating_sub(self.turn.walked)
    }

    /// Where the active creature can still walk. Friends let it through.
    pub fn steps(&self) -> Steps {
        self.steps_within(self.feet_left())
    }

    pub(crate) fn steps_within(&self, feet: u32) -> Steps {
        let Some(unit) = self.active() else {
            return Steps::default();
        };
        self.map.steps(
            unit.at,
            feet,
            |s| {
                self.unit_at(s)
                    .is_none_or(|u| u.sheet.side == unit.sheet.side)
            },
            |s| self.unit_at(s).is_none(),
        )
    }

    /// Whether an ability can be aimed from one square at another.
    pub fn may_aim(&self, from: Square, at: Square, ability: &Ability) -> Result<(), Refusal> {
        let no = |reason: &str| Err(Refusal(reason.into()));
        if from.feet_to(at) > ability.range() {
            return no("Out of range");
        }
        if self.map.sight(from, at) == Sight::Blocked {
            return no("No line of sight");
        }
        if matches!(ability.kind, Kind::Melee { .. }) && !self.map.within_arms(from, at) {
            return no("Out of reach");
        }
        Ok(())
    }

    /// Whether an attack has disadvantage: shooting next to an enemy.
    pub fn hampered(&self, by: &Unit, ability: &Ability) -> bool {
        matches!(ability.kind, Kind::Ranged { .. })
            && self.units.iter().any(|u| {
                u.is_up()
                    && u.sheet.side != by.sheet.side
                    && u.at.feet_to(by.at) <= FEET
                    && self.map.within_arms(u.at, by.at)
            })
    }

    /// Everyone within some feet of a square whom an explosion there reaches.
    pub fn caught(&self, at: Square, radius: u32) -> Vec<UnitId> {
        let units = self.units.iter().filter(|u| u.is_up());
        units
            .filter(|u| u.at.feet_to(at) <= radius && self.map.sight(at, u.at) != Sight::Blocked)
            .map(|u| u.id)
            .collect()
    }

    /// Chance to hit in percent, for display before an attack.
    pub fn chance(&self, by: &Unit, ability: &Ability, target: &Unit) -> Option<u32> {
        let (Kind::Melee { to_hit, .. } | Kind::Ranged { to_hit, .. }) = ability.kind else {
            return None;
        };
        let cover = self.map.sight(by.at, target.at) == Sight::Cover;
        let ac = target.sheet.ac + if cover { 2 } else { 0 };
        let chance = (21 - (ac - to_hit)).clamp(1, 19) as f32 / 20.0;
        let chance = if self.hampered(by, ability) {
            chance * chance
        } else {
            chance
        };
        Some((chance * 100.0).round() as u32)
    }

    /// Takes in what happened. The only way a battle changes.
    pub fn take_in(&mut self, event: &Event) {
        match event {
            Event::Placed(unit) => self.units.push(unit.clone()),
            Event::Put { unit, at } => self.change(*unit, |u| u.at = *at),
            Event::Removed(unit) => self.units.retain(|u| u.id != *unit),
            Event::Started { order } => {
                self.order = order.clone();
                self.phase = Phase::Fight;
            }
            Event::TurnBegan { unit, round } => {
                self.round = *round;
                self.turn = Turn::default();
                self.current = self.order.iter().position(|(u, _)| u == unit).unwrap_or(0);
                self.change(*unit, |u| u.reacted = false);
            }
            Event::Walked { unit, path } => {
                self.turn.walked += path.len() as u32 * FEET;
                if let Some(end) = path.last() {
                    self.change(*unit, |u| u.at = *end);
                }
            }
            Event::Dashed(_) => {
                self.turn.acted = true;
                self.turn.dashed = true;
            }
            Event::Disengaged(_) => {
                self.turn.acted = true;
                self.turn.disengaged = true;
            }
            Event::Attacked {
                by,
                ability,
                opportunity,
                ..
            } => {
                if *opportunity {
                    self.change(*by, |u| u.reacted = true);
                } else {
                    self.spend(*by, *ability);
                }
            }
            Event::Burst { by, ability, .. } => self.spend(*by, *ability),
            Event::Hurt { unit, hp, .. } => self.change(*unit, |u| u.hp = *hp),
            Event::Won(side) => self.phase = Phase::Won(*side),
            Event::Saved { .. } | Event::Fell(_) => {}
        }
    }

    fn spend(&mut self, by: UnitId, ability: usize) {
        self.turn.acted = true;
        self.change(by, |u| {
            if let Some(uses) = u
                .sheet
                .abilities
                .get_mut(ability)
                .and_then(|a| a.uses.as_mut())
            {
                *uses = uses.saturating_sub(1);
            }
        });
    }

    fn change(&mut self, id: UnitId, change: impl FnOnce(&mut Unit)) {
        if let Some(unit) = self.units.iter_mut().find(|u| u.id == id) {
            change(unit);
        }
    }
}
