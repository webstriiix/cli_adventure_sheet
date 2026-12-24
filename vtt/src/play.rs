//! Shows what happened, one event after the other.

use adventure_table::{Event, Kind, Side, UnitId, plan};
use bevy::prelude::*;

use crate::Stage;
use crate::board::place;
use crate::camera::Orbit;
use crate::film::Filming;
use crate::hud::{Banner, Float};
use crate::minis::{self, Clip, Mini};
use crate::sparks::Spark;
use crate::table::{Table, Tool};

/// Seconds for one square.
const STRIDE: f32 = 0.24;
/// Where the chest of a creature is.
const CHEST: Vec3 = Vec3::new(0.0, 1.3, 0.0);

pub const PARTY: Color = Color::srgb(0.36, 0.68, 1.0);
pub const FOES: Color = Color::srgb(1.0, 0.36, 0.30);
const GOOD: Color = Color::srgb(0.55, 0.95, 0.60);
const PALE: Color = Color::srgb(0.85, 0.87, 0.92);
const GOLD: Color = Color::srgb(1.0, 0.80, 0.35);

pub fn side_color(side: Side) -> Color {
    match side {
        Side::Party => PARTY,
        Side::Foes => FOES,
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Scene>()
        .add_systems(Update, (show, foes).chain().run_if(in_state(Stage::Table)));
}

/// The event being shown.
#[derive(Resource, Default)]
struct Scene {
    event: Option<Event>,
    /// Seconds since it began, and how long it takes.
    time: f32,
    length: f32,
    /// Whether the moment in the middle has come.
    struck: bool,
    /// The way of someone who walks, from where they stood.
    way: Vec<Vec3>,
}

#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    mut scene: ResMut<Scene>,
    mut table: ResMut<Table>,
    mut tool: ResMut<Tool>,
    mut minis: Minis,
    mut orbit: ResMut<Orbit>,
    assets: Res<AssetServer>,
    filming: Option<Res<Filming>>,
    time: Res<Time>,
) {
    let mut left = time.delta_secs();
    // More than one can fit into a frame: some take no time.
    loop {
        if scene.event.is_none() {
            let Some(event) = table.coming.front().cloned() else {
                return;
            };
            *scene = Scene::default();
            begin(
                &mut Show {
                    commands: &mut commands,
                    scene: &mut scene,
                    table: &table,
                    tool: &mut tool,
                    minis: &mut minis,
                    orbit: &mut orbit,
                    assets: &assets,
                    filmed: filming.is_some(),
                },
                &event,
            );
            scene.event = Some(event);
        }
        scene.time += left;
        let mut show = Show {
            commands: &mut commands,
            scene: &mut scene,
            table: &table,
            tool: &mut tool,
            minis: &mut minis,
            orbit: &mut orbit,
            assets: &assets,
            filmed: filming.is_some(),
        };
        let event = show.scene.event.clone();
        if let Some(event) = &event {
            during(&mut show, event);
        }
        if scene.time < scene.length {
            return;
        }
        left = scene.time - scene.length;
        scene.event = None;
        // Taken out only now, so that the table counts as busy until here.
        table.coming.pop_front();
    }
}

type Minis<'w, 's> = Query<'w, 's, (Entity, &'static mut Mini, &'static mut Transform)>;

struct Show<'a, 'w, 's, 'v, 't> {
    commands: &'a mut Commands<'w, 's>,
    scene: &'a mut Scene,
    table: &'a Table,
    tool: &'a mut Tool,
    minis: &'a mut Minis<'v, 't>,
    orbit: &'a mut Orbit,
    assets: &'a AssetServer,
    filmed: bool,
}

