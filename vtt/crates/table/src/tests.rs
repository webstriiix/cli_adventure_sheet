use super::*;

const MAP: &str = "\
name Test
thing b barrel low
thing p pillar high
ground
##########
#........#
#........#
#....1344#
#....1344#
##########
things
##########
#@..b...!#
#...p....#
#........#
#........#
##########
";

fn s(x: i32, y: i32) -> Square {
    Square::new(x, y)
}

fn sheet(side: Side) -> Sheet {
    let sword = Ability {
        name: "Sword".into(),
        kind: Kind::Melee {
            reach: 5,
            to_hit: 5,
        },
        damage: Dice::new(1, 8, 3),
        uses: None,
    };
    let bow = Ability {
        name: "Bow".into(),
        kind: Kind::Ranged {
            range: 60,
            to_hit: 5,
        },
        damage: Dice::new(1, 6, 3),
        uses: None,
    };
    let blast = Ability {
        name: "Blast".into(),
        kind: Kind::Burst {
            range: 60,
            radius: 5,
            save: Save::Constitution,
            dc: 12,
        },
        damage: Dice::new(3, 8, 0),
        uses: Some(1),
    };
    Sheet {
        name: "Someone".into(),
        look: "Knight".into(),
        side,
        max_hp: 20,
        ac: 13,
        speed: 30,
        initiative: if side == Side::Party { 30 } else { 0 },
        dexterity_save: 0,
        constitution_save: 0,
        abilities: vec![sword, bow, blast],
    }
}

/// A fight in which the party goes first.
fn fight(party: &[Square], foes: &[Square]) -> Host {
    let mut host = Host::new(Battle::new(Map::parse(MAP).unwrap()), 7);
    for at in party {
        host.run(Command::Place {
            sheet: sheet(Side::Party),
            at: *at,
        })
        .unwrap();
    }
    for at in foes {
        host.run(Command::Place {
            sheet: sheet(Side::Foes),
            at: *at,
        })
        .unwrap();
    }
    host.run(Command::Start).unwrap();
    host
}

#[test]
fn reads_a_map() {
    let map = Map::parse(MAP).unwrap();
    assert_eq!((map.name.as_str(), map.width, map.height), ("Test", 10, 6));
    assert_eq!(map.floor(s(7, 3)), Some(4));
    assert_eq!(map.floor(s(0, 0)), None);
    assert_eq!(map.floor(s(-1, 40)), None);
    assert_eq!(map.party_start, [s(1, 1)]);
    assert_eq!(map.foes_start, [s(8, 1)]);
    assert!(!map.is_open(s(4, 1)));
}

#[test]
fn says_which_line_of_a_map_is_wrong() {
    let error = Map::parse(&MAP.replace("#...p....#", "#...q....#")).unwrap_err();
    assert_eq!(error.line, 14);
    assert!(Map::parse(&MAP.replace("#@..b...!#", "#@..b..!#")).is_err());
    assert!(Map::parse("name Nothing").is_err());
}

#[test]
fn the_raised_floor_is_reached_over_the_stairs_only() {
    let map = Map::parse(MAP).unwrap();
    assert!(!map.joined(s(7, 2), s(7, 3)), "a ledge");
    assert!(map.joined(s(4, 3), s(5, 3)));
    assert!(map.joined(s(5, 3), s(6, 3)));
    assert!(map.joined(s(6, 3), s(7, 3)));
    let steps = map.steps(s(7, 2), 100, |_| true, |_| true);
    let path = steps.path(s(7, 3)).unwrap();
    assert!(
        path.contains(&s(5, 3)) || path.contains(&s(5, 4)),
        "{path:?}"
    );
}

#[test]
fn no_diagonal_past_a_corner() {
    let map = Map::parse(MAP).unwrap();
    assert!(!map.joined(s(3, 2), s(4, 3)));
    assert!(map.joined(s(1, 1), s(2, 2)));
}

#[test]
fn sight_is_stopped_by_pillars_and_hampered_by_barrels() {
    let map = Map::parse(MAP).unwrap();
    assert_eq!(map.sight(s(1, 2), s(8, 2)), Sight::Blocked);
    assert_eq!(map.sight(s(3, 1), s(5, 1)), Sight::Cover);
    assert_eq!(map.sight(s(1, 3), s(4, 3)), Sight::Clear);
}

#[test]
fn walking_uses_up_feet() {
    let mut host = fight(&[s(1, 1)], &[s(8, 1)]);
    host.run(Command::Walk(s(3, 3))).unwrap();
    assert_eq!(host.battle().feet_left(), 20);
    let before = host.battle().clone();
    assert!(host.run(Command::Walk(s(8, 2))).is_err());
    assert_eq!(*host.battle(), before, "a refusal changes nothing");
    host.run(Command::Dash).unwrap();
    assert_eq!(host.battle().feet_left(), 50);
    assert!(host.run(Command::Dash).is_err(), "one action a turn");
}

#[test]
fn friends_can_be_passed_but_not_stood_on() {
    let host = fight(&[s(1, 1), s(2, 1)], &[s(8, 1)]);
    let steps = host.battle().steps();
    let other = host.battle().units.iter().find(|u| {
        u.sheet.side == Side::Party && Some(u.id) != host.battle().active().map(|a| a.id)
    });
    assert_eq!(steps.feet(other.unwrap().at), None);
    assert!(steps.path(other.unwrap().at).is_none());
    assert!(steps.feet(s(3, 1)).is_some());
}

