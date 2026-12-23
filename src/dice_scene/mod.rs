//! Draws the dice on the GPU with Bevy.
//!
//! Bevy runs on its own thread without a window. The app sends it where the dice
//! and the camera are, and gets pictures back a frame or two later. Anything that
//! goes wrong ends the thread, and the app draws the dice itself again.

mod numerals;
mod scene;
pub mod shape;

use std::sync::Once;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use glam::{Quat, Vec3};
use shape::Kind;
use tinhorn_core::physics::DIE_R;
use tinhorn_core::view_math::{Camera, arena_camera};

/// Name of the thread, which the panic hook looks for.
const THREAD: &str = "dice-scene";
/// How often a view with a new die is drawn. The die can miss the first picture,
/// because its data is still on the way to the GPU.
const DRAWS: u32 = 3;
/// Pictures on their way back from the GPU at the same time.
const IN_FLIGHT: usize = 2;
/// After this long a picture is not coming back.
const LOST: Duration = Duration::from_secs(2);
/// Longest wait for the thread when the app quits.
const QUIT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq)]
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
#[derive(Debug, Clone)]
pub struct View {
    pub dice: Vec<DieView>,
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
#[derive(Debug, Clone, Copy, PartialEq)]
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

pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Three bytes per pixel, row by row from the top, or four with `pieces`.
    pub rgb: Vec<u8>,
    pub pieces: Vec<Piece>,
    /// The camera it was drawn with, to place what goes on top.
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

/// The running renderer.
pub struct DiceScene {
    /// `None` only while dropping.
    views: Option<Sender<(u64, View)>>,
    pictures: Receiver<Picture>,
    sent: u64,
    /// The first view of this roll.
    first: u64,
    view: Option<View>,
    latest: Option<Picture>,
    /// The warm-up is over: a picture that has the dice in it has arrived.
    ready: bool,
    failed: bool,
}

impl DiceScene {
    /// Start Bevy in the background. `any_adapter` also accepts a driver that
    /// draws on the CPU, which is slower than the app's own renderer.
    pub fn start(any_adapter: bool) -> Self {
        log_panics();
        let (views, view_receiver) = channel();
        let (picture_sender, pictures) = channel();
        let spawned = std::thread::Builder::new()
            .name(THREAD.into())
            .spawn(move || {
                if let Err(reason) = run(&view_receiver, &picture_sender, any_adapter) {
                    tracing::warn!("dice are drawn without Bevy: {reason}");
                }
            });
        Self {
            views: Some(views),
            pictures,
            sent: 0,
            first: 1,
            view: None,
            latest: None,
            ready: false,
            failed: spawned.is_err(),
        }
    }

    /// Ask for a picture of `view`.
    pub fn show(&mut self, view: View) {
        if self.failed || self.view.as_ref() == Some(&view) {
            return;
        }
        self.sent += 1;
        let sent = self
            .views
            .as_ref()
            .is_some_and(|v| v.send((self.sent, view.clone())).is_ok());
        self.failed |= !sent;
        self.view = Some(view);
    }

    /// Take in the pictures that have arrived.
    pub fn receive(&mut self) {
        loop {
            match self.pictures.try_recv() {
                Ok(picture) => {
                    self.ready |= picture.last;
                    // Pictures of a roll that was closed can still arrive.
                    if self.ready && picture.view >= self.first {
                        self.latest = Some(picture);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.failed = true;
                    break;
                }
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

    /// Whether Bevy draws the dice, even if the picture of a new roll is not here
    /// yet.
    pub fn ready(&self) -> bool {
        self.ready && !self.failed
    }

    /// Whether a better picture of the current view is still to come.
    pub fn pending(&self) -> bool {
        let done = |p: &Picture| p.view == self.sent && p.last;
        !self.failed && !self.latest.as_ref().is_some_and(done)
    }
}

impl Drop for DiceScene {
    /// Wait for the thread, because a graphics driver can crash when the process
    /// ends in the middle of a frame.
    fn drop(&mut self) {
        self.views = None;
        let end = Instant::now() + QUIT;
        while let Err(RecvTimeoutError::Timeout) | Ok(_) =
            self.pictures.recv_timeout(Duration::from_millis(50))
        {
            if Instant::now() > end {
                break;
            }
        }
    }
}

/// Bevy panics without a GPU. The message belongs in the log, not on top of the
/// app.
fn log_panics() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let thread = std::thread::current();
            let name = thread.name().unwrap_or_default();
            if name == THREAD || name.contains("Task Pool") {
                tracing::error!("{name}: {info}");
            } else {
                previous(info);
            }
        }));
    });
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