impl Show<'_, '_, '_, '_, '_> {
    fn change<R>(
        &mut self,
        unit: UnitId,
        f: impl FnOnce(&mut Mini, &mut Transform) -> R,
    ) -> Option<R> {
        let (_, mut mini, mut transform) = self
            .minis
            .iter_mut()
            .find(|(_, mini, _)| mini.unit == unit)?;
        Some(f(&mut mini, &mut transform))
    }

    fn position(&mut self, unit: UnitId) -> Vec3 {
        self.change(unit, |_, t| t.translation).unwrap_or_default()
    }

    fn float(&mut self, unit: UnitId, text: impl Into<String>, color: Color, big: bool) {
        let at = self.position(unit) + Vec3::Y * 2.7;
        self.commands.spawn(Float::bundle(text, at, color, big));
    }

    fn ability(&self, by: UnitId, index: usize) -> Option<(Kind, String)> {
        let ability = self.table.battle().unit(by)?.sheet.abilities.get(index)?;
        Some((ability.kind, ability.name.clone()))
    }
}

fn begin(show: &mut Show, event: &Event) {
    let map = &show.table.battle().map;
    show.scene.length = match event {
        Event::Placed(unit) => {
            let at = place(map, unit.at);
            // Towards the middle of the map.
            let middle = Vec3::new(map.width as f32, 0.0, map.height as f32);
            let way = middle - at;
            minis::spawn(show.commands, show.assets, unit, at, way.x.atan2(way.z));
            0.0
        }
        Event::Put { unit, at } => {
            let to = place(map, *at);
            show.change(*unit, |_, t| t.translation = to);
            0.0
        }
        Event::Removed(unit) => {
            if let Some((entity, ..)) = show.minis.iter().find(|(_, mini, _)| mini.unit == *unit) {
                show.commands.entity(entity).despawn();
            }
            0.0
        }
        Event::Started { .. } => {
            show.commands
                .insert_resource(Banner::new("Roll for initiative", GOLD));
            1.4
        }
        Event::TurnBegan { unit, .. } => {
            *show.tool = Tool::Walk;
            let at = show.position(*unit);
            if !show.filmed {
                show.orbit.look_at(at);
            }
            0.45
        }
        Event::Walked { unit, path } => {
            let mut way = vec![show.position(*unit)];
            way.extend(path.iter().map(|at| place(map, *at)));
            show.scene.way = way;
            show.change(*unit, |mini, _| mini.play(Clip::Run));
            path.len() as f32 * STRIDE
        }
        Event::Dashed(unit) => {
            show.float(*unit, "Dash", GOLD, false);
            0.4
        }
        Event::Disengaged(unit) => {
            show.float(*unit, "Disengage", GOLD, false);
            0.4
        }
        Event::Attacked {
            by,
            ability,
            target,
            opportunity,
            ..
        } => {
            let Some((kind, _)) = show.ability(*by, *ability) else {
                return;
            };
            let (from, to) = (show.position(*by), show.position(*target));
            show.change(*by, |mini, _| {
                mini.face(from, to);
                mini.attack(kind);
            });
            show.change(*target, |mini, _| {
                mini.face(to, from);
                if *opportunity {
                    mini.play(Clip::Idle);
                }
            });
            if *opportunity {
                show.float(*by, "Opportunity!", GOLD, false);
            }
            match kind {
                Kind::Melee { .. } => 0.62,
                _ => 0.9,
            }
        }
        Event::Burst { by, ability, at } => {
            let from = show.position(*by);
            let to = place(map, *at);
            let kind = show.ability(*by, *ability).map(|(kind, _)| kind);
            show.change(*by, |mini, _| {
                mini.face(from, to);
                if let Some(kind) = kind {
                    mini.attack(kind);
                }
            });
            show.commands.spawn(Spark::gather(from + Vec3::Y * 2.9));
            1.35
        }
        Event::Saved {
            unit,
            success,
            total,
            ..
        } => {
            let (word, color) = if *success {
                ("Saved", GOOD)
            } else {
                ("Failed", PALE)
            };
            show.float(*unit, format!("{word} ({total})"), color, false);
            0.12
        }
        Event::Hurt { unit, damage, hp } => {
            let at = show.position(*unit);
            show.change(*unit, |mini, _| {
                mini.hp = *hp;
                mini.play(Clip::Hurt);
            });
            show.commands.spawn(Float::bundle(
                format!("-{damage}"),
                at + Vec3::Y * 4.0,
                Color::srgb(1.0, 0.42, 0.30),
                true,
            ));
            show.commands.spawn(Spark::hit(at + CHEST));
            show.orbit.shake = show.orbit.shake.max(0.45);
            // The next one after an explosion comes at almost the same time.
            if matches!(show.table.coming.get(1), Some(Event::Saved { .. })) {
                0.1
            } else {
                0.55
            }
        }
        Event::Fell(unit) => {
            show.change(*unit, |mini, _| mini.play(Clip::Fall));
            if matches!(show.table.coming.get(1), Some(Event::Saved { .. })) {
                0.1
            } else {
                0.7
            }
        }
        Event::Won(side) => {
            let winners: Vec<_> = show
                .table
                .battle()
                .units
                .iter()
                .filter(|u| u.is_up() && u.sheet.side == *side)
                .map(|u| u.id)
                .collect();
            for unit in winners {
                show.change(unit, |mini, _| mini.play(Clip::Cheer));
            }
            let text = if *side == Side::Party {
                "Victory"
            } else {
                "Defeat"
            };
            show.commands
                .insert_resource(Banner::lasting(text, side_color(*side)));
            1.0
        }
    };
}

