//! The tray the dice fall into, the table under it and their textures.
//!
//! Adapted from the arena of tinhorn (https://github.com/puradox/tinhorn), MIT or
//! Apache-2.0.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::Affine2;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use tinhorn_core::physics::{HX, HY, HZ};

/// sRGB, 0 to 255.
type Tone = [f32; 3];

const FELT: Tone = [24.0, 92.0, 70.0];
const WALL: Tone = [112.0, 64.0, 38.0];
const RAIL: Tone = [156.0, 98.0, 58.0];
const TABLE: Tone = [74.0, 46.0, 32.0];

const WALL_HEIGHT: f32 = 0.55;
const WALL_WIDTH: f32 = 0.30;
/// Below the lowest corner of a resting die, so nothing flickers.
const TABLE_DROP: f32 = 0.25;

/// Add the tray to the world.
pub fn spawn(world: &mut World) {
    let felt = material(world, felt_texture(), Vec2::ONE, 0.95);
    let wall = material(world, wood_texture(WALL), Vec2::new(3.0, 1.0), 0.6);
    let rail = material(world, wood_texture(RAIL), Vec2::new(4.0, 1.0), 0.4);
    let table = material(world, wood_texture(TABLE), Vec2::new(6.0, 10.0), 0.7);

    let mut cuboid = |material: &Handle<StandardMaterial>, size: Vec3, center: Vec3| {
        let mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Cuboid::from_size(size));
        world.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(center),
        ));
    };

    // The top of the felt is the floor of the physics.
    let bed = Vec3::new(HX * 2.0, 0.2, HZ * 2.0);
    cuboid(&felt, bed, Vec3::new(0.0, -HY - 0.1, 0.0));

    let long = Vec3::new((HX + WALL_WIDTH) * 2.0, WALL_HEIGHT, WALL_WIDTH);
    let short = Vec3::new(WALL_WIDTH, WALL_HEIGHT, HZ * 2.0);
    let (x, z) = (HX + WALL_WIDTH / 2.0, HZ + WALL_WIDTH / 2.0);
    for (size, x, z) in [
        (long, 0.0, -z),
        (long, 0.0, z),
        (short, -x, 0.0),
        (short, x, 0.0),
    ] {
        let y = -HY - TABLE_DROP + WALL_HEIGHT / 2.0;
        cuboid(&wall, size, Vec3::new(x, y, z));
        // A lighter and slightly wider strip on top.
        let top = Vec3::new(size.x + 0.06, 0.08, size.z + 0.06);
        cuboid(&rail, top, Vec3::new(x, y + WALL_HEIGHT / 2.0, z));
    }

    let slab = Vec3::new(60.0, 0.2, 60.0);
    cuboid(&table, slab, Vec3::new(0.0, -HY - TABLE_DROP - 0.1, 0.0));
}

/// A material whose texture repeats `tiles` times on every face.
fn material(
    world: &mut World,
    mut texture: Image,
    tiles: Vec2,
    roughness: f32,
) -> Handle<StandardMaterial> {
    texture.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    let texture = world.resource_mut::<Assets<Image>>().add(texture);
    world
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial {
            base_color_texture: Some(texture),
            uv_transform: Affine2::from_scale(tiles),
            perceptual_roughness: roughness,
            ..default()
        })
}

/// Paint a texture: `tone` times the brightness that `shade` gives a pixel.
fn paint(width: u32, height: u32, tone: Tone, shade: impl Fn(u32, u32) -> f32) -> Image {
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let shade = shade(x, y);
            data.extend(tone.map(|c| (c * shade).clamp(0.0, 255.0) as u8));
            data.push(255);
        }
    }
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    Image::new(
        size,
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Fine cloth that gets darker toward the walls.
fn felt_texture() -> Image {
    let (width, height) = (640, 400);
    paint(width, height, FELT, |x, y| {
        let cloth = 1.0 + 0.05 * noise(x / 2, y / 2) + 0.07 * noise(x, y);
        let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
        let to_wall = (u.min(1.0 - u) * HX).min(v.min(1.0 - v) * HZ) * 2.0;
        cloth * (0.55 + 0.45 * smoothstep(0.0, 0.5, to_wall))
    })
}

/// Long streaks along the width.
fn wood_texture(tone: Tone) -> Image {
    paint(256, 64, tone, |x, y| {
        1.0 + 0.12 * noise(x / 48, y / 3) + 0.07 * noise(x / 12, y)
    })
}

/// Random but always the same for a pixel, from -1 to 1.
fn noise(x: u32, y: u32) -> f32 {
    let mut h = x
        .wrapping_mul(1973)
        .wrapping_add(y.wrapping_mul(9277))
        .wrapping_add(26699);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h as f32 / u32::MAX as f32 * 2.0 - 1.0
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
