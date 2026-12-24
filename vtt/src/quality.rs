//! How much the app draws. Everything still works with fewer effects.

use bevy::camera::Hdr;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;

use crate::Options;

#[derive(Resource)]
pub struct Quality {
    pub high: bool,
}

pub fn plugin(app: &mut App) {
    app.insert_resource(Quality { high: true })
        .insert_resource(DirectionalLightShadowMap { size: 2048 })
        .add_systems(Startup, moon)
        .add_systems(
            Update,
            (switch, apply.run_if(resource_changed::<Quality>)).chain(),
        );
}

fn moon(mut commands: Commands, options: Res<Options>, mut quality: ResMut<Quality>) {
    quality.high = !options.low;
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(0.70, 0.80, 1.0),
            illuminance: 2_600.0,
            shadow_maps_enabled: quality.high,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 2,
            first_cascade_far_bound: 28.0,
            maximum_distance: 80.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(0.7, 2.0, 0.9).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn switch(keys: Res<ButtonInput<KeyCode>>, mut quality: ResMut<Quality>) {
    if keys.just_pressed(KeyCode::KeyL) {
        quality.high = !quality.high;
    }
}

fn apply(
    mut commands: Commands,
    quality: Res<Quality>,
    camera: Single<Entity, With<Camera3d>>,
    mut suns: Query<&mut DirectionalLight>,
) {
    for mut sun in &mut suns {
        sun.shadow_maps_enabled = quality.high;
    }
    let mut camera = commands.entity(*camera);
    camera.insert((Hdr, Tonemapping::AcesFitted));
    if quality.high {
        camera.insert((
            Msaa::Sample4,
            Bloom {
                intensity: 0.18,
                ..Bloom::NATURAL
            },
        ));
    } else {
        camera.insert(Msaa::Off).remove::<Bloom>();
    }
}
