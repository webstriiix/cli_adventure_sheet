//! Light and particles: torches, missiles, hits and explosions.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::Stage;
use crate::quality::Quality;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, prepare).add_systems(
        Update,
        (light_torches, ignite, fly, flicker).run_if(in_state(Stage::Table)),
    );
}

/// The flame of a torch.
#[derive(Component)]
pub struct Flame;

/// The light of a torch, which does not shrink with its wall.
#[derive(Component)]
pub struct TorchLight {
    number: usize,
}

const TORCH: f32 = 260_000.0;

#[derive(Resource)]
struct Kit {
    ball: Handle<Mesh>,
    chip: Handle<Mesh>,
    fire: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    arcane: Handle<StandardMaterial>,
    steel: Handle<StandardMaterial>,
    blood: Handle<StandardMaterial>,
}

fn prepare(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut glow = |r: f32, g: f32, b: f32| {
        materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(r, g, b),
            ..default()
        })
    };
    let (fire, dark, arcane, blood) = (
        glow(14.0, 4.6, 0.9),
        glow(5.0, 1.2, 12.0),
        glow(2.2, 5.5, 14.0),
        glow(5.0, 0.9, 0.5),
    );
    commands.insert_resource(Kit {
        ball: meshes.add(Sphere::new(1.0).mesh().uv(20, 12)),
        chip: meshes.add(Cuboid::from_length(1.0)),
        fire,
        dark,
        arcane,
        steel: materials.add(StandardMaterial {
            base_color: Color::srgb(0.6, 0.62, 0.68),
            ..default()
        }),
        blood,
    });
}

/// Something short-lived to show. It turns into its pieces in the next frame.
#[derive(Component)]
pub enum Spark {
    Missile {
        name: String,
        from: Vec3,
        to: Vec3,
        time: f32,
    },
    Hit(Vec3),
    Gather(Vec3),
    Blast {
        at: Vec3,
        radius: f32,
    },
}

impl Spark {
    pub fn missile(name: &str, from: Vec3, to: Vec3, time: f32) -> Self {
        Self::Missile {
            name: name.into(),
            from,
            to,
            time: time.max(0.05),
        }
    }

    pub fn hit(at: Vec3) -> Self {
        Self::Hit(at)
    }

    /// Magic that gathers before a spell.
    pub fn gather(at: Vec3) -> Self {
        Self::Gather(at)
    }

    pub fn blast(at: Vec3, radius: f32) -> Self {
        Self::Blast { at, radius }
    }
}

/// A piece that moves, changes size and goes out.
#[derive(Component)]
struct Piece {
    age: f32,
    life: f32,
    speed: Vec3,
    gravity: f32,
    /// Size at the start and at the end.
    size: (f32, f32),
    /// Longer than wide, along its way.
    long: f32,
    light: f32,
}

/// Directions spread evenly over a ball.
fn directions(count: usize) -> impl Iterator<Item = Vec3> {
    (0..count).map(move |i| {
        let y = 1.0 - 2.0 * (i as f32 + 0.5) / count as f32;
        let around = i as f32 * 2.399_963;
        let wide = (1.0 - y * y).sqrt();
        Vec3::new(around.cos() * wide, y, around.sin() * wide)
    })
}

