//! What is drawn on the floor: where one can walk, the way there, and targets.

use std::collections::HashMap;

use adventure_table::{Kind, Map, Phase, Side, Square};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;

use crate::Stage;
use crate::board::{SQUARE, place, slope};
use crate::table::{Pointed, Table, Tool, default_attack};

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, prepare).add_systems(
        Update,
        (mark, breathe).chain().run_if(in_state(Stage::Table)),
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Mark {
    /// Can be walked to.
    Reach,
    /// On the way to the pointer.
    Path,
    End,
    Active,
    /// Can be attacked.
    Target,
    Blast,
    Pointer,
    /// Not possible there.
    Bad,
    Friend,
    Foe,
}

const MARKS: [Mark; 10] = [
    Mark::Reach,
    Mark::Path,
    Mark::End,
    Mark::Active,
    Mark::Target,
    Mark::Blast,
    Mark::Pointer,
    Mark::Bad,
    Mark::Friend,
    Mark::Foe,
];

#[derive(Component)]
struct Marked;

#[derive(Resource)]
struct Kit(HashMap<Mark, (Handle<Mesh>, Handle<StandardMaterial>)>);

fn prepare(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let half = SQUARE / 2.0;
    let tile = meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(half * 0.93)));
    let dot = meshes.add(
        Circle::new(0.22)
            .mesh()
            .resolution(24)
            .build()
            .rotated_by(flat()),
    );
    let mut ring = |inner: f32, outer: f32| {
        meshes.add(
            Annulus::new(inner, outer)
                .mesh()
                .resolution(48)
                .build()
                .rotated_by(flat()),
        )
    };
    let (thin, thick) = (ring(0.80, 0.88), ring(0.74, 0.92));
    let kit = MARKS.map(|mark| {
        let (mesh, r, g, b, a) = match mark {
            Mark::Reach => (&tile, 0.25, 0.62, 1.0, 0.17),
            Mark::Path => (&dot, 0.75, 0.92, 1.0, 0.95),
            Mark::End => (&thick, 0.75, 0.92, 1.0, 0.95),
            Mark::Active => (&thick, 1.0, 0.80, 0.30, 0.95),
            Mark::Target => (&thick, 1.0, 0.22, 0.15, 0.95),
            Mark::Blast => (&tile, 0.45, 0.55, 1.0, 0.42),
            Mark::Pointer => (&thin, 1.0, 1.0, 1.0, 0.55),
            Mark::Bad => (&thin, 1.0, 0.25, 0.2, 0.6),
            Mark::Friend => (&thin, 0.36, 0.68, 1.0, 0.55),
            Mark::Foe => (&thin, 1.0, 0.36, 0.30, 0.55),
        };
        let material = materials.add(StandardMaterial {
            base_color: Color::srgba(r, g, b, a),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            ..default()
        });
        (mark, (mesh.clone(), material))
    });
    commands.insert_resource(Kit(kit.into()));
}

fn flat() -> Quat {
    Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)
}

