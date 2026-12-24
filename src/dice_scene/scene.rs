//! The Bevy app: a camera, two lights and the dice, with nothing around them.
//!
//! Adapted from the arena of tinhorn (https://github.com/puradox/tinhorn), MIT or
//! Apache-2.0.

use std::collections::HashMap;

use adventure_sheet_dice::shape::{Kind, Shape};
use bevy::app::{PanicHandlerPlugin, PluginsState, TerminalCtrlCHandlerPlugin};
use bevy::asset::RenderAssetUsages;
use bevy::camera::{Hdr, RenderTarget, ShadowLodOrigin};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::gpu_readback::{Readback, ReadbackComplete};
use bevy::render::pipelined_rendering::PipelinedRenderingPlugin;
use bevy::render::render_resource::{
    Extent3d, PrimitiveTopology, TextureDimension, TextureFormat, TextureUsages,
};
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::settings::{Backends, MemoryHints, PowerPreference, WgpuSettings};
use bevy::window::{ExitCondition, WindowPlugin};
use tinhorn_core::physics::HY;

use super::{DieView, Picture, Piece, View};

const KEY_LIGHT: f32 = 2_300_000.0;
const EVEN_LIGHT: f32 = 9_000.0;

/// Marks the picture that a readback belongs to.
#[derive(Component, Clone)]
pub struct Request {
    pub serial: u64,
    pub view: u64,
    /// No more pictures of this view follow.
    pub last: bool,
}

#[derive(Component)]
struct Drawn {
    request: Request,
    camera: tinhorn_core::view_math::Camera,
    width: u32,
    height: u32,
    pieces: Vec<Piece>,
}

/// Pictures that came back from the GPU during an update.
#[derive(Resource, Default)]
struct Finished(Vec<Picture>);

pub struct Scene {
    app: App,
    view: Option<View>,
    /// The picture that the next frame is for.
    requested: Option<Entity>,
    camera: Entity,
    key_light: Entity,
    /// Lights dice that lie side by side all the same.
    even_light: Entity,
    target: Handle<Image>,
    dice: Vec<(DieView, Entity)>,
    looks: HashMap<(Kind, [u32; 3], bool), Look>,
}

