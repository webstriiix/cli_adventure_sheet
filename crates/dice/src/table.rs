//! Dice that roll over the whole app and bounce off the edges of the screen.
//!
//! `tinhorn-core` decides what is rolled, but its tray has a fixed size, so the
//! throw is simulated here. It is simulated in full before the first frame: the
//! app then only plays it back, and knows from the start how each die ends up.

use glam::{Quat, Vec2, Vec3};
use rapier3d::prelude::*;
use tinhorn_core::app::Die;
use tinhorn_core::dice_geom::mesh_for;

use crate::shape::Shape;
use crate::{Piece, pieces};

/// Seconds between two steps of a throw.
pub const STEP: f32 = 1.0 / 60.0;
/// A throw is cut off after this many steps.
const MAX_STEPS: usize = 60 * 6;
/// Throws tried until every die lies flat on the table by itself.
const TRIES: u64 = 8;
/// The physics runs this often per step, so that fast dice do not sink into the
/// walls.
const SUBSTEPS: usize = 4;
/// Steps in which a die that leans on something is laid flat.
const LAY_FLAT: usize = 12;
/// Height of the eye above the table, in half screen heights.
const EYE: f32 = 9.0;
/// Speed of a throw, in half screen widths per second.
const SPEED: f32 = 5.5;

/// The screen that the dice roll over. Everything is measured in pixels, except
/// that positions on the table use the radius of a die as their unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    pub size: Vec2,
    /// Part of the screen that the dice go around: its top left corner and size.
    /// It has to lie in the bottom right corner. Without a size there is none.
    pub panel: (Vec2, Vec2),
    /// How much larger than normal a few dice may be. Many dice need the room.
    pub largest: f32,
}

impl Surface {
    /// Radius of a die on the table. Many dice are smaller.
    fn radius(&self, dice: usize) -> f32 {
        let normal = if self.size.x < self.size.y {
            // A phone, which is held closer.
            self.size.x * 0.1
        } else {
            (self.size.y * 0.085).min(self.size.x * 0.055)
        };
        normal * (8.0 / dice.max(1) as f32).sqrt().min(self.largest)
    }
}

/// Where a die is on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// Center in pixels.
    pub center: Vec2,
    /// Radius in pixels, larger the closer the die is to the eye.
    pub radius: f32,
    /// Height of the center above the table, in radii of a die on it.
    pub height: f32,
    /// As seen from the eye, which looks straight down only at the middle.
    pub rotation: Quat,
}

type Pose = (Vec3, Quat);

pub struct Throw {
    surface: Surface,
    radius: f32,
    /// Every step from the start until all dice rest. Dice that are not on the
    /// table yet are left out.
    steps: Vec<Vec<Pose>>,
    turns: Vec<Quat>,
    time: f32,
}

impl Throw {
    /// Throw the pieces of `dice`, of which all after the first `thrown` appear once the ones
    /// before them rest.
    pub fn new(dice: &[Die], thrown: usize, surface: Surface, seed: u64) -> Self {
        let dice: Vec<Piece> = pieces(dice).collect();
        let thrown = dice.iter().filter(|piece| piece.die < thrown).count();
        let dice = dice.as_slice();
        let radius = surface.radius(dice.len());
        let mut best: Option<(usize, Vec<Vec<Pose>>)> = None;
        for attempt in 0..TRIES {
            let steps = simulate(dice, thrown, surface, radius, seed.wrapping_add(attempt));
            let rest = steps.last().map(Vec::as_slice).unwrap_or_default();
            let bad = dice
                .iter()
                .zip(rest)
                .filter(|(die, pose)| !lies_flat(die, pose))
                .count();
            if best.as_ref().is_none_or(|(fewest, _)| bad < *fewest) {
                best = Some((bad, steps));
            }
            if bad == 0 {
                break;
            }
        }
        let mut steps = best.map(|(_, steps)| steps).unwrap_or_default();
        drop_wobble(&mut steps);
        lay_flat(dice, &mut steps);
        let rest = steps.last().map(Vec::as_slice).unwrap_or_default();
        let turns = dice
            .iter()
            .zip(rest)
            .map(|(piece, (_, rotation))| Shape::get(piece.kind).turn(piece.value, *rotation))
            .collect();
        Self {
            surface,
            radius,
            steps,
            turns,
            time: 0.0,
        }
    }