/// What changes while an event is shown.
fn during(show: &mut Show, event: &Event) {
    let (time, length) = (show.scene.time, show.scene.length);
    match event {
        Event::Walked { unit, .. } => {
            let way = std::mem::take(&mut show.scene.way);
            let steps = way.len().saturating_sub(1);
            let done = (time / STRIDE).min(steps as f32);
            let step = (done as usize).min(steps.saturating_sub(1));
            if steps > 0 {
                let (from, to) = (way[step], way[step + 1]);
                show.change(*unit, |mini, transform| {
                    transform.translation = from.lerp(to, done - step as f32);
                    mini.face(from, to);
                });
            }
            show.scene.way = way;
            if time >= length && !matches!(show.table.coming.get(1), Some(Event::Walked { .. })) {
                show.change(*unit, |mini, _| mini.play(Clip::Idle));
            }
        }
        Event::Attacked {
            by,
            ability,
            target,
            total,
            ac,
            hit,
            critical,
            ..
        } => {
            let Some((kind, name)) = show.ability(*by, *ability) else {
                return;
            };
            let far = matches!(kind, Kind::Ranged { .. });
            let launch = 0.45;
            if far && !show.scene.struck && time >= launch {
                show.scene.struck = true;
                let from = show.position(*by) + CHEST;
                let mut to = show.position(*target) + CHEST;
                if !hit {
                    to += Vec3::new(0.5, 0.9, 0.5);
                }
                show.commands
                    .spawn(Spark::missile(&name, from, to, length - launch));
            }
            if time >= length {
                let (text, color) = match (critical, hit) {
                    (true, _) => (format!("Critical! {total}"), GOLD),
                    (_, true) => (format!("{total} hits AC {ac}"), PALE),
                    _ => (format!("Miss, {total} vs {ac}"), PALE),
                };
                show.float(*target, text, color, *critical);
                if !hit {
                    show.change(*target, |mini, _| mini.play(Clip::Dodge));
                }
            }
        }
        Event::Burst { by, ability, at } if time >= length => {
            let radius = match show.ability(*by, *ability) {
                Some((Kind::Burst { radius, .. }, _)) => radius as f32 / 5.0 + 0.5,
                _ => 1.0,
            };
            let at = place(&show.table.battle().map, *at);
            show.commands.spawn(Spark::blast(
                at + Vec3::Y * 0.4,
                radius * crate::board::SQUARE,
            ));
            show.orbit.shake = 1.0;
        }
        _ => {}
    }
}

/// Lets the app play the foes, when everyone has seen what happened before.
fn foes(
    mut table: ResMut<Table>,
    filming: Option<Res<Filming>>,
    time: Res<Time>,
    mut wait: Local<f32>,
) {
    let foe = table
        .battle()
        .active()
        .is_some_and(|u| u.sheet.side == Side::Foes);
    if !foe || !table.plays_foes || !table.is_calm() || filming.is_some() {
        *wait = 0.0;
        return;
    }
    *wait += time.delta_secs();
    if *wait > 0.35 {
        *wait = 0.0;
        let next = plan(table.battle());
        if !table.run(next) {
            table.run(adventure_table::Command::EndTurn);
        }
    }
}
