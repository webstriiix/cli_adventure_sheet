//! The creatures on the board and how they move.

use std::collections::HashMap;
use std::time::Duration;

use adventure_table::{Kind, Unit, UnitId};
use bevy::gltf::GltfAssetLabel;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::Stage;
use crate::roster;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, load)
        .add_systems(Update, get_ready.run_if(in_state(Stage::Loading)))
        .add_systems(Update, (turn, animate).run_if(in_state(Stage::Table)))
        .add_observer(dress);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clip {
    Idle,
    Run,
    Slash,
    Cleave,
    Daggers,
    Shoot,
    Bolt,
    Cast,
    Hurt,
    Dodge,
    Fall,
    Cheer,
}

/// The names in the model files, in the order of [`Clip`].
const CLIPS: [&str; 12] = [
    "Idle",
    "Running_A",
    "1H_Melee_Attack_Slice_Diagonal",
    "2H_Melee_Attack_Slice",
    "Dualwield_Melee_Attack_Slice",
    "2H_Ranged_Shoot",
    "Spellcast_Shoot",
    "Spellcast_Raise",
    "Hit_A",
    "Dodge_Backward",
    "Death_A",
    "Cheer",
];

/// What a creature holds. The models of the adventurers come with everything they
/// could hold at once, those of the skeletons with nothing.
struct Gear {
    /// Part of the model, for attacks up close and from afar.
    near: &'static [&'static str],
    far: &'static [&'static str],
    /// Models to put in the right and the left hand.
    right: Option<&'static str>,
    left: Option<&'static str>,
    melee: Clip,
    ranged: Clip,
}

fn gear(look: &str) -> Gear {
    let bare = Gear {
        near: &[],
        far: &[],
        right: None,
        left: None,
        melee: Clip::Slash,
        ranged: Clip::Shoot,
    };
    match look {
        "Knight" => Gear {
            near: &["1H_Sword", "Badge_Shield"],
            ..bare
        },
        "Barbarian" => Gear {
            near: &["2H_Axe"],
            melee: Clip::Cleave,
            ..bare
        },
        "Rogue_Hooded" => Gear {
            near: &["Knife", "Knife_Offhand"],
            far: &["2H_Crossbow"],
            melee: Clip::Daggers,
            ..bare
        },
        "Mage" => Gear {
            near: &["2H_Staff"],
            far: &["2H_Staff"],
            ranged: Clip::Bolt,
            ..bare
        },
        "Skeleton_Minion" => Gear {
            right: Some("Skeleton_Blade"),
            ..bare
        },
        "Skeleton_Warrior" => Gear {
            right: Some("Skeleton_Axe"),
            left: Some("Skeleton_Shield_Large_A"),
            ..bare
        },
        "Skeleton_Rogue" => Gear {
            right: Some("Skeleton_Crossbow"),
            ..bare
        },
        "Skeleton_Mage" => Gear {
            right: Some("Skeleton_Staff"),
            ranged: Clip::Bolt,
            ..bare
        },
        _ => bare,
    }
}

struct Look {
    gltf: Handle<Gltf>,
    graph: Handle<AnimationGraph>,
    nodes: Vec<AnimationNodeIndex>,
}

#[derive(Resource)]
pub struct Looks(HashMap<String, Look>);

fn load(mut commands: Commands, assets: Res<AssetServer>) {
    let looks = roster::everyone().into_iter().map(|sheet| {
        let gltf = assets.load(format!("models/creatures/{}.glb", sheet.look));
        (
            sheet.look,
            Look {
                gltf,
                graph: default(),
                nodes: vec![],
            },
        )
    });
    commands.insert_resource(Looks(looks.collect()));
}

fn get_ready(
    assets: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    mut looks: ResMut<Looks>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut stage: ResMut<NextState<Stage>>,
) {
    if !looks
        .0
        .values()
        .all(|look| assets.is_loaded_with_dependencies(&look.gltf))
    {
        return;
    }
    for look in looks.0.values_mut() {
        let Some(gltf) = gltfs.get(&look.gltf) else {
            return;
        };
        let clips = CLIPS.map(|name| gltf.named_animations[name].clone());
        let (graph, nodes) = AnimationGraph::from_clips(clips);
        look.graph = graphs.add(graph);
        look.nodes = nodes;
    }
    stage.set(Stage::Table);
}

/// A creature as it is shown, which can be behind the battle.
#[derive(Component)]
pub struct Mini {
    pub unit: UnitId,
    pub look: String,
    pub hp: i32,
    /// The direction it should look in.
    pub facing: f32,
    /// The clip to start, and whether to repeat it.
    next: Option<(Clip, bool)>,
    /// Goes back to standing when the clip that plays is over.
    returns: bool,
    /// Holds what it needs for attacks from afar.
    aims: bool,
    player: Option<Entity>,
    near: Vec<Entity>,
    far: Vec<Entity>,
}

impl Mini {
    pub fn play(&mut self, clip: Clip) {
        self.next = Some((clip, matches!(clip, Clip::Idle | Clip::Run | Clip::Cheer)));
        self.returns = !matches!(clip, Clip::Idle | Clip::Run | Clip::Cheer | Clip::Fall);
    }

