//! Lets a fight play by itself and saves it as a video, to show the app without
//! anyone at the table.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command as Program, Stdio};
use std::time::Duration;

use adventure_table::{Command, Phase, Side, Square, Target, plan};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::time::TimeUpdateStrategy;

use crate::Stage;
use crate::board::{SQUARE, place};
use crate::camera::{Orbit, View};
use crate::roster;
use crate::table::{Pointed, Table, Tool};

const RATE: u32 = 30;
/// A fight that takes longer is cut off, in seconds.
const LONGEST: f32 = 110.0;

/// There while a video is made: nobody else uses the pointer then.
#[derive(Resource)]
pub struct Filming;

pub struct Film {
    file: PathBuf,
}

impl Film {
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }
}

impl Plugin for Film {
    fn build(&self, app: &mut App) {
        app.insert_resource(Filming)
            // Every picture is the same time after the last, however long it takes.
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                Duration::from_secs(1) / RATE,
            ))
            .insert_resource(Reel {
                file: self.file.clone(),
                encoder: None,
                taken: 0,
                written: 0,
                waiting: BTreeMap::new(),
            })
            .init_resource::<Script>()
            .add_systems(OnEnter(Stage::Table), write_script)
            .add_systems(
                Update,
                (direct, shoot).chain().run_if(in_state(Stage::Table)),
            );
    }
}

enum Step {
    Wait(f32),
    See(View),
    Take(Tool),
    Point(Option<Square>),
    Run(Command),
    /// Both sides fight until one has won.
    Fight,
    Cut,
}

#[derive(Resource, Default)]
struct Script {
    steps: std::collections::VecDeque<Step>,
    wait: f32,
    /// Radians a second.
    drift: f32,
    time: f32,
    over: bool,
}

fn write_script(mut script: ResMut<Script>, mut orbit: ResMut<Orbit>, table: Res<Table>) {
    let map = &table.battle().map;
    let middle = Vec3::new(map.width as f32 - 1.0, 0.0, map.height as f32 - 1.0) * SQUARE / 2.0;
    let view = |focus: Vec3, yaw, pitch, distance| View {
        focus,
        yaw,
        pitch,
        distance,
    };
    orbit.want = view(middle, -0.5, 0.72, 40.0);
    script.drift = 0.10;
    let extra = roster::everyone()
        .iter()
        .position(|s| s.look == "Skeleton_Minion")
        .unwrap_or(0);
    // Where there is room for one more.
    let battle = table.battle();
    let free: Vec<_> = map
        .foes_start
        .iter()
        .flat_map(|s| [Square::new(s.x + 1, s.y + 1), Square::new(s.x - 1, s.y)])
        .filter(|s| map.is_open(*s) && battle.unit_at(*s).is_none())
        .take(1)
        .collect();
    let mut steps = vec![
        // The first pictures lack models that still load.
        Step::Wait(4.0),
        Step::See(view(middle, 0.55, 0.88, 31.0)),
        Step::Wait(1.0),
        Step::Take(Tool::Place(extra)),
        Step::Wait(0.5),
    ];
    for at in free {
        steps.extend([
            Step::Point(Some(Square::new(at.x + 1, at.y + 1))),
            Step::Wait(0.25),
            Step::Point(Some(at)),
            Step::Wait(0.45),
            Step::Run(Command::Place {
                sheet: roster::everyone()[extra].clone(),
                at,
            }),
            Step::Wait(0.6),
        ]);
    }
    steps.extend([
        Step::Point(None),
        Step::Take(Tool::Walk),
        Step::Run(Command::Start),
        Step::Fight,
        Step::Wait(3.0),
        Step::Cut,
    ]);
    script.steps = steps.into();
}

