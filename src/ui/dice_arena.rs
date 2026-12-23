//! Draws the 3D dice tray with block characters, for computers without a GPU, and
//! turns Bevy's pictures into block characters for terminals without images.
//!
//! Without Bevy, every sample of the picture is a ray from tinhorn's camera. A die is convex,
//! so a ray enters it through the last of the planes facing the ray; the
//! distance to the next plane at that point says how close the edge is. That
//! needs no triangles, no depth buffer and no GPU.

use glam::{Quat, Vec3};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use tinhorn_core::app::{App as Tray, Die};
use tinhorn_core::dice_geom::mesh_for;
use tinhorn_core::physics::{DIE_R, HX, HY, HZ};
use tinhorn_core::view_math::{Camera, Projection, arena_aspect, live_camera, project_to_cell};

use crate::dice_scene::Picture;

/// A cell shows 2x2 pixels, and each pixel averages this many samples from top
/// to bottom, which makes a sample square.
const SAMPLES: usize = 2;
/// Width of the wooden rim around the felt.
const RIM: f32 = 0.22;
/// Width of the bright line along the edges of a die.
const EDGE: f32 = 0.022;
/// How far the camera follows the dice while they roll, as part of the zoom.
const FOLLOW: f32 = 0.45;

const FELT: Vec3 = Vec3::new(0.07, 0.25, 0.20);
const WOOD: Vec3 = Vec3::new(0.34, 0.20, 0.11);
const ROOM: Vec3 = Vec3::new(0.04, 0.04, 0.06);
const GOLD: Vec3 = Vec3::new(1.0, 0.80, 0.30);

/// The die that Advantage or Disadvantage leaves out.
const DROPPED: Vec3 = Vec3::splat(0.22);

const DICE_COLORS: [Vec3; 6] = [
    Vec3::new(0.80, 0.16, 0.20),
    Vec3::new(0.20, 0.42, 0.88),
    Vec3::new(0.55, 0.27, 0.80),
    Vec3::new(0.88, 0.50, 0.12),
    Vec3::new(0.10, 0.58, 0.62),
    Vec3::new(0.78, 0.25, 0.55),
];

/// 3x5 digits, one row per entry, highest bit on the left.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 2, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// One face plane of a die, in the die's own space.
struct Plane {
    normal: Vec3,
    distance: f32,
}

struct Body {
    center: Vec3,
    inverse: Quat,
    planes: Vec<Plane>,
    color: Vec3,
}

impl Body {
    fn new(die: &Die, finished: bool) -> Self {
        let mut planes: Vec<Plane> = Vec::new();
        for vertex in &mesh_for(die.sides).vertices {
            if !planes.iter().any(|p| p.normal.dot(vertex.normal) > 0.999) {
                planes.push(Plane {
                    normal: vertex.normal,
                    distance: vertex.normal.dot(vertex.position) * DIE_R,
                });
            }
        }
        Self {
            center: die.pos,
            inverse: die.rot.inverse(),
            planes,
            color: die_color(die, finished),
        }
    }

    /// Distance along the ray and the color where it hits.
    fn hit(&self, eye: Vec3, ray: Vec3, light: Vec3) -> Option<(f32, Vec3)> {
        let to_center = self.center - eye;
        let along = to_center.dot(ray);
        if to_center.length_squared() - along * along > DIE_R * DIE_R {
            return None;
        }
        let origin = self.inverse * -to_center;
        let direction = self.inverse * ray;
        let (mut enter, mut leave, mut face) = (f32::MIN, f32::MAX, 0);
        for (i, plane) in self.planes.iter().enumerate() {
            let speed = plane.normal.dot(direction);
            let gap = plane.distance - plane.normal.dot(origin);
            if speed.abs() < 1e-6 {
                if gap < 0.0 {
                    return None;
                }
            } else if speed < 0.0 {
                if gap / speed > enter {
                    enter = gap / speed;
                    face = i;
                }
            } else {
                leave = leave.min(gap / speed);
            }
        }
        if enter > leave || enter <= 0.0 {
            return None;
        }

        let point = origin + direction * enter;
        let to_edge = self
            .planes
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != face)
            .map(|(_, p)| {
                // Along the face, not straight to the plane: the faces of a d20
                // meet at a flat angle.
                let slope = p.normal.dot(self.planes[face].normal);
                (p.distance - p.normal.dot(point)) / (1.0 - slope * slope).max(1e-4).sqrt()
            })
            .fold(f32::MAX, f32::min);
        let normal = self.inverse.inverse() * self.planes[face].normal;
        let lit = 0.30 + 0.80 * normal.dot(light).max(0.0);
        let shine = (light - ray).normalize().dot(normal).max(0.0).powi(24) * 0.35;
        let mut color = self.color * lit + Vec3::splat(shine);
        if to_edge < EDGE {
            color = color.lerp(self.color + Vec3::splat(0.30), 0.55);
        }
        Some((enter, color))
    }
}

