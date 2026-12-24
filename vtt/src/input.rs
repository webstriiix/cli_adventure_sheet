//! The pointer and the keys.

use adventure_table::{Command, Phase, Target};
use bevy::picking::hover::HoverMap;
use bevy::prelude::*;

use crate::Stage;
use crate::board;
use crate::film::Filming;
use crate::roster;
use crate::table::{Pointed, Table, Tool, default_attack};

pub fn plugin(app: &mut App) {
    app.init_resource::<Tool>()
        .init_resource::<Pointed>()
        .add_systems(
            Update,
            (point, (click, press))
                .chain()
                .run_if(in_state(Stage::Table).and_then(not(resource_exists::<Filming>))),
        );
}

fn point(
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform)>,
    hovered: Res<HoverMap>,
    interface: Query<(), With<Node>>,
    table: Res<Table>,
    mut pointed: ResMut<Pointed>,
) {
    let over_interface = hovered
        .values()
        .flat_map(|hits| hits.keys())
        .any(|entity| interface.contains(*entity));
    let (camera, place) = *camera;
    let at = window
        .cursor_position()
        .filter(|_| !over_interface)
        .and_then(|cursor| camera.viewport_to_world(place, cursor).ok())
        .and_then(|ray| board::hit(&table.battle().map, ray));
    pointed.set_if_neq(Pointed(at));
}

/// Does what a click on a square means with the chosen tool.
fn click(
    buttons: Res<ButtonInput<MouseButton>>,
    pointed: Res<Pointed>,
    mut table: ResMut<Table>,
    mut tool: ResMut<Tool>,
) {
    if !buttons.just_pressed(MouseButton::Left) || !table.is_calm() {
        return;
    }
    let Some(at) = pointed.0 else { return };
    let battle = table.battle();
    let who = battle.unit_at(at);
    let command = match (battle.phase, tool.as_ref()) {
        (Phase::Won(_), _) => return,
        (Phase::Setup, Tool::Place(index)) => Command::Place {
            sheet: roster::everyone()[*index].clone(),
            at,
        },
        (Phase::Setup, Tool::Carry(unit)) if who.is_none() => Command::Put { unit: *unit, at },
        (Phase::Setup, _) => {
            *tool = who.map_or(Tool::Walk, |unit| Tool::Carry(unit.id));
            return;
        }
        (Phase::Fight, Tool::Aim(ability)) => {
            let target = who.map_or(Target::Square(at), |unit| Target::Unit(unit.id));
            Command::Use {
                ability: *ability,
                target,
            }
        }
        (Phase::Fight, _) => {
            let attack = who
                .filter(|u| {
                    battle
                        .active()
                        .is_some_and(|me| me.sheet.side != u.sheet.side)
                })
                .and_then(|unit| default_attack(battle, unit));
            attack.unwrap_or(Command::Walk(at))
        }
    };
    let placing = matches!(command, Command::Place { .. });
    // The same kind can be placed again and again.
    if table.run(command) && !placing {
        *tool = Tool::Walk;
    }
}

fn press(
    keys: Res<ButtonInput<KeyCode>>,
    mut table: ResMut<Table>,
    mut tool: ResMut<Tool>,
    mut orbit: ResMut<crate::camera::Orbit>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        *tool = Tool::Walk;
    }
    if keys.just_pressed(KeyCode::KeyF)
        && let Some(unit) = table.battle().active()
    {
        orbit.look_at(board::place(&table.battle().map, unit.at));
    }
    if keys.get_just_pressed().len() == 0 || !table.is_calm() {
        return;
    }
    if table.battle().phase == Phase::Setup {
        if keys.any_just_pressed([KeyCode::Delete, KeyCode::KeyX])
            && let Tool::Carry(unit) = *tool
        {
            table.run(Command::Remove(unit));
            *tool = Tool::Walk;
        }
        if keys.just_pressed(KeyCode::Enter) {
            table.run(Command::Start);
        }
        return;
    }
    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
    ];
    let count = table
        .battle()
        .active()
        .map_or(0, |unit| unit.sheet.abilities.len());
    for (index, key) in digits.into_iter().enumerate().take(count) {
        if keys.just_pressed(key) {
            *tool = if *tool == Tool::Aim(index) {
                Tool::Walk
            } else {
                Tool::Aim(index)
            };
        }
    }
    if keys.any_just_pressed([KeyCode::Enter, KeyCode::Space]) {
        table.run(Command::EndTurn);
    }
}
