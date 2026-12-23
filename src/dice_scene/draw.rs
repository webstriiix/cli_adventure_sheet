//! Draws the dice on the CPU, so that they look the same on every computer.
//!
//! Every pixel is a ray from the camera. A die is convex, so a ray enters it
//! through the last of the planes that face the ray, and leaves through the first
//! of the others. The tray is a few boxes that never move. That needs no
//! triangles, no depth buffer and hardly any memory. Only pixels at an edge are
//! drawn with more than one ray.

use std::num::NonZero;
use std::sync::OnceLock;

use glam::{Vec2, Vec3, Vec4};
use tinhorn_core::physics::{DIE_R, HX, HY, HZ};
use tinhorn_core::view_math::Projection;

use super::shape::{Shape, ink};
use super::{DieView, Picture, View};

/// More threads than this gain little for a picture this small.
const MAX_THREADS: usize = 4;
/// Rays for a pixel at an edge, as offsets from its center.
const CORNERS: [(f32, f32); 4] = [(-0.12, -0.38), (0.38, -0.12), (0.12, 0.38), (-0.38, 0.12)];

const FLOOR: f32 = -HY;
/// Top of the wooden rim.
const RIM: f32 = -HY + 0.34;
const TABLE: f32 = -HY - 0.25;
/// Where the rim starts and ends, measured from the edge of the felt.
const RIM_IN: f32 = -0.03;
const RIM_OUT: f32 = 0.33;

/// A warm lamp above the tray.
const LAMP: Vec3 = Vec3::new(-2.4, -HY + 5.5, 1.0);
const LAMP_COLOR: Vec3 = Vec3::new(1.0, 0.80, 0.56);
/// Squared distance at which the lamp has its normal strength.
const LAMP_REACH: f32 = 30.0;
/// A cool light from behind, so that edges stand out.
const BACK: Vec3 = Vec3::new(0.426, 0.640, -0.640);
const BACK_COLOR: Vec3 = Vec3::new(0.10, 0.14, 0.26);
const AMBIENT: Vec3 = Vec3::new(0.17, 0.19, 0.25);
/// Length of the way through a die at which its shadow is at its darkest.
const SOFT: f32 = 0.30;
/// Width of the rounded part of a face along its edges.
const BEVEL: f32 = 0.028;

/// What a ray met, to find the pixels at an edge.
type Id = u16;
const ROOM: Id = 0;
const FELT: Id = 1;
const WALL: Id = 2;
const WOOD: Id = 3;
const DESK: Id = 4;
const DICE: Id = 16;

fn linear(tone: [f32; 3]) -> Vec3 {
    Vec3::from_array(tone.map(|c| (c / 255.0).powf(2.2)))
}

/// Brightness of a surface that repeats.
struct Texture {
    width: usize,
    height: usize,
    shade: Vec<f32>,
}

impl Texture {
    fn new(width: usize, height: usize, shade: impl Fn(u32, u32) -> f32) -> Self {
        let pixels = (0..width * height).map(|i| shade((i % width) as u32, (i / width) as u32));
        Self {
            width,
            height,
            shade: pixels.map(|s| s.powf(2.2)).collect(),
        }
    }

    /// Smooth between pixels; `u` and `v` count in whole textures.
    fn at(&self, u: f32, v: f32) -> f32 {
        // Far enough from zero that it is never negative. Both sizes are a
        // power of two.
        let x = (u + 64.0) * self.width as f32;
        let y = (v + 64.0) * self.height as f32;
        let (x0, y0) = (x as usize, y as usize);
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let (x1, y1) = ((x0 + 1) & (self.width - 1), (y0 + 1) & (self.height - 1));
        let (x0, y0) = (x0 & (self.width - 1), y0 & (self.height - 1));
        let row = |y: usize| {
            let (a, b) = (
                self.shade[y * self.width + x0],
                self.shade[y * self.width + x1],
            );
            a + (b - a) * fx
        };
        let (a, b) = (row(y0), row(y1));
        a + (b - a) * fy
    }
}

