//! The map: floor, walls and what stands around.

use adventure_table::{Map, Square};
use bevy::gltf::GltfAssetLabel;
use bevy::prelude::*;

use crate::Stage;
use crate::sparks::Flame;
use crate::table::Table;

/// Size of a square. The models are made for this.
pub const SQUARE: f32 = 2.0;
/// Four units of height are as high as a square is wide.
const RISE: f32 = SQUARE / 4.0;
/// The top of a floor tile.
const TILE: f32 = 0.05;

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(Stage::Table), build)
        .add_systems(Update, open_the_view.run_if(in_state(Stage::Table)));
}

/// The middle of a square, on the floor.
pub fn place(map: &Map, at: Square) -> Vec3 {
    let height = map.floor(at).unwrap_or(0) as f32 * RISE + TILE;
    Vec3::new(at.x as f32 * SQUARE, height, at.y as f32 * SQUARE)
}

fn square_at(place: Vec3) -> Square {
    Square::new(
        (place.x / SQUARE).round() as i32,
        (place.z / SQUARE).round() as i32,
    )
}

/// How the floor rises along x and z, for stairs.
pub fn slope(map: &Map, at: Square) -> Vec2 {
    let Some(here) = map.floor(at).filter(|height| height % 4 != 0) else {
        return Vec2::ZERO;
    };
    [(0, -1), (0, 1), (-1, 0), (1, 0)]
        .into_iter()
        .filter_map(|(x, y)| {
            let rise = map.floor(Square::new(at.x + x, at.y + y))? - here;
            (rise.abs() == 2).then(|| Vec2::new(x as f32, y as f32) * rise as f32 / 4.0)
        })
        .next()
        .unwrap_or(Vec2::ZERO)
}

/// The square that a ray hits first.
pub fn hit(map: &Map, ray: Ray3d) -> Option<Square> {
    (0..2400)
        .map(|i| ray.get_point(i as f32 * 0.05))
        .find_map(|point| {
            let at = square_at(point);
            let floor = map.floor(at)? as f32 * RISE + TILE;
            (point.y <= floor && point.y > floor - 1.0).then_some(at)
        })
}

/// A wall, which gives way when it stands between the camera and a floor.
#[derive(Component)]
struct Wall;

fn open_the_view(
    camera: Single<&Transform, (With<Camera3d>, Without<Wall>)>,
    mut walls: Query<(&mut Transform, Option<&Children>), With<Wall>>,
    mut hangings: Query<&mut Visibility>,
    table: Res<Table>,
    time: Res<Time>,
) {
    let ahead = camera.forward().with_y(0.0).normalize_or_zero();
    let map = &table.battle().map;
    for (mut transform, children) in &mut walls {
        // What a wall can cover from above is right behind it.
        let covers = (1..=6).any(|i| {
            let behind = transform.translation + ahead * i as f32 * 0.5;
            map.floor(square_at(behind)).is_some()
        });
        let height = if covers { 0.08 } else { 1.0 };
        if (transform.scale.y - height).abs() > 0.001 {
            transform
                .scale
                .y
                .smooth_nudge(&height, 9.0, time.delta_secs());
        }
        // A torch or banner cannot hang on what is left of a wall.
        let hangs = if transform.scale.y > 0.6 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        for hanging in children.into_iter().flatten() {
            if let Ok(mut visibility) = hangings.get_mut(*hanging) {
                visibility.set_if_neq(hangs);
            }
        }
    }
}

/// Picks one of several looks for a square, always the same one.
fn vary(at: Square) -> u32 {
    let mixed = (at.x as u32).wrapping_mul(0x9E37_79B1) ^ (at.y as u32).wrapping_mul(0x85EB_CA77);
    (mixed ^ (mixed >> 15)).wrapping_mul(0x2C1B_3C6D) >> 16
}

struct Pieces<'a> {
    assets: &'a AssetServer,
    material: Handle<StandardMaterial>,
}

impl Pieces<'_> {
    fn piece(&self, name: &str) -> (Mesh3d, MeshMaterial3d<StandardMaterial>) {
        let mesh = GltfAssetLabel::Primitive {
            mesh: 0,
            primitive: 0,
        };
        let mesh = self
            .assets
            .load(mesh.from_asset(format!("models/dungeon/{name}.glb")));
        // They all have the same material; one copy is faster to draw.
        (Mesh3d(mesh), MeshMaterial3d(self.material.clone()))
    }
}

fn build(mut commands: Commands, assets: Res<AssetServer>, table: Res<Table>) {
    let map = &table.battle().map;
    let pieces = Pieces {
        assets: &assets,
        material: assets.load("models/dungeon/wall.glb#Material0/std"),
    };
    for at in map.squares() {
        if let Some(height) = map.floor(at) {
            floor(&mut commands, &pieces, map, at, height);
        } else {
            corners(&mut commands, &pieces, map, at);
        }
        if let Some(thing) = map.thing(at) {
            // Turned a little, so that they do not stand in rank and file.
            let turn = match thing.look.as_str() {
                "chest_gold" | "pillar_decorated" => 0.0,
                _ => (vary(at) % 100) as f32 / 100.0 * 1.2 - 0.6,
            };
            let scene = GltfAssetLabel::Scene(0);
            commands.spawn((
                WorldAssetRoot(
                    assets.load(scene.from_asset(format!("models/dungeon/{}.glb", thing.look))),
                ),
                Transform::from_translation(place(map, at))
                    .with_rotation(Quat::from_rotation_y(turn)),
            ));
        }
    }
    for (x, y) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
        walls(&mut commands, &pieces, map, IVec2::new(x, y));
    }
}