/// Which marks belong on the board now.
fn wanted(table: &Table, tool: &Tool, pointed: Option<Square>) -> Vec<(Mark, Square)> {
    let battle = table.battle();
    let mut marks = vec![];
    if !table.is_calm() {
        return marks;
    }
    if battle.phase == Phase::Setup {
        let sides = battle.units.iter().map(|u| match u.sheet.side {
            Side::Party => (Mark::Friend, u.at),
            Side::Foes => (Mark::Foe, u.at),
        });
        marks.extend(sides);
        if let Some(at) = pointed {
            let free = battle.map.is_open(at) && battle.unit_at(at).is_none();
            let places = matches!(tool, Tool::Place(_) | Tool::Carry(_));
            marks.push((
                if places && !free {
                    Mark::Bad
                } else {
                    Mark::Pointer
                },
                at,
            ));
        }
        return marks;
    }
    let Some(me) = battle.active() else {
        return marks;
    };
    for unit in battle.units.iter().filter(|u| u.is_up() && u.id != me.id) {
        let side = if unit.sheet.side == Side::Party {
            Mark::Friend
        } else {
            Mark::Foe
        };
        let aimed = match tool {
            Tool::Aim(index) => {
                !battle.turn.acted
                    && unit.sheet.side != me.sheet.side
                    && me.sheet.abilities.get(*index).is_some_and(|a| {
                        battle.chance(me, a, unit).is_some()
                            && battle.may_aim(me.at, unit.at, a).is_ok()
                    })
            }
            _ => unit.sheet.side != me.sheet.side && default_attack(battle, unit).is_some(),
        };
        marks.push((if aimed { Mark::Target } else { side }, unit.at));
    }
    marks.push((Mark::Active, me.at));

    if let Tool::Aim(index) = tool {
        let Some(ability) = me.sheet.abilities.get(*index) else {
            return marks;
        };
        let Some(at) = pointed else { return marks };
        match ability.kind {
            Kind::Burst { radius, .. } if battle.may_aim(me.at, at, ability).is_ok() => {
                let inside = battle.map.squares().filter(|s| {
                    battle.map.floor(*s).is_some()
                        && s.feet_to(at) <= radius
                        && battle.map.sight(at, *s) != adventure_table::Sight::Blocked
                });
                marks.extend(inside.map(|s| (Mark::Blast, s)));
            }
            Kind::Burst { .. } => marks.push((Mark::Bad, at)),
            _ => marks.push((Mark::Pointer, at)),
        }
        return marks;
    }
    let steps = battle.steps();
    marks.extend(steps.squares().map(|s| (Mark::Reach, s)));
    if let Some(at) = pointed {
        match steps.path(at) {
            Some(mut path) => {
                path.pop();
                marks.extend(path.into_iter().map(|s| (Mark::Path, s)));
                marks.push((Mark::End, at));
            }
            None if battle.unit_at(at).is_none() => marks.push((Mark::Bad, at)),
            None => {}
        }
    }
    marks
}

fn mark(
    mut commands: Commands,
    table: Res<Table>,
    tool: Res<Tool>,
    pointed: Res<Pointed>,
    kit: Res<Kit>,
    old: Query<Entity, With<Marked>>,
) {
    if !(table.is_changed() || tool.is_changed() || pointed.is_changed()) {
        return;
    }
    for mark in &old {
        commands.entity(mark).despawn();
    }
    for (mark, at) in wanted(&table, &tool, pointed.0) {
        let (mesh, material) = kit.0[&mark].clone();
        commands.spawn((
            Marked,
            mark_name(mark),
            Mesh3d(mesh),
            MeshMaterial3d(material),
            lie(&table.battle().map, at, mark),
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }
}

/// Only the one of the creature whose turn it is moves.
#[derive(Component)]
struct Breathes(bool);

fn mark_name(mark: Mark) -> Breathes {
    Breathes(matches!(mark, Mark::Active | Mark::Target))
}

fn lie(map: &Map, at: Square, mark: Mark) -> Transform {
    let lift = match mark {
        Mark::Reach | Mark::Blast => 0.05,
        _ => 0.08,
    };
    let slope = slope(map, at);
    // On stairs, over the edges of the steps.
    let lift = if slope == Vec2::ZERO {
        lift
    } else {
        lift + 0.22
    };
    let up = Vec3::new(-slope.x, 1.0, -slope.y).normalize();
    Transform::from_translation(place(map, at) + Vec3::Y * lift)
        .with_rotation(Quat::from_rotation_arc(Vec3::Y, up))
}

fn breathe(mut marks: Query<(&Breathes, &mut Transform)>, time: Res<Time>) {
    let size = 1.0 + 0.05 * (time.elapsed_secs() * 4.0).sin();
    for (breathes, mut transform) in &mut marks {
        if breathes.0 {
            transform.scale = Vec3::splat(size);
        }
    }
}