    pub fn advance(&mut self, dt: f32) {
        self.time += dt;
    }

    pub fn skip(&mut self) {
        self.time = f32::MAX;
    }

    pub fn finished(&self) -> bool {
        self.time >= self.steps.len().saturating_sub(1) as f32 * STEP
    }

    /// Radius of the largest die that `spots` can return.
    pub fn largest(&self) -> f32 {
        let high = self.steps.iter().flatten().map(|(p, _)| p.y);
        let high = high.fold(1.0, f32::max);
        self.radius * magnify(high, eye(self.surface, self.radius))
    }

    /// The dice on the table now, on a screen of `size` pixels.
    pub fn spots(&self, size: Vec2) -> Vec<Spot> {
        let Some(last) = self.steps.len().checked_sub(1) else {
            return Vec::new();
        };
        let at = (self.time / STEP).min(last as f32);
        let (from, part) = (at as usize, at.fract());
        let to = (from + 1).min(last);
        // Only different from 1 after the window changed its size.
        let stretch = size / self.surface.size;
        self.steps[from]
            .iter()
            .zip(&self.steps[to])
            .zip(&self.turns)
            .map(|((a, b), turn)| {
                let pose = (a.0.lerp(b.0, part), a.1.slerp(b.1, part));
                let spot = self.spot(pose, *turn);
                Spot {
                    center: spot.center * stretch,
                    ..spot
                }
            })
            .collect()
    }

    /// The dice in every step, for a screen that plays the throw back itself.
    /// Dice that are not on the table yet are left out at the end.
    pub fn frames(&self) -> impl Iterator<Item = Vec<Spot>> {
        self.steps.iter().map(|step| {
            let dice = step.iter().zip(&self.turns);
            dice.map(|(pose, turn)| self.spot(*pose, *turn)).collect()
        })
    }

    fn spot(&self, (position, rotation): Pose, turn: Quat) -> Spot {
        let eye = eye(self.surface, self.radius);
        let magnify = magnify(position.y, eye);
        let flat = Vec2::new(position.x, position.z) * magnify * self.radius;
        let ray = (position - Vec3::Y * eye).normalize();
        Spot {
            center: self.surface.size / 2.0 + flat,
            radius: self.radius * magnify,
            height: position.y,
            rotation: Quat::from_rotation_arc(ray, Vec3::NEG_Y) * rotation * turn,
        }
    }
}

/// Height of the eye above the table, in radii.
fn eye(surface: Surface, radius: f32) -> f32 {
    surface.size.y / 2.0 / radius * EYE
}

/// How much larger something at `height` looks than at the center of a die on the
/// table.
fn magnify(height: f32, eye: f32) -> f32 {
    (eye - 1.0) / (eye - height)
}

/// Whether the top of a die that came to rest can be read.
fn lies_flat(piece: &Piece, (position, rotation): &Pose) -> bool {
    // A d10 is drawn flat however it lies.
    let flat = piece.kind.sides() == 10 || Shape::get(piece.kind).on_top(*rotation).1 > 0.995;
    flat && position.y < 1.05
}

/// Leave out the end, in which the dice move too little to see, so that the result
/// does not come late.
fn drop_wobble(steps: &mut Vec<Vec<Pose>>) {
    let Some(rest) = steps.pop() else { return };
    let close = |a: &Pose, b: &Pose| a.0.distance(b.0) < 0.03 && a.1.angle_between(b.1) < 0.03;
    while steps.last().is_some_and(|step| {
        step.len() == rest.len() && step.iter().zip(&rest).all(|(a, b)| close(a, b))
    }) {
        steps.pop();
    }
    steps.push(rest);
}

