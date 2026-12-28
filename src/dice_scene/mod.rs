//! Draws the dice on the GPU with Bevy.
//!
//! Bevy runs in its own process without a window, and only around a roll. The app
//! sends it where the dice and the camera are, and gets pictures back a frame or two
//! later. Anything that goes wrong ends the process, and the app draws the dice
//! itself.

mod numerals;
pub mod process;
mod scene;
pub mod shape;

use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use glam::{Quat, Vec3};
use process::Process;
use serde::{Deserialize, Serialize};
use shape::Kind;
use tinhorn_core::physics::DIE_R;
use tinhorn_core::view_math::{Camera, Projection, arena_camera};

/// How often a view with a new die is drawn. The die can miss the first picture,
/// because its data is still on the way to the GPU.
const DRAWS: u32 = 3;
/// Pictures on their way back from the GPU at the same time.
const IN_FLIGHT: usize = 2;
/// After this long a picture is not coming back.
const LOST: Duration = Duration::from_secs(2);
/// Longest wait for the first picture. A roll waits for it.
const START: Duration = Duration::from_secs(10);
/// How long Bevy stays ready for another roll. It takes a few hundred MiB.
const REST: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DieView {
    pub position: Vec3,
    pub rotation: Quat,
    /// Radius in the scene.
    pub radius: f32,
    pub kind: Kind,
    /// sRGB, 0 to 1.
    pub color: Vec3,
}

/// Everything that decides what a picture looks like.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct View {
    pub dice: Vec<DieView>,
    #[serde(with = "camera")]
    pub camera: Camera,
    /// 0 to 1, for a natural 20.
    pub flash: f32,
    pub width: u32,
    pub height: u32,
    /// Whether the faces have numbers.
    pub numbers: bool,
    /// The dice are side by side, to be put on the screen one by one. The picture
    /// is transparent around them.
    pub pieces: Vec<Piece>,
}

/// A square of a picture and where it goes on the screen, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub from: (u32, u32),
    /// Can be partly off the screen.
    pub to: (i32, i32),
    pub size: u32,
    /// Pieces with a higher number are on top.
    pub layer: i32,
}

impl PartialEq for View {
    fn eq(&self, other: &Self) -> bool {
        self.dice == other.dice
            && self.camera.position == other.camera.position
            && self.camera.target == other.camera.target
            && self.flash == other.flash
            && self.numbers == other.numbers
            && self.pieces == other.pieces
            && (self.width, self.height) == (other.width, other.height)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Three bytes per pixel, row by row from the top, or four with `pieces`.
    #[serde(skip)]
    pub rgb: Vec<u8>,
    pub pieces: Vec<Piece>,
    /// The camera it was drawn with, to place what goes on top.
    #[serde(with = "camera")]
    pub camera: Camera,
    /// Counts up, so a picture that was already shown can be skipped.
    pub serial: u64,
    view: u64,
    last: bool,
}

#[cfg(test)]
impl Picture {
    pub fn test(width: u32, height: u32, rgb: Vec<u8>, camera: Camera) -> Self {
        Self {
            width,
            height,
            rgb,
            pieces: Vec::new(),
            camera,
            serial: 1,
            view: 1,
            last: true,
        }
    }
}

/// `Camera` comes from a library that cannot save it.
mod camera {
    use super::{Camera, Projection, Vec3};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(camera: &Camera, serializer: S) -> Result<S::Ok, S::Error> {
        let Projection::Perspective { fov_y, near, far } = camera.projection;
        let place = [camera.position, camera.target, camera.up];
        (place, [fov_y, near, far]).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Camera, D::Error> {
        let (place, [fov_y, near, far]) = <([Vec3; 3], [f32; 3])>::deserialize(deserializer)?;
        let [position, target, up] = place;
        Ok(Camera {
            position,
            target,
            up,
            projection: Projection::Perspective { fov_y, near, far },
        })
    }
}

struct Renderer {
    process: Process,
    pictures: Receiver<Picture>,
    started: Instant,
    /// The warm-up is over: a picture that has the dice in it has arrived.
    ready: bool,
}

/// Pictures of dice. Bevy runs only while they are needed.
pub struct DiceScene {
    any_adapter: bool,
    renderer: Option<Renderer>,
    sent: u64,
    /// The first view of this roll.
    first: u64,
    view: Option<View>,
    latest: Option<Picture>,
    /// Pictures so far, from every process.
    received: u64,
    /// When there was last something to draw.
    used: Instant,
    /// Bevy does not work here, so it is not started again.
    failed: bool,
}

impl DiceScene {
    /// `any_adapter` also accepts a driver that draws on the CPU, which is slower
    /// than the app's own renderer.
    pub fn new(any_adapter: bool) -> Self {
        Self {
            any_adapter,
            renderer: None,
            sent: 0,
            first: 1,
            view: None,
            latest: None,
            received: 0,
            used: Instant::now(),
            failed: false,
        }
    }

    /// Start Bevy in the background if it is not running.
    pub fn start(&mut self) {
        self.used = Instant::now();
        if self.failed || self.renderer.is_some() {
            return;
        }
        match Process::start(self.any_adapter) {
            Ok((process, pictures)) => {
                self.renderer = Some(Renderer {
                    process,
                    pictures,
                    started: Instant::now(),
                    ready: false,
                });
            }
            Err(reason) => self.fail(&reason.to_string()),
        }
    }