#[allow(clippy::too_many_arguments)]
fn direct(
    mut script: ResMut<Script>,
    mut table: ResMut<Table>,
    mut tool: ResMut<Tool>,
    mut pointed: ResMut<Pointed>,
    mut orbit: ResMut<Orbit>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();
    script.time += dt;
    orbit.want.yaw += script.drift * dt;
    script.wait -= dt;
    if script.over || script.wait > 0.0 || !table.is_calm() {
        return;
    }
    if script.time > LONGEST {
        script.over = true;
        return;
    }
    let Some(step) = script.steps.pop_front() else {
        return;
    };
    match step {
        Step::Wait(seconds) => script.wait = seconds,
        Step::See(view) => orbit.want = view,
        Step::Take(new) => *tool = new,
        Step::Point(at) => {
            pointed.set_if_neq(Pointed(at));
        }
        Step::Run(command) => {
            if !table.run(command) {
                table.run(Command::EndTurn);
            }
        }
        Step::Cut => script.over = true,
        Step::Fight => {
            let battle = table.battle();
            let Some(me) = battle.active().filter(|_| battle.phase == Phase::Fight) else {
                orbit.want.distance = 24.0;
                return;
            };
            script.steps.push_front(Step::Fight);
            let command = plan(battle);
            let here = place(&battle.map, me.at);
            let mut before = vec![Step::Wait(0.25)];
            let mine = me.sheet.side == Side::Party;
            let there = match &command {
                Command::Walk(at) => Some(*at),
                Command::Use { ability, target } => {
                    before.push(Step::Take(Tool::Aim(*ability)));
                    match target {
                        Target::Square(at) => Some(*at),
                        Target::Unit(unit) => battle.unit(*unit).map(|u| u.at),
                    }
                }
                _ => None,
            };
            if let Some(at) = there {
                let there = place(&battle.map, at);
                orbit.want.focus = here.lerp(there, 0.5);
                orbit.want.distance = (here.distance(there) * 1.15 + 11.0).clamp(15.0, 27.0);
                orbit.want.pitch = 0.74;
                before.extend([
                    Step::Point(Some(at)),
                    Step::Wait(if mine { 0.65 } else { 0.35 }),
                ]);
            }
            before.extend([
                Step::Run(command),
                Step::Point(None),
                Step::Take(Tool::Walk),
            ]);
            for step in before.into_iter().rev() {
                script.steps.push_front(step);
            }
        }
    }
}

/// The pictures on their way to the video.
#[derive(Resource)]
struct Reel {
    file: PathBuf,
    encoder: Option<Child>,
    taken: u32,
    written: u32,
    waiting: BTreeMap<u32, Vec<u8>>,
}

fn shoot(
    mut commands: Commands,
    mut reel: ResMut<Reel>,
    script: Res<Script>,
    mut exit: MessageWriter<AppExit>,
) {
    if script.over {
        if reel.written == reel.taken
            && let Some(mut encoder) = reel.encoder.take()
        {
            drop(encoder.stdin.take());
            let done = encoder.wait().is_ok_and(|status| status.success());
            exit.write(if done {
                AppExit::Success
            } else {
                AppExit::error()
            });
        }
        return;
    }
    // The first seconds only load things.
    if script.time < 3.0 {
        return;
    }
    let number = reel.taken;
    reel.taken += 1;
    commands.spawn(Screenshot::primary_window()).observe(
        move |shot: On<ScreenshotCaptured>,
              mut reel: ResMut<Reel>,
              mut exit: MessageWriter<AppExit>| {
            let result = shot
                .image
                .clone()
                .try_into_dynamic()
                .map_err(|error| error.to_string())
                .and_then(|image| {
                    let image = image.into_rgb8();
                    let size = image.dimensions();
                    reel.waiting.insert(number, image.into_raw());
                    reel.write(size).map_err(|error| error.to_string())
                });
            if let Err(error) = result {
                error!("cannot make the video: {error}");
                exit.write(AppExit::error());
            }
        },
    );
}

impl Reel {
    /// Hands over the pictures that are next.
    fn write(&mut self, (width, height): (u32, u32)) -> std::io::Result<()> {
        while let Some(picture) = self.waiting.remove(&self.written) {
            if self.encoder.is_none() {
                self.encoder = Some(
                    Program::new("ffmpeg")
                        .args([
                            "-loglevel",
                            "error",
                            "-y",
                            "-f",
                            "rawvideo",
                            "-pix_fmt",
                            "rgb24",
                        ])
                        .args(["-s", &format!("{width}x{height}"), "-r", &RATE.to_string()])
                        .args(["-i", "-", "-pix_fmt", "yuv420p", "-crf", "21"])
                        .args(["-movflags", "+faststart"])
                        .arg(&self.file)
                        .stdin(Stdio::piped())
                        .spawn()?,
                );
            }
            if let Some(pipe) = self.encoder.as_mut().and_then(|e| e.stdin.as_mut()) {
                pipe.write_all(&picture)?;
            }
            self.written += 1;
        }
        Ok(())
    }
}