fn ignite(
    mut commands: Commands,
    sparks: Query<(Entity, &Spark), Added<Spark>>,
    kit: Res<Kit>,
    quality: Res<Quality>,
) {
    let many = |count: usize| if quality.high { count } else { count / 4 };
    for (entity, spark) in &sparks {
        let mut piece =
            |mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>, at: Vec3, piece: Piece| {
                let light = piece.light;
                let mut entity = commands.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::from_translation(at).with_scale(Vec3::splat(piece.size.0)),
                    NotShadowCaster,
                    piece,
                ));
                if light > 0.0 {
                    entity.insert(PointLight {
                        color: Color::srgb(0.75, 0.80, 1.0),
                        intensity: light,
                        range: 16.0,
                        ..default()
                    });
                }
            };
        let still = |life, size, light| Piece {
            age: 0.0,
            life,
            speed: Vec3::ZERO,
            gravity: 0.0,
            size,
            long: 1.0,
            light,
        };
        match spark {
            Spark::Missile {
                name,
                from,
                to,
                time,
            } => {
                let speed = (*to - *from) / *time;
                let (mesh, material, size, long, light) = match name.as_str() {
                    "Fire Bolt" => (&kit.ball, &kit.fire, 0.24, 1.8, 400_000.0),
                    "Dark Bolt" => (&kit.ball, &kit.dark, 0.24, 1.5, 300_000.0),
                    _ => (&kit.chip, &kit.steel, 0.07, 12.0, 0.0),
                };
                piece(
                    mesh,
                    material,
                    *from,
                    Piece {
                        speed,
                        long,
                        ..still(*time, (size, size), light)
                    },
                );
                if light > 0.0 {
                    for i in 1..=many(10) {
                        let late = i as f32 * 0.016;
                        let at = *from - speed * late;
                        let small = size * (1.0 - i as f32 * 0.08);
                        piece(
                            &kit.ball,
                            material,
                            at,
                            Piece {
                                speed,
                                ..still(*time, (small, small * 0.6), 0.0)
                            },
                        );
                    }
                }
            }
            Spark::Hit(at) => {
                for way in directions(many(18)) {
                    piece(
                        &kit.chip,
                        &kit.blood,
                        *at,
                        Piece {
                            speed: way * 4.0 + Vec3::Y * 2.0,
                            gravity: 12.0,
                            ..still(0.5, (0.09, 0.0), 0.0)
                        },
                    );
                }
            }
            Spark::Gather(at) => {
                piece(
                    &kit.ball,
                    &kit.arcane,
                    *at,
                    still(1.3, (0.02, 0.32), 500_000.0),
                );
                for way in directions(many(28)) {
                    piece(
                        &kit.chip,
                        &kit.arcane,
                        *at + way * 2.2,
                        Piece {
                            speed: -way * 1.75,
                            ..still(1.25, (0.10, 0.03), 0.0)
                        },
                    );
                }
            }
            Spark::Blast { at, radius } => {
                piece(
                    &kit.ball,
                    &kit.arcane,
                    *at,
                    still(0.28, (0.3, radius * 0.55), 6_000_000.0),
                );
                for way in directions(many(150)) {
                    let way = way.with_y(way.y.abs() * 0.7);
                    piece(
                        &kit.chip,
                        &kit.arcane,
                        *at + way * 0.5,
                        Piece {
                            speed: way * *radius * 1.9,
                            gravity: 5.0,
                            ..still(0.75, (0.17, 0.0), 0.0)
                        },
                    );
                }
            }
        }
        commands.entity(entity).despawn();
    }
}

fn fly(
    mut commands: Commands,
    mut pieces: Query<(Entity, &mut Piece, &mut Transform, Option<&mut PointLight>)>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();
    for (entity, mut piece, mut transform, light) in &mut pieces {
        piece.age += dt;
        if piece.age >= piece.life {
            commands.entity(entity).despawn();
            continue;
        }
        let gone = piece.age / piece.life;
        let fall = piece.gravity * dt;
        piece.speed.y -= fall;
        transform.translation += piece.speed * dt;
        let size = piece.size.0 + (piece.size.1 - piece.size.0) * gone;
        transform.scale = Vec3::new(size, size, size * piece.long);
        if piece.long > 1.0 {
            transform.look_to(piece.speed, Vec3::Y);
        }
        if let Some(mut light) = light {
            light.intensity = piece.light * (1.0 - gone * gone);
        }
    }
}

/// Puts a light and a glowing flame where a torch is.
#[allow(clippy::type_complexity)]
fn light_torches(
    mut commands: Commands,
    flames: Query<(Entity, &GlobalTransform), (With<Flame>, Without<Mesh3d>)>,
    kit: Res<Kit>,
    lights: Query<(), With<TorchLight>>,
) {
    let mut number = lights.iter().count();
    for (flame, at) in &flames {
        // Not placed yet in its first frame.
        if at.translation() == Vec3::ZERO {
            continue;
        }
        commands.entity(flame).insert((
            Mesh3d(kit.ball.clone()),
            MeshMaterial3d(kit.fire.clone()),
            NotShadowCaster,
        ));
        commands.spawn((
            TorchLight { number },
            PointLight {
                color: Color::srgb(1.0, 0.62, 0.30),
                intensity: TORCH,
                range: 15.0,
                ..default()
            },
            Transform::from_translation(at.translation() + Vec3::Y * 0.3),
        ));
        number += 1;
    }
}

fn flicker(
    mut lights: Query<(&TorchLight, &mut PointLight, &mut Visibility)>,
    mut flames: Query<&mut Transform, With<Flame>>,
    quality: Res<Quality>,
    time: Res<Time>,
) {
    let t = time.elapsed_secs();
    let wave = |n: f32| (t * 9.0 + n * 1.7).sin() * 0.5 + (t * 14.3 + n * 4.1).sin() * 0.5;
    for (torch, mut light, mut visibility) in &mut lights {
        light.intensity = TORCH * (1.0 + 0.13 * wave(torch.number as f32));
        // Every other one is enough on a slow computer.
        let on = quality.high || torch.number.is_multiple_of(2);
        visibility.set_if_neq(if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (n, mut flame) in flames.iter_mut().enumerate() {
        let tall = 1.0 + 0.2 * wave(n as f32);
        flame.scale = Vec3::new(0.12, 0.2 * tall, 0.12);
    }
}