/// Turn dice that lean on another one or on a wall until they can be read.
fn lay_flat(dice: &[Piece], steps: &mut Vec<Vec<Pose>>) {
    let Some(rest) = steps.last().cloned() else {
        return;
    };
    let flat: Vec<Quat> = dice
        .iter()
        .zip(&rest)
        .map(|(piece, (_, rotation))| Shape::get(piece.kind).flat(*rotation))
        .collect();
    let count = if rest
        .iter()
        .zip(&flat)
        .all(|(a, b)| a.1.dot(*b).abs() > 0.9999)
    {
        1
    } else {
        LAY_FLAT
    };
    for step in 1..=count {
        let part = step as f32 / count as f32;
        let turned = rest.iter().zip(&flat);
        steps.push(turned.map(|(a, b)| (a.0, a.1.slerp(*b, part))).collect());
    }
}

/// A small random number generator, so that a seed always throws the same way.
struct Rng(u64);

impl Rng {
    /// From `low` to `high`.
    fn range(&mut self, low: f32, high: f32) -> f32 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        low + (high - low) * ((z >> 40) as f32 / (1u64 << 24) as f32)
    }

    fn spin(&mut self) -> Vec3 {
        Vec3::from_array([(); 3].map(|()| self.range(-20.0, 20.0)))
    }
}

/// The walls and dice, with the radius of a die as the unit of length.
struct World {
    bodies: RigidBodySet,
    colliders: ColliderSet,
    pipeline: PhysicsPipeline,
    islands: IslandManager,
    broad_phase: DefaultBroadPhase,
    narrow_phase: NarrowPhase,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    ccd: CCDSolver,
    dice: Vec<RigidBodyHandle>,
}

impl World {
    fn new(half: Vec2, eye: f32, panel: Option<Vec2>) -> Self {
        let mut colliders = ColliderSet::new();
        let mut wall = |normal: Vec3, point: Vec3, bounce: f32, friction: f32| {
            colliders.insert(
                ColliderBuilder::new(SharedShape::halfspace(normal.normalize()))
                    .translation(point)
                    .restitution(bounce)
                    .restitution_combine_rule(CoefficientCombineRule::Max)
                    .friction(friction)
                    .build(),
            );
        };
        wall(Vec3::Y, Vec3::ZERO, 0.4, 0.55);
        // The walls lean in to the eye, so that at any height a die touches them
        // just when it touches the edge of the screen.
        let top = Vec3::Y * eye;
        for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let edge = Vec3::new(x * half.x, 1.0, z * half.y);
            let along = Vec3::new(z, 0.0, x);
            let mut normal = (top - edge).cross(along).normalize();
            if normal.dot(edge - Vec3::Y) > 0.0 {
                normal = -normal;
            }
            wall(normal, edge, 0.9, 0.1);
        }
        if let Some(corner) = panel {
            // A block from its corner to beyond the walls, leaning the same way.
            let high = eye * 0.6;
            let mut points = Vec::new();
            for y in [0.0, high] {
                let shrink = (eye - y) / (eye - 1.0);
                for x in [corner.x, half.x * 1.5] {
                    for z in [corner.y, half.y * 1.5] {
                        points.push(Vec3::new(x * shrink, y, z * shrink));
                    }
                }
            }
            if let Some(block) = ColliderBuilder::convex_hull(&points) {
                colliders.insert(block.restitution(0.9).friction(0.1).build());
            }
        }
        Self {
            bodies: RigidBodySet::new(),
            colliders,
            pipeline: PhysicsPipeline::new(),
            islands: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            ccd: CCDSolver::new(),
            dice: Vec::new(),
        }
    }

    fn throw(&mut self, sides: u32, position: Vec3, speed: Vec3, spin: Vec3) {
        let mut body = RigidBodyBuilder::dynamic()
            .translation(position)
            .linvel(speed)
            .angvel(spin)
            .linear_damping(0.25)
            .angular_damping(0.45)
            .build();
        let activation = body.activation_mut();
        activation.time_until_sleep = 0.2;
        activation.normalized_linear_threshold = 1.2;
        activation.angular_threshold = 0.9;
        let body = self.bodies.insert(body);
        let points: Vec<Vec3> = mesh_for(sides)
            .vertices
            .iter()
            .map(|v| v.position)
            .collect();
        let collider = ColliderBuilder::convex_hull(&points)
            .unwrap_or_else(|| ColliderBuilder::ball(1.0))
            .restitution(0.35)
            .friction(0.8);
        self.colliders
            .insert_with_parent(collider, body, &mut self.bodies);
        self.dice.push(body);
    }

    fn step(&mut self) {
        let params = IntegrationParameters {
            dt: STEP / SUBSTEPS as f32,
            ..Default::default()
        };
        for _ in 0..SUBSTEPS {
            self.pipeline.step(
                Vec3::new(0.0, -42.0, 0.0),
                &params,
                &mut self.islands,
                &mut self.broad_phase,
                &mut self.narrow_phase,
                &mut self.bodies,
                &mut self.colliders,
                &mut self.impulse_joints,
                &mut self.multibody_joints,
                &mut self.ccd,
                &(),
                &(),
            );
        }
    }

    fn poses(&self) -> Vec<Pose> {
        let bodies = self.dice.iter().map(|die| &self.bodies[*die]);
        bodies.map(|b| (b.translation(), *b.rotation())).collect()
    }

    fn at_rest(&self) -> bool {
        self.dice.iter().all(|die| self.bodies[*die].is_sleeping())
    }
}