pub fn die_color(die: &Die, finished: bool) -> Vec3 {
    if finished && !die.kept {
        DROPPED
    } else {
        DICE_COLORS[die.color_idx % DICE_COLORS.len()]
    }
}

/// The camera tinhorn places its sparks with.
fn base_camera(tray: &Tray, aspect: f32) -> Camera {
    live_camera(
        tray.camera_shake(),
        aspect,
        tray.focus(),
        tray.clock(),
        tray.flash(),
    )
}

/// tinhorn's camera moved toward the dice, all the way once they stopped.
pub fn camera(tray: &Tray, aspect: f32, zoom: f32) -> Camera {
    let mut camera = base_camera(tray, aspect);
    let zoom = zoom * zoom * (3.0 - 2.0 * zoom);
    let zoom = FOLLOW + (1.0 - FOLLOW) * zoom;
    if !tray.dice.is_empty() {
        let mut low = Vec3::MAX;
        let mut high = Vec3::MIN;
        for die in &tray.dice {
            low = low.min(die.pos);
            high = high.max(die.pos);
        }
        let center = (low + high) / 2.0;
        let Projection::Perspective { fov_y, .. } = camera.projection;
        let tan = (fov_y / 2.0).tan();
        let offset = camera.position - camera.target;
        let distance = offset.length();
        let back = offset / distance;
        let right = camera.up.cross(back).normalize();
        let up = back.cross(right);
        // As close as possible with every die in the picture. Dice near the
        // camera need more room than those at the back.
        let margin = DIE_R * 1.6;
        let wanted = tray.dice.iter().map(|die| {
            let from = die.pos - center;
            let across = (from.dot(right).abs() + margin) / (tan * aspect);
            let along = (from.dot(up).abs() + margin) / tan;
            from.dot(back) + across.max(along)
        });
        let wanted = wanted.fold(0.0, f32::max);
        camera.target = camera.target.lerp(center, zoom);
        camera.position = camera.target + back * (distance + (wanted - distance) * zoom);
    }
    camera
}

/// Felt, rim and room, with the shadows of the dice on them.
fn table(eye: Vec3, ray: Vec3, bodies: &[Body], light: Vec3) -> Vec3 {
    if ray.y > -1e-4 {
        return ROOM;
    }
    let point = eye + ray * ((-HY - eye.y) / ray.y);
    let (over_x, over_z) = (point.x.abs() - HX, point.z.abs() - HZ);
    let over = over_x.max(over_z);
    if over > RIM {
        return ROOM;
    }
    let mut color = if over > 0.0 {
        // Lighter toward the middle of the rim, so it looks rounded.
        WOOD * (1.3 - 1.4 * (over / RIM - 0.5).abs())
    } else {
        // Darker near the rim.
        FELT * (0.70 + 0.45 * (-over).min(1.2) / 1.2)
    };
    for body in bodies {
        let height = (body.center.y + HY).max(0.0);
        let x = point.x - (body.center.x - light.x / light.y * height);
        let z = point.z - (body.center.z - light.z / light.y * height);
        // Higher dice have a wider and weaker shadow.
        let radius = DIE_R * (1.0 + 0.35 * height);
        let near = 1.0 - (x * x + z * z).sqrt() / radius;
        if near > 0.0 {
            color *= 1.0 - (near * 2.0).min(1.0) * 0.65 / (1.0 + 0.5 * height);
        }
    }
    color
}