    fn fail(&mut self, reason: &str) {
        tracing::warn!("dice are drawn without Bevy: {reason}");
        self.failed = true;
        self.renderer = None;
    }

    /// Ask for a picture of `view`.
    pub fn show(&mut self, view: View) {
        if self.failed || self.view.as_ref() == Some(&view) {
            return;
        }
        self.start();
        let Some(renderer) = &mut self.renderer else {
            return;
        };
        self.sent += 1;
        if let Err(reason) = renderer.process.send(self.sent, &view) {
            self.fail(&reason.to_string());
        }
        self.view = Some(view);
    }

    /// Take in the pictures that have arrived.
    pub fn receive(&mut self) {
        while let Some(renderer) = &mut self.renderer {
            match renderer.pictures.try_recv() {
                Ok(mut picture) => {
                    renderer.ready |= picture.last;
                    self.received += 1;
                    picture.serial = self.received;
                    // Pictures of a roll that was closed can still arrive.
                    if renderer.ready && picture.view >= self.first {
                        self.latest = Some(picture);
                    }
                }
                Err(TryRecvError::Empty) => {
                    if !renderer.ready && renderer.started.elapsed() > START {
                        self.fail("the first picture takes too long");
                    }
                    break;
                }
                Err(TryRecvError::Disconnected) => self.fail("it has ended"),
            }
        }
    }

    /// The newest picture, or `None` when Bevy is still starting or has failed.
    pub fn latest(&self) -> Option<&Picture> {
        self.latest.as_ref().filter(|_| !self.failed)
    }

    /// Forget the last roll, so that the next one does not start with its picture.
    pub fn clear(&mut self) {
        self.latest = None;
        self.first = self.sent + 1;
        self.view = None;
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Whether a better picture of the current view is still to come.
    pub fn pending(&self) -> bool {
        let done = |p: &Picture| p.view == self.sent && p.last;
        !self.failed && !self.latest.as_ref().is_some_and(done)
    }

    /// How long until Bevy has been idle for so long that [`Self::rest`] ends it.
    /// `None` when it is not running or still has something to draw.
    pub fn until_rest(&self) -> Option<Duration> {
        let busy = self.view.is_some() && self.pending();
        (self.renderer.is_some() && !busy).then(|| REST.saturating_sub(self.used.elapsed()))
    }

    /// Give the memory of an idle Bevy back. The last picture stays.
    pub fn rest(&mut self) {
        if self.until_rest() == Some(Duration::ZERO) {
            self.renderer = None;
        }
    }
}

/// Something with everything a roll has in it.
fn warm_up() -> View {
    View {
        dice: vec![DieView {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            radius: DIE_R,
            kind: Kind::new(20, 20),
            color: Vec3::ONE,
        }],
        camera: arena_camera(Vec3::ZERO, 1.0, 0.0),
        flash: 0.0,
        width: 64,
        height: 64,
        numbers: true,
        pieces: Vec::new(),
    }
}

fn run(
    views: &Receiver<(u64, View)>,
    pictures: &Sender<Picture>,
    any_adapter: bool,
) -> Result<(), String> {
    let started = Instant::now();
    let mut scene = scene::Scene::new(any_adapter)?;
    tracing::info!("dice scene is up after {:?}", started.elapsed());

    // The first picture with a die in it takes the longest, because every shader is
    // compiled for it. Draw it before the first roll; `DiceScene` only waits for it.
    let mut id = 0;
    scene.set(warm_up());
    // Pictures still wanted of the current view.
    let mut left = DRAWS;
    let mut serial = 0;
    // When each picture on the way was asked for.
    let mut in_flight: Vec<(u64, Instant)> = Vec::new();
    loop {
        let mut next = None;
        if left == 0 && in_flight.is_empty() {
            match views.recv() {
                Ok(view) => next = Some(view),
                Err(_) => return Ok(()),
            }
        }
        loop {
            match views.try_recv() {
                Ok(view) => next = Some(view),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if let Some((number, view)) = next {
            id = number;
            // Drawing the same view again would keep the GPU from the next one.
            let new = scene.set(view);
            left = if new { DRAWS } else { left.max(1) };
        }

        let draw = left > 0 && in_flight.len() < IN_FLIGHT;
        if draw {
            left -= 1;
            serial += 1;
            in_flight.push((serial, Instant::now()));
            scene.request(scene::Request {
                serial,
                view: id,
                last: left == 0,
            });
        }
        let drawn = scene.update();
        if drawn.is_empty() && !draw {
            // Only waiting for the GPU.
            std::thread::sleep(Duration::from_millis(1));
        }
        for picture in drawn {
            in_flight.retain(|(number, _)| *number != picture.serial);
            if picture.serial == 1 {
                tracing::info!("first dice picture after {:?}", started.elapsed());
            }
            if pictures.send(picture).is_err() {
                return Ok(());
            }
        }
        let before = in_flight.len();
        in_flight.retain(|(_, asked)| asked.elapsed() < LOST);
        if in_flight.len() < before && left == 0 {
            left = 1;
        }
    }
}

#[cfg(test)]
mod tests;