/// What stays the same in every picture.
struct Tray {
    felt: Texture,
    wood: Texture,
    felt_color: Vec3,
    wall_color: Vec3,
    rim_color: Vec3,
    desk_color: Vec3,
    /// sRGB of a linear brightness after tone mapping, in 4096 steps up to
    /// `BRIGHTEST`.
    display: Vec<u8>,
}

const BRIGHTEST: f32 = 4.0;

fn tray() -> &'static Tray {
    static TRAY: OnceLock<Tray> = OnceLock::new();
    TRAY.get_or_init(|| Tray {
        felt: Texture::new(256, 256, |x, y| {
            1.0 + 0.05 * noise(x / 2, y / 2) + 0.07 * noise(x, y)
        }),
        wood: Texture::new(256, 64, |x, y| {
            1.0 + 0.10 * noise(x / 48, y / 3) + 0.05 * noise(x / 12, y)
        }),
        felt_color: linear([26.0, 100.0, 76.0]),
        wall_color: linear([112.0, 64.0, 38.0]),
        rim_color: linear([156.0, 98.0, 58.0]),
        desk_color: linear([74.0, 46.0, 32.0]),
        display: (0..4096)
            .map(|i| {
                let c = i as f32 / 4095.0 * BRIGHTEST;
                // Narkowicz's fit of the ACES film curve.
                let film = c * (2.51 * c + 0.03) / (c * (2.43 * c + 0.59) + 0.14);
                (film.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8
            })
            .collect(),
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

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A face of a die where it lies now.
struct Side {
    normal: Vec3,
    /// How far the camera and the lamp are behind this face; negative in front.
    from_eye: f32,
    from_lamp: f32,
    /// Distance of the face from the middle of the die.
    distance: f32,
    center: Vec3,
    right: Vec3,
    up: Vec3,
}

struct Body {
    center: Vec3,
    sides: Vec<Side>,
    shape: std::sync::Arc<Shape>,
    color: Vec3,
    ink: Vec3,
    numbers: bool,
    /// Which of the smaller copies of the numbers has about one pixel per pixel.
    level: usize,
}

impl Body {
    fn new(die: &DieView, view: &View, pixel: f32) -> Self {
        let shape = Shape::get(die.kind);
        let eye = view.camera.position - die.position;
        let lamp = LAMP - die.position;
        let sides = shape
            .faces()
            .iter()
            .map(|face| {
                let normal = die.rotation * face.normal;
                let distance = face.normal.dot(face.center) * DIE_R;
                Side {
                    normal,
                    from_eye: distance - normal.dot(eye),
                    from_lamp: distance - normal.dot(lamp),
                    distance,
                    center: die.rotation * face.center * DIE_R,
                    right: die.rotation * face.right(),
                    up: die.rotation * face.up,
                }
            })
            .collect();
        let texel = shape.texel() * DIE_R;
        let ratio = eye.length() * pixel / texel;
        Self {
            center: die.position,
            sides,
            color: Vec3::from_array(die.color.to_array().map(|c| c.powf(2.2))),
            ink: ink(die.color).powf(2.2),
            numbers: view.numbers,
            level: ratio.log2().round().clamp(0.0, 3.0) as usize,
            shape,
        }
    }

    /// Where a ray enters and leaves, and through which face it enters.
    #[inline]
    fn cross(&self, ray: Vec3, gap: impl Fn(&Side) -> f32) -> Option<(f32, f32, usize)> {
        let (mut enter, mut leave, mut face) = (0.0, f32::MAX, usize::MAX);
        for (i, side) in self.sides.iter().enumerate() {
            let speed = side.normal.dot(ray);
            let gap = gap(side);
            if gap < 0.0 {
                // In front of this face, so the ray has to go through it.
                if speed >= 0.0 {
                    return None;
                }
                let at = gap / speed;
                if at > enter {
                    (enter, face) = (at, i);
                }
            } else if speed > 0.0 {
                leave = leave.min(gap / speed);
            }
            if enter > leave {
                return None;
            }
        }
        (face != usize::MAX).then_some((enter, leave, face))
    }

    /// How much light of the lamp passes this die on a way of `length` along `ray`.
    #[inline]
    fn light(&self, ray: Vec3, length: f32) -> f32 {
        let to_center = self.center - LAMP;
        let along = to_center.dot(ray);
        if along > length || to_center.length_squared() - along * along > DIE_R * DIE_R {
            return 1.0;
        }
        match self.cross(ray, |side| side.from_lamp) {
            Some((enter, leave, _)) if enter < length => 1.0 - smooth((leave - enter) / SOFT),
            _ => 1.0,
        }
    }

    fn color(&self, point: Vec3, face: usize, ray: Vec3, light: impl Fn(Vec3) -> f32) -> Vec3 {
        let side = &self.sides[face];
        let local = point - self.center;
        // Round the edge toward the nearest face next to this one.
        let mut normal = side.normal;
        let mut nearest = BEVEL;
        for &(other, slope) in self.shape.neighbors(face) {
            let other = &self.sides[other];
            let gap = (other.distance - other.normal.dot(local)) * slope;
            if gap < nearest {
                nearest = gap;
                let bend = 0.5 * (1.0 - gap.max(0.0) / BEVEL);
                normal = side.normal.lerp(other.normal, bend).normalize();
            }
        }
        let mut base = self.color;
        if self.numbers {
            // A face seen from the side needs a smaller copy.
            let level = match -ray.dot(side.normal) {
                slope if slope < 0.2 => self.level + 2,
                slope if slope < 0.45 => self.level + 1,
                _ => self.level,
            };
            let level = level.min(3);
            let offset = local - side.center;
            let flat = Vec2::new(offset.dot(side.right), -offset.dot(side.up)) / DIE_R;
            let cover = self.shape.number_at(face, flat, level);
            base = base.lerp(self.ink, cover);
        }
        // It glows a little, so that numbers can be read in the shade.
        base * 0.10
            + shade(
                base,
                point,
                normal,
                ray,
                0.16,
                28,
                light(point + normal * 0.004),
            )
    }
}

/// Light that a surface sends back along `ray`.
#[inline]
fn shade(
    base: Vec3,
    point: Vec3,
    normal: Vec3,
    ray: Vec3,
    gloss: f32,
    sharp: i32,
    lit: f32,
) -> Vec3 {
    let to_lamp = LAMP - point;
    let squared = to_lamp.length_squared();
    let to_lamp = to_lamp / squared.sqrt();
    let lamp = LAMP_REACH / squared * lit;
    let mut light = AMBIENT * (0.75 + 0.25 * normal.y);
    light += LAMP_COLOR * (1.25 * lamp * normal.dot(to_lamp).max(0.0));
    light += BACK_COLOR * normal.dot(BACK).max(0.0);
    let mut color = base * light;
    if gloss > 0.0 {
        let middle = |to: Vec3| (to - ray).normalize().dot(normal).max(0.0);
        color += LAMP_COLOR * (gloss * lamp * middle(to_lamp).powi(sharp));
        color += BACK_COLOR * (gloss * middle(BACK).powi(sharp));
    }
    color
}

/// Light on a level surface at `point`. The same as `shade` without gloss, but
/// quicker, because most of a picture is felt.
#[inline]
fn shade_level(base: Vec3, point: Vec3, lit: f32) -> Vec3 {
    let near = 1.0 / LAMP.distance_squared(point);
    let lamp = 1.25 * LAMP_REACH * (LAMP.y - point.y) * near * near.sqrt() * lit;
    base * (AMBIENT + BACK_COLOR * BACK.y + LAMP_COLOR * lamp)
}

/// A circle around the shadow of each die on a level surface: x, z and the square
/// of its radius.
fn shadows(dice: &[DieView], height: f32) -> Vec<[f32; 3]> {
    dice.iter()
        .map(|die| {
            let way = die.position - LAMP;
            let stretch = (LAMP.y - height) / -way.y;
            let center = LAMP + way * stretch;
            // Longer where the light falls at an angle.
            let radius = 1.25 * DIE_R * stretch * way.length() / -way.y;
            [center.x, center.z, radius * radius]
        })
        .collect()
}

struct Scene {
    tray: &'static Tray,
    eye: Vec3,
    /// Where the dice can have a shadow on the felt and on the rim.
    on_felt: Vec<[f32; 3]>,
    on_rim: Vec<[f32; 3]>,
    /// Rays through the top left corner of the picture, and one pixel further.
    corner: Vec3,
    across: Vec3,
    down: Vec3,
    bodies: Vec<Body>,
    /// Pixels that each die can cover: left, top, right, bottom.
    boxes: Vec<[f32; 4]>,
    width: usize,
    height: usize,
    flash: f32,
}

impl Scene {
    fn new(view: &View) -> Self {
        let camera = &view.camera;
        let (width, height) = (view.width.max(1) as f32, view.height.max(1) as f32);
        let Projection::Perspective { fov_y, .. } = camera.projection;
        let tan = (fov_y / 2.0).tan();
        let forward = (camera.target - camera.position).normalize();
        let right = forward.cross(camera.up).normalize();
        let up = right.cross(forward);
        let pixel = 2.0 * tan / height;
        let boxes = view.dice.iter().map(|die| {
            let to = die.position - camera.position;
            let depth = to.dot(forward);
            if depth < 2.0 * DIE_R {
                return [0.0, 0.0, width, height];
            }
            let x = width / 2.0 + to.dot(right) / (depth * pixel);
            let y = height / 2.0 - to.dot(up) / (depth * pixel);
            // A ball near the side of the picture looks stretched.
            let radius = 1.25 * DIE_R / ((depth - DIE_R) * pixel) + 1.0;
            [x - radius, y - radius, x + radius, y + radius]
        });
        Self {
            tray: tray(),
            eye: camera.position,
            on_felt: shadows(&view.dice, FLOOR),
            on_rim: shadows(&view.dice, RIM),
            corner: forward - right * (pixel * width / 2.0) + up * (pixel * height / 2.0),
            across: right * pixel,
            down: up * -pixel,
            boxes: boxes.collect(),
            bodies: view
                .dice
                .iter()
                .map(|die| Body::new(die, view, pixel))
                .collect(),
            width: width as usize,
            height: height as usize,
            flash: view.flash,
        }
    }

    /// The color at a place in the picture, and what is there.
    fn trace(&self, x: f32, y: f32, row: &[usize]) -> (Vec3, Id) {
        let ray = self.corner + self.across * x + self.down * y;
        let mut hit: Option<(f32, usize, usize)> = None;
        for &i in row {
            let [left, _, right, _] = self.boxes[i];
            if x < left || x > right {
                continue;
            }
            if let Some((enter, _, face)) = self.bodies[i].cross(ray, |side| side.from_eye)
                && hit.is_none_or(|(nearest, ..)| enter < nearest)
            {
                hit = Some((enter, i, face));
            }
        }
        let (color, id) = match hit {
            Some((distance, i, face)) => {
                let point = self.eye + ray * distance;
                let light = |p: Vec3| self.light(p, Some(i));
                let color = self.bodies[i].color(point, face, ray.normalize(), light);
                (color, DICE + i as Id)
            }
            None => self.background(ray),
        };
        let glow = Vec3::new(1.0, 0.7, 0.2) * (0.012 * self.flash);
        (color * (1.0 + 0.5 * self.flash) + glow, id)
    }

    /// How much of the lamp reaches `point`, past every die but one.
    fn light(&self, point: Vec3, except: Option<usize>) -> f32 {
        let way = point - LAMP;
        let length = way.length();
        let ray = way / length;
        let bodies = self.bodies.iter().enumerate();
        bodies
            .filter(|(i, _)| Some(*i) != except)
            .map(|(_, body)| body.light(ray, length))
            .product()
    }

    /// `light` for a point on a level surface with these `shadows`.
    #[inline]
    fn light_level(&self, point: Vec3, shadows: &[[f32; 3]]) -> f32 {
        let mut lit = 1.0;
        for (body, [x, z, radius]) in self.bodies.iter().zip(shadows) {
            let (x, z) = (point.x - x, point.z - z);
            if x * x + z * z < *radius {
                let way = point - LAMP;
                let length = way.length();
                lit *= body.light(way / length, length);
            }
        }
        lit
    }

    fn background(&self, ray: Vec3) -> (Vec3, Id) {
        if ray.y > -1e-3 {
            return (Vec3::splat(0.002), ROOM);
        }
        let tray = self.tray;
        let down = 1.0 / ray.y;
        let at = |height: f32| self.eye + ray * ((height - self.eye.y) * down);
        let past = |p: Vec3| Vec2::new(p.x.abs() - HX, p.z.abs() - HZ);

        let top = at(RIM);
        let over = past(top).max_element();
        if (RIM_IN..=RIM_OUT).contains(&over) {
            // The grain runs along the wood.
            let long = past(top).y > past(top).x;
            let (u, v) = if long { (top.x, top.z) } else { (top.z, top.x) };
            // Rounded toward both sides.
            let round = (over - RIM_IN) / (RIM_OUT - RIM_IN) * 2.0 - 1.0;
            let out = if long {
                Vec3::Z * top.z.signum()
            } else {
                Vec3::X * top.x.signum()
            };
            let normal = (Vec3::Y + out * round.powi(5) * 0.8).normalize();
            let base = tray.rim_color * tray.wood.at(u * 0.55, v * 2.2);
            let lit = self.light_level(top, &self.on_rim);
            return (
                shade(base, top, normal, ray.normalize(), 0.05, 12, lit),
                WOOD,
            );
        }

        if over < RIM_IN {
            let point = at(FLOOR);
            let edge = -past(point).max_element();
            if edge >= 0.0 {
                // Darker in the corner below the walls.
                let base = tray.felt_color
                    * tray.felt.at(point.x * 0.42, point.z * 0.42)
                    * (0.35 + 0.65 * smooth(edge / 0.5));
                let lit = self.light_level(point, &self.on_felt);
                return (shade_level(base, point, lit), FELT);
            }
            return self.wall(ray, Vec2::new(HX, HZ), 1.0);
        }

        // Outside: a side of the tray, or the table it stands on.
        let outer = Vec2::new(HX, HZ) + RIM_OUT;
        let point = at(TABLE);
        if (point.x.abs() < outer.x && point.z.abs() < outer.y) || self.passes(ray, outer) {
            return self.wall(ray, outer, -1.0);
        }
        let away = (past(point).max_element() - RIM_OUT) / 0.7;
        let base = tray.desk_color
            * tray.wood.at(point.x * 0.16, point.z * 0.6)
            * (0.35 + 0.65 * smooth(away));
        (shade_level(base, point, 1.0), DESK)
    }

    /// Whether a ray that misses the top of the tray hits its outside.
    fn passes(&self, ray: Vec3, outer: Vec2) -> bool {
        let (from, to) = ((RIM - self.eye.y) / ray.y, (TABLE - self.eye.y) / ray.y);
        let span = |eye: f32, ray: f32, half: f32| {
            if ray.abs() < 1e-6 {
                return if eye.abs() < half {
                    (f32::MIN, f32::MAX)
                } else {
                    (1.0, 0.0)
                };
            }
            let (a, b) = ((-half - eye) / ray, (half - eye) / ray);
            (a.min(b), a.max(b))
        };
        let (x, z) = (
            span(self.eye.x, ray.x, outer.x),
            span(self.eye.z, ray.z, outer.y),
        );
        from.max(x.0).max(z.0) < to.min(x.1).min(z.1)
    }

    /// The upright sides of a box around the middle, seen from the inside (`way`
    /// is 1) or the outside (-1).
    fn wall(&self, ray: Vec3, half: Vec2, way: f32) -> (Vec3, Id) {
        let reach = |eye: f32, ray: f32, half: f32| {
            let side = half * ray.signum() * way;
            if ray.abs() < 1e-6 {
                f32::MAX * way
            } else {
                (side - eye) / ray
            }
        };
        let x = reach(self.eye.x, ray.x, half.x);
        let z = reach(self.eye.z, ray.z, half.y);
        // From inside the first side counts, from outside the last.
        let on_x = (x < z) == (way > 0.0);
        let point = self.eye + ray * if on_x { x } else { z };
        let (normal, u) = if on_x {
            (Vec3::X * -ray.x.signum(), point.z)
        } else {
            (Vec3::Z * -ray.z.signum(), point.x)
        };
        let base = self.tray.wall_color * self.tray.wood.at(u * 0.55, point.y * 1.9);
        let lit = if way > 0.0 {
            self.light(point, None)
        } else {
            1.0
        };
        (shade(base, point, normal, ray, 0.0, 1, lit), WALL)
    }

    /// Draw the rows from `first` on.
    fn draw(&self, first: usize, rgb: &mut [u8]) {
        let width = self.width;
        let near = |y: usize| -> Vec<usize> {
            let y = y as f32;
            (0..self.boxes.len())
                .filter(|&i| self.boxes[i][1] <= y + 1.0 && self.boxes[i][3] >= y)
                .collect()
        };
        let line = |y: usize| -> Vec<(Vec3, Id)> {
            let row = near(y);
            (0..width)
                .map(|x| self.trace(x as f32 + 0.5, y as f32 + 0.5, &row))
                .collect()
        };
        let rows = rgb.len() / (width * 3);
        let mut above = line(first.saturating_sub(1));
        let mut here = line(first);
        for (y, out) in (first..first + rows).zip(rgb.chunks_exact_mut(width * 3)) {
            let below = line((y + 1).min(self.height - 1));
            let row = near(y);
            for (x, out) in out.chunks_exact_mut(3).enumerate() {
                let (mut color, id) = here[x];
                let edge = here[x.saturating_sub(1)].1 != id
                    || here[(x + 1).min(width - 1)].1 != id
                    || above[x].1 != id
                    || below[x].1 != id;
                let shown = |color: Vec3| {
                    let step = (color / BRIGHTEST).clamp(Vec3::ZERO, Vec3::ONE) * 4095.0;
                    step.to_array().map(|c| self.tray.display[c as usize])
                };
                if edge {
                    // Average what is seen, so that a bright edge stays smooth.
                    let sum = CORNERS.iter().fold(Vec4::ZERO, |sum, (dx, dy)| {
                        let at = (x as f32 + 0.5 + dx, y as f32 + 0.5 + dy);
                        let [r, g, b] = shown(self.trace(at.0, at.1, &row).0).map(f32::from);
                        sum + Vec4::new(r, g, b, 1.0)
                    });
                    let mean = sum / sum.w;
                    out.copy_from_slice(&[mean.x as u8, mean.y as u8, mean.z as u8]);
                    continue;
                }
                color = color.max(Vec3::ZERO);
                out.copy_from_slice(&shown(color));
            }
            above = std::mem::replace(&mut here, below);
        }
    }
}

pub fn draw(view: &View) -> Picture {
    let scene = Scene::new(view);
    let mut rgb = vec![0; scene.width * scene.height * 3];
    let threads = std::thread::available_parallelism()
        .map_or(1, NonZero::get)
        .min(MAX_THREADS);
    // Smaller parts than threads, because some have no dice in them.
    let rows = scene.height.div_ceil(threads * 4);
    let parts = std::sync::Mutex::new(rgb.chunks_mut(rows * scene.width * 3).enumerate());
    let work = || {
        loop {
            let part = parts.lock().unwrap_or_else(|e| e.into_inner()).next();
            let Some((i, part)) = part else { break };
            scene.draw(i * rows, part);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(work);
        }
        work();
    });
    Picture {
        width: scene.width as u32,
        height: scene.height as u32,
        rgb,
    }
}
