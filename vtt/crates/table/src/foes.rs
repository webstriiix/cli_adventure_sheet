use crate::{Battle, Command, Kind, Square, Target, Unit};

/// What a simple player does next with the creature whose turn it is: attack if it
/// can, else walk to where it can, else come closer.
pub fn plan(battle: &Battle) -> Command {
    let Some(me) = battle.active() else {
        return Command::EndTurn;
    };
    let enemies: Vec<_> = battle
        .units
        .iter()
        .filter(|u| u.is_up() && u.sheet.side != me.sheet.side)
        .collect();
    if !battle.turn.acted {
        if let Some(burst) = best_burst(battle, me) {
            return burst;
        }
        if let Some((_, attack)) = best_attack(battle, me, me.at, &enemies) {
            return attack;
        }
    }
    let steps = battle.steps();
    if !battle.turn.acted {
        // The best attack after a walk, and the shortest walk to it.
        let spot = steps
            .squares()
            .filter_map(|s| {
                let (score, _) = best_attack(battle, me, s, &enemies)?;
                Some((-score, steps.feet(s)?, s))
            })
            .min();
        if let Some((_, _, at)) = spot {
            return Command::Walk(at);
        }
        if let Some(closer) = closer(battle, me, &enemies) {
            return Command::Walk(closer);
        }
    }
    Command::EndTurn
}

/// An explosion that catches the most enemies, at least two, and no friend.
fn best_burst(battle: &Battle, me: &Unit) -> Option<Command> {
    let mut best = None;
    let mut most = 1;
    for (index, ability) in me.sheet.abilities.iter().enumerate() {
        let Kind::Burst { radius, .. } = ability.kind else {
            continue;
        };
        if ability.uses == Some(0) {
            continue;
        }
        for at in battle.map.squares() {
            if battle.may_aim(me.at, at, ability).is_err() {
                continue;
            }
            let caught = battle.caught(at, radius);
            let friend = caught
                .iter()
                .filter_map(|id| battle.unit(*id))
                .any(|unit| unit.sheet.side == me.sheet.side);
            if !friend && caught.len() > most {
                most = caught.len();
                best = Some(Command::Use {
                    ability: index,
                    target: Target::Square(at),
                });
            }
        }
    }
    best
}

/// The attack with the most expected damage in thousandths, from a square.
fn best_attack(
    battle: &Battle,
    me: &Unit,
    from: Square,
    enemies: &[&Unit],
) -> Option<(i32, Command)> {
    let there = Unit {
        at: from,
        ..me.clone()
    };
    let mut best: Option<(i32, Command)> = None;
    for (index, ability) in me.sheet.abilities.iter().enumerate() {
        if ability.uses == Some(0) || matches!(ability.kind, Kind::Burst { .. }) {
            continue;
        }
        let dice = ability.damage;
        let average = dice.count as i32 * (dice.sides as i32 + 1) * 500 + dice.plus * 1000;
        for enemy in enemies {
            if battle.may_aim(from, enemy.at, ability).is_err() {
                continue;
            }
            let chance = battle.chance(&there, ability, enemy).unwrap_or(0) as i32;
            // Rather finish someone off.
            let score = average * chance / 100 + (100 - enemy.hp.min(100));
            if best.as_ref().is_none_or(|(old, _)| score > *old) {
                let target = Target::Unit(enemy.id);
                best = Some((
                    score,
                    Command::Use {
                        ability: index,
                        target,
                    },
                ));
            }
        }
    }
    best
}

/// The square within reach this turn that is nearest to an enemy by foot.
fn closer(battle: &Battle, me: &Unit, enemies: &[&Unit]) -> Option<Square> {
    let far = battle.steps_within(u32::MAX - 100);
    let steps = battle.steps();
    let goal = far
        .squares()
        .filter(|s| {
            enemies
                .iter()
                .any(|e| battle.map.within_arms(*s, e.at) && s.feet_to(e.at) <= 5)
        })
        .min_by_key(|s| (far.feet(*s), *s))?;
    if battle.unit_at(goal).is_some_and(|u| u.id != me.id) {
        return None;
    }
    far.path(goal)?
        .into_iter()
        .rev()
        .find(|s| steps.feet(*s).is_some())
}