/// Draw the tray over `area`. `finished` shows the values and `zoom` (0 to 1)
/// moves the camera to the dice.
pub fn render(tray: &Tray, finished: bool, zoom: f32, area: Rect, buf: &mut Buffer) {
    if area.is_empty() {
        return;
    }
    let (cols, rows) = (f32::from(area.width), f32::from(area.height));
    let (width, height) = (area.width as usize * 2, area.height as usize * 2);
    let aspect = arena_aspect(cols, rows);
    let camera = camera(tray, aspect, zoom);
    let forward = (camera.target - camera.position).normalize();
    let right = forward.cross(camera.up).normalize();
    let up = right.cross(forward);
    let Projection::Perspective { fov_y, .. } = camera.projection;
    let tan = (fov_y / 2.0).tan();
    let light = Vec3::new(-0.45, 1.0, 0.40).normalize();
    let glow = tray.flash() * 0.25;
    let bodies: Vec<Body> = tray.dice.iter().map(|d| Body::new(d, finished)).collect();

    let mut pixels = vec![Vec3::ZERO; width * height];
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let (px, py) = (i % width, i / width);
        for sample in 0..SAMPLES {
            let x = (px as f32 + 0.5) / width as f32 * 2.0 - 1.0;
            let sub = (sample as f32 + 0.5) / SAMPLES as f32;
            let y = 1.0 - (py as f32 + sub) / height as f32 * 2.0;
            let ray = (forward + right * (x * tan * aspect) + up * (y * tan)).normalize();
            let color = bodies
                .iter()
                .filter_map(|b| b.hit(camera.position, ray, light))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map_or_else(
                    || table(camera.position, ray, &bodies, light),
                    |(_, color)| color,
                );
            *pixel += color.lerp(GOLD, glow);
        }
        *pixel /= SAMPLES as f32;
    }
    paint(tray, finished, &camera, pixels, area, buf);
}

/// Draw a picture from Bevy over `area`.
pub fn render_picture(
    tray: &Tray,
    finished: bool,
    picture: &Picture,
    area: Rect,
    buf: &mut Buffer,
) {
    if area.is_empty() {
        return;
    }
    let (width, height) = (area.width as usize * 2, area.height as usize * 2);
    let (from_width, from_height) = (picture.width as usize, picture.height as usize);
    // The source pixels of one pixel; at least one, and never past the edge.
    let span = |i: usize, count: usize, size: usize| {
        let start = (i * size / count).min(size - 1);
        start..((i + 1) * size / count).clamp(start + 1, size)
    };
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let (mut sum, mut count) = (Vec3::ZERO, 0.0);
            for row in span(y, height, from_height) {
                for col in span(x, width, from_width) {
                    let i = (row * from_width + col) * 3;
                    let [r, g, b] = [0, 1, 2].map(|c| f32::from(picture.rgb[i + c]));
                    sum += Vec3::new(r, g, b);
                    count += 255.0;
                }
            }
            pixels.push(sum / count);
        }
    }
    paint(tray, finished, &picture.camera, pixels, area, buf);
}

/// Put 2x2 pixels per cell on the screen, with the values and sparks on top.
fn paint(
    tray: &Tray,
    finished: bool,
    camera: &Camera,
    mut pixels: Vec<Vec3>,
    area: Rect,
    buf: &mut Buffer,
) {
    let (cols, rows) = (f32::from(area.width), f32::from(area.height));
    let width = area.width as usize * 2;
    let Projection::Perspective { fov_y, .. } = camera.projection;
    let tan = (fov_y / 2.0).tan();

    // The values: large digits when the die has room for them, else plain text.
    let mut labels = Vec::new();
    if finished {
        for die in &tray.dice {
            let Some((x, y)) = project_to_cell(camera, die.pos, cols, rows) else {
                continue;
            };
            let text = die.final_value.to_string();
            let away = (die.pos - camera.position).length();
            let radius = DIE_R / (away * tan) * rows / 2.0;
            // A digit is 5 pixels high (2.5 rows) and 3 square pixels wide.
            let widest = (radius * 0.72 / 1.25).min(radius * 1.6 / (text.len() as f32 * 2.0));
            // Slightly too large is still easier to read than plain text.
            let scale = if widest > 0.65 {
                widest.max(1.0) as usize
            } else {
                0
            };
            if scale > 0 {
                draw_digits(&mut pixels, width, (x * 2.0, y * 2.0), scale, &text, die);
            } else {
                labels.push((x, y, text, die));
            }
        }
    }

    for row in 0..area.height {
        for col in 0..area.width {
            let at = |dx: usize, dy: usize| {
                pixels[(row as usize * 2 + dy) * width + col as usize * 2 + dx]
            };
            let (symbol, fg, bg) = block([at(0, 0), at(1, 0), at(0, 1), at(1, 1)]);
            buf[(area.x + col, area.y + row)]
                .set_symbol(symbol)
                .set_style(Style::default().fg(rgb(fg)).bg(rgb(bg)));
        }
    }

    for (x, y, text, die) in labels {
        let start = (x - text.len() as f32 / 2.0).round();
        for (i, c) in text.chars().enumerate() {
            let (cx, cy) = (start + i as f32, y.floor());
            if cx < 0.0 || cy < 0.0 || cx >= cols || cy >= rows {
                continue;
            }
            buf[(area.x + cx as u16, area.y + cy as u16)]
                .set_char(c)
                .set_fg(rgb(ink(die)))
                .set_style(Style::default().add_modifier(Modifier::BOLD));
        }
    }

    sparks(tray, camera, area, buf);
}