#[test]
fn walking_away_provokes_an_attack_unless_disengaged() {
    let attacks = |events: &[Event]| {
        events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    Event::Attacked {
                        opportunity: true,
                        ..
                    }
                )
            })
            .count()
    };
    let mut host = fight(&[s(2, 2)], &[s(3, 2)]);
    let along = host.run(Command::Walk(s(2, 3))).unwrap();
    assert_eq!(attacks(&along), 0, "still in reach");
    let away = host.run(Command::Walk(s(1, 1))).unwrap();
    assert_eq!(attacks(&away), 1);

    let mut host = fight(&[s(2, 2)], &[s(3, 2)]);
    host.run(Command::Disengage).unwrap();
    assert_eq!(attacks(&host.run(Command::Walk(s(1, 4))).unwrap()), 0);
}

#[test]
fn an_opportunity_attack_can_stop_the_walk() {
    // Any seed under which the attack is deadly.
    let stopped = (0..200).any(|seed| {
        let mut host = Host::new(Battle::new(Map::parse(MAP).unwrap()), seed);
        let mut weak = sheet(Side::Party);
        weak.max_hp = 1;
        host.run(Command::Place {
            sheet: weak,
            at: s(2, 2),
        })
        .unwrap();
        host.run(Command::Place {
            sheet: sheet(Side::Party),
            at: s(1, 4),
        })
        .unwrap();
        host.run(Command::Place {
            sheet: sheet(Side::Foes),
            at: s(3, 2),
        })
        .unwrap();
        host.run(Command::Start).unwrap();
        while host.battle().active().unwrap().sheet.max_hp != 1 {
            host.run(Command::EndTurn).unwrap();
        }
        host.run(Command::Walk(s(1, 1))).unwrap();
        let weak = &host.battle().units[0];
        let next = host.battle().active().unwrap();
        if !weak.is_up() {
            assert_eq!(weak.at, s(2, 2));
            assert_ne!(next.id, weak.id, "the turn goes on to someone else");
        }
        !weak.is_up()
    });
    assert!(stopped);
}

#[test]
fn shooting_next_to_an_enemy_has_disadvantage() {
    let mut host = fight(&[s(2, 2)], &[s(3, 2)]);
    let target = Target::Unit(host.battle().unit_at(s(3, 2)).unwrap().id);
    let events = host.run(Command::Use { ability: 1, target }).unwrap();
    let Event::Attacked {
        roll,
        dropped: Some(dropped),
        ..
    } = events[0]
    else {
        panic!("{events:?}");
    };
    assert!(roll <= dropped);
}

#[test]
fn reach_and_sight_limit_attacks() {
    let mut host = fight(&[s(1, 2)], &[s(8, 2)]);
    let target = Target::Unit(host.battle().unit_at(s(8, 2)).unwrap().id);
    assert!(host.run(Command::Use { ability: 0, target }).is_err());
    let behind_pillar = host.run(Command::Use { ability: 1, target });
    assert_eq!(behind_pillar, Err(Refusal("No line of sight".into())));
}

#[test]
fn a_burst_hits_everyone_near_and_is_used_up() {
    let mut host = fight(&[s(1, 4), s(3, 3)], &[s(2, 2), s(3, 2)]);
    while host.battle().active().unwrap().at != s(1, 4) {
        host.run(Command::EndTurn).unwrap();
    }
    let events = host
        .run(Command::Use {
            ability: 2,
            target: Target::Square(s(3, 2)),
        })
        .unwrap();
    let saves = events
        .iter()
        .filter(|e| matches!(e, Event::Saved { .. }))
        .count();
    assert_eq!(saves, 3, "two foes and a friend: {events:?}");
    assert_eq!(
        host.battle().active().unwrap().sheet.abilities[2].uses,
        Some(0)
    );
}

/// Plays whole fights and checks what must always hold.
#[test]
fn a_copy_that_gets_only_the_events_stays_the_same() {
    for seed in 0..40 {
        let battle = Battle::new(Map::parse(MAP).unwrap());
        let mut copy = battle.clone();
        let mut host = Host::new(battle, seed);
        let mut commands = vec![];
        for (side, at) in [
            (Side::Party, s(1, 1)),
            (Side::Party, s(1, 3)),
            (Side::Foes, s(8, 1)),
            (Side::Foes, s(8, 4)),
        ] {
            commands.push(Command::Place {
                sheet: sheet(side),
                at,
            });
        }
        commands.push(Command::Start);
        let mut steps = 0;
        while !matches!(host.battle().phase, Phase::Won(_)) {
            let command = if commands.is_empty() {
                plan(host.battle())
            } else {
                commands.remove(0)
            };
            for event in host
                .run(command.clone())
                .unwrap_or_else(|e| panic!("{command:?}: {e}"))
            {
                // As it would come over the network.
                let sent = serde_json::to_string(&event).unwrap();
                copy.take_in(&serde_json::from_str(&sent).unwrap());
            }
            assert_eq!(copy, *host.battle());
            let up: Vec<_> = copy.units.iter().filter(|u| u.is_up()).collect();
            for unit in &up {
                assert!(copy.map.is_open(unit.at));
                assert_eq!(up.iter().filter(|u| u.at == unit.at).count(), 1);
            }
            steps += 1;
            assert!(steps < 2000, "the fight does not end");
        }
    }
}

#[test]
fn the_maps_in_the_repository_can_be_played() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/maps");
    let mut count = 0;
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        let map = Map::parse(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let start = map.party_start[0];
        let steps = map.steps(start, 10_000, |_| true, |_| true);
        for at in map.squares().filter(|s| map.is_open(*s) && *s != start) {
            assert!(
                steps.feet(at).is_some(),
                "{}: no way to {at:?}",
                path.display()
            );
        }
        count += 1;
    }
    assert!(count > 0);
}