fn simulate(
    dice: &[Piece],
    thrown: usize,
    surface: Surface,
    radius: f32,
    seed: u64,
) -> Vec<Vec<Pose>> {
    let mut rng = Rng(seed);
    let half = surface.size / 2.0 / radius;
    let (corner, panel) = surface.panel;
    let panel = (panel.min_element() > 0.0).then(|| (corner - surface.size / 2.0) / radius);
    let eye = eye(surface, radius);
    let mut world = World::new(half, eye, panel);

    // From the bottom left, where nothing is in the way.
    let speed = half.x * SPEED;
    let rows = ((half.y * 1.2 / 2.1) as usize).max(1);
    for (i, die) in dice.iter().take(thrown).enumerate() {
        let (row, layer) = (i % rows, i / rows);
        let position = Vec3::new(
            -half.x * 0.9 + 1.5 + (layer / 3) as f32 * 2.1,
            1.6 + (layer % 3) as f32 * 2.1,
            half.y * 0.85 - 1.5 - row as f32 * 2.1,
        );
        let direction = Vec3::new(
            1.0,
            rng.range(0.0, 0.12),
            -rng.range(0.25, 0.95) * half.y / half.x * 1.4,
        );
        let speed = direction * speed * rng.range(0.8, 1.15);
        let spin = rng.spin();
        world.throw(die.kind.sides(), position, speed, spin);
    }

    let mut waiting = dice.iter().skip(thrown);
    let mut steps = vec![world.poses()];
    let mut limit = MAX_STEPS;
    while steps.len() < limit {
        world.step();
        if world.at_rest() {
            let Some(die) = waiting.next() else {
                steps.push(world.poses());
                break;
            };
            let position = Vec3::new(-half.x * 0.8, 2.0, rng.range(-0.5, 0.5) * half.y);
            let speed = Vec3::new(speed, 0.0, rng.range(-0.5, 0.5) * half.y * SPEED);
            let spin = rng.spin();
            world.throw(die.kind.sides(), position, speed, spin);
            limit = steps.len() + MAX_STEPS;
        }
        steps.push(world.poses());
    }
    // Dice that are still waiting would never show.
    for die in waiting {
        let position = Vec3::new(-half.x * 0.8, 2.0, 0.0);
        world.throw(die.kind.sides(), position, Vec3::ZERO, Vec3::ZERO);
        steps.push(world.poses());
    }
    steps
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;