    pub fn attack(&mut self, kind: Kind) {
        let gear = gear(&self.look);
        self.aims = !matches!(kind, Kind::Melee { .. });
        self.play(match kind {
            Kind::Melee { .. } => gear.melee,
            Kind::Ranged { .. } => gear.ranged,
            Kind::Burst { .. } => Clip::Cast,
        });
    }

    pub fn face(&mut self, from: Vec3, to: Vec3) {
        let way = to - from;
        if way.xz().length_squared() > 0.001 {
            self.facing = way.x.atan2(way.z);
        }
    }
}

pub fn spawn(commands: &mut Commands, assets: &AssetServer, unit: &Unit, at: Vec3, facing: f32) {
    let look = &unit.sheet.look;
    let scene = GltfAssetLabel::Scene(0).from_asset(format!("models/creatures/{look}.glb"));
    commands.spawn((
        Mini {
            unit: unit.id,
            look: look.clone(),
            hp: unit.hp,
            facing,
            next: Some((Clip::Idle, true)),
            returns: false,
            aims: false,
            player: None,
            near: vec![],
            far: vec![],
        },
        WorldAssetRoot(assets.load(scene)),
        Transform::from_translation(at).with_rotation(Quat::from_rotation_y(facing)),
    ));
}

/// Once the model is there: gives it its clips and puts away what it does not hold.
#[allow(clippy::too_many_arguments)]
fn dress(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    mut minis: Query<&mut Mini>,
    looks: Res<Looks>,
    assets: Res<AssetServer>,
    children: Query<&Children>,
    names: Query<&Name>,
    players: Query<(), With<AnimationPlayer>>,
) {
    let Ok(mut mini) = minis.get_mut(ready.entity) else {
        return;
    };
    let Some(look) = looks.0.get(&mini.look) else {
        return;
    };
    let gear = gear(&mini.look);
    for part in children.iter_descendants(ready.entity) {
        if players.contains(part) {
            commands.entity(part).insert((
                AnimationGraphHandle(look.graph.clone()),
                AnimationTransitions::new(),
            ));
            mini.player = Some(part);
        }
        let hand = names.get(part).map_or("", |name| name.as_str());
        if !matches!(hand, "handslot.l" | "handslot.r") {
            continue;
        }
        for held in children.get(part).into_iter().flatten() {
            let name = names.get(*held).map_or("", |name| name.as_str());
            if gear.near.contains(&name) {
                mini.near.push(*held);
            }
            if gear.far.contains(&name) {
                mini.far.push(*held);
            }
            let shown = gear.near.contains(&name);
            commands.entity(*held).insert(if shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
        let model = if hand == "handslot.r" {
            gear.right
        } else {
            gear.left
        };
        if let Some(model) = model {
            let scene = GltfAssetLabel::Scene(0).from_asset(format!("models/gear/{model}.gltf"));
            commands
                .entity(part)
                .with_child(WorldAssetRoot(assets.load(scene)));
        }
    }
}

fn turn(mut minis: Query<(&Mini, &mut Transform)>, time: Res<Time>) {
    for (mini, mut transform) in &mut minis {
        let want = Quat::from_rotation_y(mini.facing);
        if transform.rotation.angle_between(want) > 0.001 {
            transform
                .rotation
                .smooth_nudge(&want, 14.0, time.delta_secs());
        }
    }
}

fn animate(
    mut minis: Query<&mut Mini>,
    mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>,
    mut shown: Query<&mut Visibility>,
    looks: Res<Looks>,
) {
    for mut mini in &mut minis {
        let Some((mut player, mut transitions)) =
            mini.player.and_then(|player| players.get_mut(player).ok())
        else {
            continue;
        };
        if mini.next.is_none() && mini.returns {
            let over = transitions
                .get_main_animation()
                .and_then(|main| player.animation(main))
                .is_none_or(|clip| clip.is_finished());
            if over {
                mini.play(Clip::Idle);
                mini.aims = false;
            }
        }
        if mini.next.is_none() {
            continue;
        }
        let Some((clip, repeat)) = mini.next.take() else {
            continue;
        };
        let Some(look) = looks.0.get(&mini.look) else {
            continue;
        };
        let fade = Duration::from_millis(140);
        let playing = transitions.play(&mut player, look.nodes[clip as usize], fade);
        playing.replay();
        if repeat {
            playing.repeat();
        }
        if clip == Clip::Run {
            playing.set_speed(1.25);
        }
        if mini.near != mini.far && !mini.far.is_empty() {
            let (hold, stow) = if mini.aims {
                (&mini.far, &mini.near)
            } else {
                (&mini.near, &mini.far)
            };
            for (parts, how) in [(stow, Visibility::Hidden), (hold, Visibility::Inherited)] {
                for part in parts {
                    if let Ok(mut visibility) = shown.get_mut(*part) {
                        *visibility = how;
                    }
                }
            }
        }
    }
}
