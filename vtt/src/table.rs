//! The fight, between what people do and what is shown.

use std::collections::VecDeque;

use adventure_table::{Battle, Command, Event, Host, Map, Phase, Side, Target, Unit, UnitId};
use bevy::prelude::*;

use crate::{Options, roster};

const CRYPT: &str = include_str!("../assets/maps/crypt.map");

#[derive(Resource)]
pub struct Table {
    /// Here on the same computer. With players on other devices, commands go to
    /// their host instead, and `coming` fills with what it sends back.
    host: Host,
    /// Events that are not shown yet. The battle itself is already past them.
    pub coming: VecDeque<Event>,
    /// Why the last command was refused.
    pub refusal: Option<String>,
    pub log: Vec<String>,
    /// Whether the app plays the foes.
    pub plays_foes: bool,
}

impl Table {
    pub fn open(options: &Options) -> Result<Self, String> {
        let text = match &options.map {
            Some(file) => std::fs::read_to_string(file)
                .map_err(|error| format!("Cannot read {}: {error}", file.display()))?,
            None => CRYPT.into(),
        };
        let map = Map::parse(&text).map_err(|error| format!("The map has an error in {error}"))?;
        let seed = options.seed.unwrap_or_else(|| {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            now.map_or(1, |time| time.as_nanos() as u64)
        });
        let (party, foes) = (map.party_start.clone(), map.foes_start.clone());
        let mut table = Self {
            host: Host::new(Battle::new(map), seed),
            coming: VecDeque::new(),
            refusal: None,
            log: vec![],
            plays_foes: true,
        };
        // Something to play with at once; the GM can change it.
        let sheets = roster::party().into_iter().zip(party);
        for (sheet, at) in sheets.chain(roster::first_foes().into_iter().zip(foes)) {
            table.run(Command::Place { sheet, at });
        }
        Ok(table)
    }

    pub fn battle(&self) -> &Battle {
        self.host.battle()
    }

    /// Whether everything that happened has been shown.
    pub fn is_calm(&self) -> bool {
        self.coming.is_empty()
    }

    pub fn run(&mut self, command: Command) -> bool {
        match self.host.run(command) {
            Ok(events) => {
                self.refusal = None;
                for event in &events {
                    self.note(event);
                }
                self.coming.extend(events);
                true
            }
            Err(refusal) => {
                self.refusal = Some(refusal.0);
                false
            }
        }
    }

    pub fn name(&self, id: UnitId) -> &str {
        self.battle().unit(id).map_or("Someone", |u| &u.sheet.name)
    }

    /// Whether an event has a line in the log.
    pub fn is_noted(event: &Event) -> bool {
        !matches!(
            event,
            Event::Placed(_)
                | Event::Put { .. }
                | Event::Removed(_)
                | Event::TurnBegan { .. }
                | Event::Walked { .. }
        )
    }

    fn note(&mut self, event: &Event) {
        if !Self::is_noted(event) {
            return;
        }
        let line = match event {
            Event::Started { .. } => "The fight begins.".into(),
            Event::Attacked {
                by,
                ability,
                target,
                total,
                ac,
                hit,
                critical,
                opportunity,
                ..
            } => {
                let ability = self
                    .battle()
                    .unit(*by)
                    .and_then(|u| u.sheet.abilities.get(*ability))
                    .map_or("Attack", |a| &a.name);
                format!(
                    "{}{} on {}: {total} vs AC {ac}, {}",
                    if *opportunity {
                        "Opportunity attack! "
                    } else {
                        ""
                    },
                    format_args!("{}, {ability}", self.name(*by)),
                    self.name(*target),
                    match (critical, hit) {
                        (true, _) => "critical hit",
                        (_, true) => "hit",
                        _ => "miss",
                    }
                )
            }
            Event::Burst { by, ability, .. } => {
                let ability = self
                    .battle()
                    .unit(*by)
                    .and_then(|u| u.sheet.abilities.get(*ability))
                    .map_or("something", |a| &a.name);
                format!("{} casts {ability}", self.name(*by))
            }
            Event::Saved {
                unit,
                total,
                dc,
                success,
                ..
            } => format!(
                "{} {} the save: {total} vs DC {dc}",
                self.name(*unit),
                if *success { "makes" } else { "fails" }
            ),
            Event::Hurt { unit, damage, .. } => {
                format!("{} takes {damage} damage", self.name(*unit))
            }
            Event::Fell(unit) => format!("{} falls", self.name(*unit)),
            Event::Dashed(unit) => format!("{} dashes", self.name(*unit)),
            Event::Disengaged(unit) => format!("{} disengages", self.name(*unit)),
            Event::Won(Side::Party) => "The party wins!".into(),
            Event::Won(Side::Foes) => "The party has fallen.".into(),
            _ => return,
        };
        self.log.push(line);
    }
}

/// What a click on the board does.
#[derive(Resource, Debug, Clone, PartialEq, Eq, Default)]
pub enum Tool {
    /// Walk, or attack who stands there.
    #[default]
    Walk,
    /// Use this ability of the active creature.
    Aim(usize),
    /// While setting up: put another one of these there.
    Place(usize),
    /// While setting up: put this creature there.
    Carry(UnitId),
}

/// The square under the pointer.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pointed(pub Option<adventure_table::Square>);

/// The ability that a click on an enemy uses while walking: the first that works.
pub fn default_attack(battle: &Battle, enemy: &Unit) -> Option<Command> {
    let me = battle.active()?;
    if battle.turn.acted || battle.phase != Phase::Fight {
        return None;
    }
    let ability = me.sheet.abilities.iter().position(|a| {
        a.uses != Some(0)
            && battle.chance(me, a, enemy).is_some()
            && battle.may_aim(me.at, enemy.at, a).is_ok()
    })?;
    Some(Command::Use {
        ability,
        target: Target::Unit(enemy.id),
    })
}
