//! A camera that turns around a point on the board.

use std::f32::consts::{FRAC_PI_4, TAU};

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;

use crate::Stage;
use crate::board::SQUARE;
use crate::table::Table;

pub fn plugin(app: &mut App) {
    app.init_resource::<Orbit>()
        .add_systems(Startup, spawn)
        .add_systems(OnEnter(Stage::Table), start_in_the_middle)
        .add_systems(
            Update,
            (steer, follow).chain().run_if(in_state(Stage::Table)),
        );
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub focus: Vec3,
    /// Around the board.
    pub yaw: f32,
    /// Down from the horizon.
    pub pitch: f32,
    pub distance: f32,
}

#[derive(Resource)]
pub struct Orbit {
    /// Where the camera should be. It gets there smoothly.
    pub want: View,
    now: View,
    pub shake: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        let view = View {
            focus: Vec3::ZERO,
            yaw: 0.45,
            pitch: 0.88,
            distance: 32.0,
        };
        Self {
            want: view,
            now: View {
                distance: 48.0,
                ..view
            },
            shake: 0.0,
        }
    }
}

impl Orbit {
    /// Shows a place without turning.
    pub fn look_at(&mut self, place: Vec3) {
        self.want.focus = place;
    }
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: 0.7,
            ..default()
        }),
        AmbientLight {
            color: Color::srgb(0.60, 0.68, 1.0),
            brightness: 230.0,
            ..default()
        },
    ));
}

fn start_in_the_middle(table: Res<Table>, mut orbit: ResMut<Orbit>) {
    let map = &table.battle().map;
    let middle = Vec3::new(map.width as f32 - 1.0, 0.0, map.height as f32 - 1.0) * SQUARE / 2.0;
    orbit.want.focus = middle;
    orbit.now.focus = middle;
}

fn steer(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    table: Res<Table>,
    mut orbit: ResMut<Orbit>,
) {
    let map = &table.battle().map;
    let edge = Vec3::new(map.width as f32, 0.0, map.height as f32) * SQUARE;
    let want = &mut orbit.want;
    if buttons.any_pressed([MouseButton::Right, MouseButton::Middle]) {
        want.yaw -= motion.delta.x * 0.006;
        want.pitch += motion.delta.y * 0.005;
    }
    if keys.just_pressed(KeyCode::KeyQ) {
        want.yaw -= FRAC_PI_4;
    }
    if keys.just_pressed(KeyCode::KeyE) {
        want.yaw += FRAC_PI_4;
    }
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    want.distance *= 0.9_f32.powf(lines);

    let axis = |plus: [KeyCode; 2], minus: [KeyCode; 2]| {
        f32::from(u8::from(keys.any_pressed(plus))) - f32::from(u8::from(keys.any_pressed(minus)))
    };
    let right = axis(
        [KeyCode::KeyD, KeyCode::ArrowRight],
        [KeyCode::KeyA, KeyCode::ArrowLeft],
    );
    let back = axis(
        [KeyCode::KeyS, KeyCode::ArrowDown],
        [KeyCode::KeyW, KeyCode::ArrowUp],
    );
    let push = Quat::from_rotation_y(want.yaw) * Vec3::new(right, 0.0, back);
    want.focus += push.normalize_or_zero() * want.distance * 0.8 * time.delta_secs();

    want.pitch = want.pitch.clamp(0.3, 1.45);
    want.distance = want.distance.clamp(7.0, 60.0);
    want.focus = want.focus.clamp(Vec3::ZERO, edge.with_y(6.0));
}

fn follow(
    mut orbit: ResMut<Orbit>,
    time: Res<Time>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
) {
    let dt = time.delta_secs();
    let want = orbit.want;
    let now = &mut orbit.now;
    now.focus.smooth_nudge(&want.focus, 4.0, dt);
    now.yaw.smooth_nudge(&want.yaw, 7.0, dt);
    now.pitch.smooth_nudge(&want.pitch, 7.0, dt);
    now.distance.smooth_nudge(&want.distance, 5.0, dt);
    let now = *now;
    let turn = Quat::from_euler(EulerRot::YXZ, now.yaw % TAU, -now.pitch, 0.0);
    let shake = orbit.shake;
    orbit.shake = (shake - dt * 1.6).max(0.0);
    let t = time.elapsed_secs() * 47.0;
    let jolt = Vec3::new(t.sin(), (t * 1.3).cos(), (t * 0.7).sin()) * shake * shake * 0.35;
    // A little above the middle, where the interface leaves room.
    let focus = now.focus + Vec3::Y;
    camera.translation = focus + turn * Vec3::Z * now.distance + jolt;
    camera.rotation = turn;
}