impl Scene {
    pub fn new(any_adapter: bool) -> Result<Self, String> {
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .build()
                // The app has its own panic hook and Ctrl+C handling.
                .disable::<PanicHandlerPlugin>()
                .disable::<TerminalCtrlCHandlerPlugin>()
                // Would only add a frame of delay.
                .disable::<PipelinedRenderingPlugin>()
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    render_creation: WgpuSettings {
                        memory_hints: MemoryHints::MemoryUsage,
                        backends: Some(Backends::from_env().unwrap_or(Backends::PRIMARY)),
                        // The built-in GPU of a laptop is fast enough for a few
                        // dice.
                        power_preference: PowerPreference::from_env()
                            .unwrap_or(PowerPreference::LowPower),
                        ..default()
                    }
                    .into(),
                    // Else the first pictures lack what is still being compiled.
                    synchronous_pipeline_compilation: true,
                    ..default()
                }),
        )
        .insert_resource(ClearColor(Color::NONE))
        .init_resource::<Finished>()
        .add_observer(collect);

        while app.plugins_state() == PluginsState::Adding {
            bevy::tasks::tick_global_task_pools_on_main_thread();
        }
        app.finish();
        app.cleanup();
        let info = app
            .world()
            .get_resource::<RenderAdapterInfo>()
            .ok_or("no graphics adapter")?;
        let name = format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type);
        if !any_adapter && format!("{:?}", info.device_type) == "Cpu" {
            return Err(format!("{name} is not a GPU"));
        }
        tracing::info!("dice scene uses {name}");
        let world = app.world_mut();
        let target = world.resource_mut::<Assets<Image>>().add(canvas(1, 1));
        let camera = world
            .spawn((
                Camera3d::default(),
                RenderTarget::from(target.clone()),
                Hdr,
                // Needs no lookup table.
                Tonemapping::AcesFitted,
                Msaa::Sample4,
                // Nothing casts a shadow, but Bevy warns when this is missing.
                ShadowLodOrigin,
                bevy::camera::Projection::Perspective(PerspectiveProjection::default()),
                AmbientLight {
                    color: Color::srgb(0.62, 0.68, 0.85),
                    brightness: 900.0,
                    ..default()
                },
            ))
            .id();
        // A warm lamp above the dice, and a cool light from behind so that edges
        // stand out.
        let key_light = world
            .spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.88, 0.70),
                    intensity: KEY_LIGHT,
                    range: 40.0,
                    radius: 0.15,
                    ..default()
                },
                Transform::from_xyz(-2.4, -HY + 5.5, 1.0),
            ))
            .id();
        let even_light = world
            .spawn((
                DirectionalLight {
                    color: Color::srgb(1.0, 0.92, 0.80),
                    illuminance: 0.0,
                    ..default()
                },
                Transform::from_xyz(-2.0, 4.0, -2.0).looking_at(Vec3::ZERO, Vec3::Y),
            ))
            .id();
        world.spawn((
            DirectionalLight {
                color: Color::srgb(0.60, 0.70, 1.0),
                illuminance: 1800.0,
                ..default()
            },
            Transform::from_xyz(2.0, 3.0, -3.0).looking_at(Vec3::ZERO, Vec3::Y),
        ));

        Ok(Self {
            app,
            view: None,
            requested: None,
            camera,
            key_light,
            even_light,
            target,
            dice: Vec::new(),
            looks: HashMap::new(),
        })
    }

    /// Move everything to where `view` has it. Returns whether there is a die or a
    /// picture size that was not there before.
    pub fn set(&mut self, view: View) -> bool {
        let size = (view.width.max(1), view.height.max(1));
        let old = self.view.as_ref().map(|v| (v.width, v.height));
        let mut new = old != Some((view.width, view.height));
        let world = self.app.world_mut();
        if old != Some((view.width, view.height)) {
            let mut images = world.resource_mut::<Assets<Image>>();
            let target = images.add(canvas(size.0, size.1));
            images.remove(&self.target);
            self.target = target;
            world
                .entity_mut(self.camera)
                .insert(RenderTarget::from(self.target.clone()));
        }

        let tinhorn_core::view_math::Projection::Perspective { fov_y, near, far } =
            view.camera.projection;
        world.entity_mut(self.camera).insert((
            Transform::from_translation(view.camera.position)
                .looking_at(view.camera.target, view.camera.up),
            bevy::camera::Projection::Perspective(PerspectiveProjection {
                fov: fov_y,
                near,
                far,
                aspect_ratio: size.0 as f32 / size.1 as f32,
                ..default()
            }),
        ));
        if let Some(mut light) = world.get_mut::<PointLight>(self.key_light) {
            light.intensity = if view.pieces.is_empty() {
                KEY_LIGHT * (1.0 + 1.2 * view.flash)
            } else {
                0.0
            };
        }
        if let Some(mut light) = world.get_mut::<DirectionalLight>(self.even_light) {
            light.illuminance = if view.pieces.is_empty() {
                0.0
            } else {
                EVEN_LIGHT
            };
        }

        while self.dice.len() > view.dice.len() {
            let (_, entity) = self.dice.pop().expect("longer than the view");
            world.despawn(entity);
        }
        for (i, die) in view.dice.iter().enumerate() {
            let place = Transform::from_translation(die.position)
                .with_rotation(die.rotation)
                .with_scale(Vec3::splat(die.radius));
            match self.dice.get_mut(i) {
                Some((old, entity)) if (old.kind, old.color) == (die.kind, die.color) => {
                    if old != die {
                        world.entity_mut(*entity).insert(place);
                        *old = die.clone();
                    }
                }
                old => {
                    new = true;
                    let key = (
                        die.kind,
                        die.color.to_array().map(f32::to_bits),
                        view.numbers,
                    );
                    let look = self.looks.entry(key);
                    let (mesh, material) = look
                        .or_insert_with(|| add_look(world, die.kind, die.color, view.numbers))
                        .clone();
                    let entity = world
                        .spawn((Mesh3d(mesh), MeshMaterial3d(material), place))
                        .id();
                    match old {
                        Some(old) => {
                            world.despawn(old.1);
                            *old = (die.clone(), entity);
                        }
                        None => self.dice.push((die.clone(), entity)),
                    }
                }
            }
        }
        self.view = Some(view);
        new
    }

    /// Copy the next frame back from the GPU.
    pub fn request(&mut self, request: Request) {
        let Some(view) = &self.view else { return };
        let picture = self.app.world_mut().spawn((
            Readback::texture(self.target.clone()),
            Drawn {
                request,
                camera: view.camera.clone(),
                width: view.width.max(1),
                height: view.height.max(1),
                pieces: view.pieces.clone(),
            },
        ));
        self.requested = Some(picture.id());
    }

    /// Draw a frame and return the pictures that arrived.
    pub fn update(&mut self) -> Vec<Picture> {
        // While pictures are on their way back, a frame nobody asked for would keep
        // the GPU busy and delay them.
        let draw = self.requested.is_some();
        if let Some(mut camera) = self.app.world_mut().get_mut::<Camera>(self.camera)
            && camera.is_active != draw
        {
            camera.is_active = draw;
        }
        self.app.update();
        if let Some(picture) = self.requested.take()
            && let Ok(mut picture) = self.app.world_mut().get_entity_mut(picture)
        {
            // Else it is read back again in every frame.
            picture.remove::<Readback>();
        }
        std::mem::take(&mut self.app.world_mut().resource_mut::<Finished>().0)
    }
}