fn floor(commands: &mut Commands, pieces: &Pieces, map: &Map, at: Square, height: i32) {
    let top = place(map, at).with_y(height as f32 * RISE);
    if height % 4 != 0 {
        // The stairs lie over two rows and two columns; the lowest right step has them.
        let slope = slope(map, at);
        let up = Square::new(
            at.x + slope.x.signum_or_zero(),
            at.y + slope.y.signum_or_zero(),
        );
        let side = Square::new(
            at.x + slope.y.abs().ceil() as i32,
            at.y + slope.x.abs().ceil() as i32,
        );
        if height % 4 == 1 && map.floor(up) == Some(height + 2) && map.floor(side) != Some(height) {
            let across = (place(map, at) - place(map, side)).normalize() * SQUARE / 2.0;
            let uphill = Vec3::new(slope.x, 0.0, slope.y).normalize_or_zero();
            commands.spawn((
                pieces.piece("stairs_narrow"),
                Transform::from_translation(
                    (top + across.with_y(0.0) + uphill * SQUARE * 1.5)
                        .with_y((height - 1) as f32 * RISE),
                )
                .looking_to(uphill, Vec3::Y)
                .with_scale(Vec3::new(1.0, 0.5, 1.0)),
            ));
        }
        return;
    }
    let look = match vary(at) % 16 {
        0 => "floor_tile_small_broken_A",
        1 => "floor_tile_small_broken_B",
        2 => "floor_tile_small_weeds_A",
        _ => "floor_tile_small",
    };
    let quarter = std::f32::consts::FRAC_PI_2 * (vary(at) / 16 % 4) as f32;
    commands.spawn((
        pieces.piece(look),
        Transform::from_translation(top).with_rotation(Quat::from_rotation_y(quarter)),
    ));
    for level in (0..height).step_by(4) {
        commands.spawn((
            pieces.piece("floor_foundation_allsides"),
            Transform::from_translation(top.with_y(level as f32 * RISE - 0.05)),
        ));
    }
}

trait Signum {
    fn signum_or_zero(self) -> i32;
}

impl Signum for f32 {
    fn signum_or_zero(self) -> i32 {
        if self == 0.0 { 0 } else { self.signum() as i32 }
    }
}

/// Where two walls meet, a pillar covers the joint.
fn corners(commands: &mut Commands, pieces: &Pieces, map: &Map, at: Square) {
    let floor = |x, y| map.floor(Square::new(at.x + x, at.y + y));
    for (x, y) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        let height = match (floor(x, 0), floor(0, y), floor(x, y)) {
            (None, None, Some(height)) => height,
            (Some(a), Some(b), _) => a.min(b),
            _ => continue,
        };
        let middle = Vec3::new(at.x as f32, 0.0, at.y as f32) * SQUARE;
        let inward = Vec3::new(x as f32, 0.0, y as f32);
        commands.spawn((
            pieces.piece("pillar"),
            Wall,
            Transform::from_translation(middle + inward * 0.5 + Vec3::Y * height as f32 * RISE),
        ));
    }
}

/// The walls on one side of all rooms. `out` points out of the room.
fn walls(commands: &mut Commands, pieces: &Pieces, map: &Map, out: IVec2) {
    let is_wall = |s: Square| {
        map.floor(s)
            .filter(|_| map.floor(Square::new(s.x + out.x, s.y + out.y)).is_none())
    };
    let along = IVec2::new(out.y.abs(), out.x.abs());
    let next = |s: Square, i: i32| Square::new(s.x + along.x * i, s.y + along.y * i);
    let inward = -Vec3::new(out.x as f32, 0.0, out.y as f32);
    let turn = Quat::from_rotation_arc(Vec3::Z, inward);
    // The rotation from Z to -Z has no single axis.
    let turn = if out.y == 1 {
        Quat::from_rotation_y(std::f32::consts::PI)
    } else {
        turn
    };

    for start in map.squares() {
        let Some(height) = is_wall(start) else {
            continue;
        };
        if is_wall(next(start, -1)) == Some(height) {
            continue;
        }
        let length = (0..)
            .take_while(|i| is_wall(next(start, *i)) == Some(height))
            .count() as i32;
        let spot = |i: f32| {
            let along = Vec3::new(along.x as f32, 0.0, along.y as f32);
            place(map, start).with_y(height as f32 * RISE) + along * i * SQUARE
                - inward * (SQUARE / 2.0 + 0.5)
        };
        let mut i = 0;
        while i < length {
            let wide = i + 1 < length;
            let at = spot(i as f32 + if wide { 0.5 } else { 0.0 });
            let number = i / 2;
            let look = match (wide, vary(next(start, i)) % 5) {
                (false, _) => "wall_half",
                (_, 0) => "wall_cracked",
                (_, 1) if number % 2 == 0 => "wall_archedwindow_gated",
                _ => "wall",
            };
            // Half a wall begins at its own zero.
            let shift = if wide {
                Vec3::ZERO
            } else {
                turn * Vec3::NEG_X * SQUARE / 2.0
            };
            let mut wall = commands.spawn((
                pieces.piece(look),
                Wall,
                Transform::from_translation(at + shift).with_rotation(turn),
            ));
            if wide && number % 2 == 1 {
                wall.with_child((
                    pieces.piece("torch_mounted"),
                    Transform::from_xyz(0.0, 2.3, 0.5),
                    children![(Flame, Transform::from_xyz(0.0, 0.75, 0.32))],
                ));
            } else if wide && look == "wall" {
                wall.with_child(pieces.piece("banner_patternA_red"));
            }
            i += if wide { 2 } else { 1 };
        }
    }
}