pub fn sparks(tray: &Tray, camera: &Camera, area: Rect, buf: &mut Buffer) {
    let (cols, rows) = (f32::from(area.width), f32::from(area.height));
    // Sparks start at a die as tinhorn's own camera sees it.
    let spark_die = tray.crit_dice().chain(tray.fumble_dice()).next();
    let base = base_camera(tray, arena_aspect(cols, rows));
    let shift = spark_die.and_then(|die| {
        let (x, y) = project_to_cell(camera, die.pos, cols, rows)?;
        let (from_x, from_y) = project_to_cell(&base, die.pos, cols, rows)?;
        Some((x - from_x, y - from_y))
    });
    let (shift_x, shift_y) = shift.unwrap_or_default();
    for particle in &tray.particles {
        let (x, y) = (particle.x + shift_x, particle.y + shift_y);
        if x < 0.0 || y < 0.0 || x >= cols || y >= rows {
            continue;
        }
        let color = if particle.bright {
            GOLD
        } else {
            Vec3::splat(0.6)
        };
        buf[(area.x + x as u16, area.y + y as u16)]
            .set_char(particle.glyph)
            .set_fg(rgb(color * (1.0 - 0.7 * particle.fade())));
    }
}

/// Color of the number on a die. The best and worst face of a d20 stand out.
fn ink(die: &Die) -> Vec3 {
    match (die.kept, die.sides, die.final_value) {
        (false, ..) => Vec3::splat(0.55),
        (_, 20, 20) => GOLD,
        (_, 20, 1) => Vec3::new(0.05, 0.05, 0.05),
        _ => Vec3::ONE,
    }
}

fn draw_digits(
    pixels: &mut [Vec3],
    width: usize,
    center: (f32, f32),
    scale: usize,
    text: &str,
    die: &Die,
) {
    // A pixel is twice as high as wide, so digits are twice as many wide.
    let (unit_x, unit_y) = (scale * 2, scale);
    let digit_width = 4 * unit_x;
    let total = digit_width * text.len() - unit_x;
    let left = center.0 as i32 - total as i32 / 2;
    let top = (center.1 - 2.5 * unit_y as f32).round() as i32;
    let height = pixels.len() / width;
    for (n, digit) in text.chars().filter_map(|c| c.to_digit(10)).enumerate() {
        for y in 0..5 * unit_y {
            for x in 0..3 * unit_x {
                if DIGITS[digit as usize][y / unit_y] >> (2 - x / unit_x) & 1 == 0 {
                    continue;
                }
                let px = left + (n * digit_width + x) as i32;
                let py = top + y as i32;
                if (0..width as i32).contains(&px) && (0..height as i32).contains(&py) {
                    pixels[py as usize * width + px as usize] = ink(die);
                }
            }
        }
    }
}

/// The block character and two colors closest to 2x2 pixels, given as top left,
/// top right, bottom left, bottom right.
fn block(pixels: [Vec3; 4]) -> (&'static str, Vec3, Vec3) {
    // Bit n set: pixel n takes the foreground color.
    const SHAPES: [(&str, u8); 8] = [
        ("▀", 0b0011),
        ("▌", 0b0101),
        ("▘", 0b0001),
        ("▝", 0b0010),
        ("▖", 0b0100),
        ("▗", 0b1000),
        ("▚", 0b1001),
        (" ", 0b0000),
    ];
    let mut best = (f32::MAX, SHAPES[0].0, Vec3::ZERO, Vec3::ZERO);
    for (symbol, mask) in SHAPES {
        let mean = |wanted: bool| {
            let (sum, count) = pixels
                .iter()
                .enumerate()
                .filter(|(i, _)| (mask >> i & 1 == 1) == wanted)
                .fold((Vec3::ZERO, 0.0), |(sum, n), (_, p)| (sum + *p, n + 1.0));
            if count > 0.0 { sum / count } else { sum }
        };
        let (fg, bg) = (mean(true), mean(false));
        let error: f32 = pixels
            .iter()
            .enumerate()
            .map(|(i, p)| p.distance_squared(if mask >> i & 1 == 1 { fg } else { bg }))
            .sum();
        if error < best.0 {
            best = (error, symbol, fg, bg);
        }
    }
    (best.1, best.2, best.3)
}

fn rgb(color: Vec3) -> Color {
    let c = (color.clamp(Vec3::ZERO, Vec3::ONE) * 255.0).round();
    Color::Rgb(c.x as u8, c.y as u8, c.z as u8)
}