fn collect(
    event: On<ReadbackComplete>,
    drawn: Query<&Drawn>,
    mut finished: ResMut<Finished>,
    mut commands: Commands,
) {
    let Ok(drawn) = drawn.get(event.entity) else {
        return;
    };
    commands.entity(event.entity).despawn();
    let (width, height) = (drawn.width as usize, drawn.height as usize);
    // Each row is padded to a multiple of 256 bytes.
    let stride = (width * 4).div_ceil(256) * 256;
    if event.data.len() < stride * (height - 1) + width * 4 {
        return;
    }
    let transparent = !drawn.pieces.is_empty();
    let mut rgb = Vec::with_capacity(width * height * if transparent { 4 } else { 3 });
    for row in event.data.chunks(stride).take(height) {
        for pixel in row[..width * 4].chunks_exact(4) {
            if transparent {
                rgb.extend_from_slice(&unmixed(pixel));
            } else {
                rgb.extend_from_slice(&pixel[..3]);
            }
        }
    }
    finished.0.push(Picture {
        width: drawn.width,
        height: drawn.height,
        rgb,
        pieces: drawn.pieces.clone(),
        camera: drawn.camera.clone(),
        serial: drawn.request.serial,
        view: drawn.request.view,
        last: drawn.request.last,
    });
}

/// The color of a pixel at the edge of a die, which is mixed with the black around
/// it. The terminal mixes it with what is behind.
fn unmixed(pixel: &[u8]) -> [u8; 4] {
    let alpha = pixel[3];
    if alpha == 0 || alpha == 255 {
        return [pixel[0], pixel[1], pixel[2], alpha];
    }
    let cover = f32::from(alpha) / 255.0;
    // Mixed as light, of which the stored number is about the 2.2th root.
    let full = |c: u8| (f32::from(c) / cover.powf(1.0 / 2.2)).min(255.0) as u8;
    [full(pixel[0]), full(pixel[1]), full(pixel[2]), alpha]
}

/// An image that the camera draws into.
fn canvas(width: u32, height: u32) -> Image {
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let mut image = Image::new_fill(
        size,
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::all(),
    );
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC | TextureUsages::RENDER_ATTACHMENT;
    image
}

type Look = (Handle<Mesh>, Handle<StandardMaterial>);

/// A die of plastic, not so glossy that a reflection hides a number. It glows a
/// little, so that it stays colorful and readable in the shade.
fn add_look(world: &mut World, kind: Kind, body: Vec3, numbers: bool) -> Look {
    let shape = Shape::get(kind);
    let triangles = shape.triangles();
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, triangles.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, triangles.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, triangles.uvs);
    let mesh = world.resource_mut::<Assets<Mesh>>().add(mesh);

    let color = Color::srgb(body.x, body.y, body.z);
    let mut material = StandardMaterial {
        base_color: color,
        emissive: color.to_linear() * 0.10,
        perceptual_roughness: 0.5,
        reflectance: 0.3,
        ..default()
    };
    if numbers {
        // White would be hard to read on a bright die such as the orange one.
        let ink = if color.luminance() > 0.28 {
            Vec3::splat(0.04)
        } else {
            Vec3::ONE
        };
        let texture = world
            .resource_mut::<Assets<Image>>()
            .add(paint(&shape, body, ink));
        material.base_color = Color::WHITE;
        material.base_color_texture = Some(texture.clone());
        material.emissive = LinearRgba::rgb(0.12, 0.12, 0.12);
        material.emissive_texture = Some(texture);
    }
    let material = world
        .resource_mut::<Assets<StandardMaterial>>()
        .add(material);
    (mesh, material)
}

/// The texture of a die, with smaller copies for dice that are far away.
fn paint(shape: &Shape, body: Vec3, ink: Vec3) -> Image {
    let (width, height) = shape.texture_size();
    let mut mask = shape.numbers_mask();
    let mut data = Vec::new();
    let (mut w, mut h) = (width as usize, height as usize);
    let mut levels = 0;
    loop {
        for cover in &mask {
            let color = body.lerp(ink, *cover) * 255.0;
            data.extend(color.to_array().map(|c| c.round() as u8));
            data.push(255);
        }
        levels += 1;
        // Smaller copies would mix neighboring faces.
        if levels == 4 {
            break;
        }
        let at = |x: usize, y: usize| mask[y * w + x];
        mask = (0..(w / 2) * (h / 2))
            .map(|i| {
                let (x, y) = (i % (w / 2) * 2, i / (w / 2) * 2);
                (at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1)) / 4.0
            })
            .collect();
        (w, h) = (w / 2, h / 2);
    }
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    // Not `new`, which knows nothing about the smaller copies.
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::linear();
    image
}
