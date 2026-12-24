//! The interface over the board.

use adventure_table::{Command, Kind, Phase, Side};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button};

use crate::Stage;
use crate::minis::Mini;
use crate::play::side_color;
use crate::quality::Quality;
use crate::roster;
use crate::table::{Pointed, Table, Tool, default_attack};

const PANEL: Color = Color::srgba(0.035, 0.045, 0.075, 0.88);
const EDGE: Color = Color::srgb(0.42, 0.34, 0.20);
const GOLD: Color = Color::srgb(1.0, 0.80, 0.40);
const TEXT: Color = Color::srgb(0.90, 0.91, 0.95);
const DIM: Color = Color::srgb(0.60, 0.63, 0.72);
const BUTTON: Color = Color::srgb(0.10, 0.12, 0.19);
const CHOSEN: Color = Color::srgb(0.42, 0.30, 0.10);

pub fn plugin(app: &mut App) {
    // Text that asks for no font gets this one.
    let font =
        Font::from_bytes(include_bytes!("../assets/fonts/barlow-condensed-600.ttf").to_vec());
    let mut fonts = app.world_mut().resource_mut::<Assets<Font>>();
    if fonts.insert(AssetId::default(), font).is_err() {
        warn!("cannot use the font of the app");
    }
    let title = fonts.add(Font::from_bytes(
        include_bytes!("../assets/fonts/abril-fatface.ttf").to_vec(),
    ));
    app.insert_resource(TitleFont(title))
        .add_systems(Startup, loading)
        .add_systems(OnEnter(Stage::Table), start)
        .add_systems(
            Update,
            (
                rebuild,
                (tell, color_buttons, float, banner, add_bars, bars).chain(),
            )
                .run_if(in_state(Stage::Table)),
        )
        .add_observer(press);
}

#[derive(Resource)]
struct TitleFont(Handle<Font>);

fn text(content: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(content),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// What a button does.
#[derive(Component, Debug, Clone, PartialEq)]
enum Action {
    Choose(Tool),
    Run(Command),
    Remove,
    Quality,
    PlaysFoes,
}

#[derive(Component)]
struct Chosen;

#[derive(Component)]
struct Loading;

fn loading(mut commands: Commands) {
    commands.spawn((
        Loading,
        Node {
            width: percent(100),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![text("Setting the table", 26.0, DIM)],
    ));
}

/// The parts that are made anew when something in them changes.
#[derive(Component)]
struct Interface;

/// The line about what is under the pointer.
#[derive(Component)]
struct Hint;

fn start(mut commands: Commands, loading: Query<Entity, With<Loading>>) {
    for entity in &loading {
        commands.entity(entity).despawn();
    }
}

fn panel(node: Node) -> impl Bundle {
    (
        Node {
            padding: UiRect::axes(px(14), px(10)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(8)),
            ..node
        },
        BackgroundColor(PANEL),
        BorderColor::all(EDGE),
    )
}

fn button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    key: &str,
    action: Action,
    look: ButtonLook,
) {
    let mut entity = parent.spawn((
        action,
        Node {
            padding: UiRect::axes(px(13), px(7)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(6)),
            column_gap: px(8),
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(if look == ButtonLook::Chosen {
            CHOSEN
        } else {
            BUTTON
        }),
        BorderColor::all(if look == ButtonLook::Chosen {
            GOLD
        } else {
            EDGE
        }),
    ));
    if look == ButtonLook::Chosen {
        entity.insert(Chosen);
    }
    let color = if look == ButtonLook::Off {
        DIM.with_alpha(0.45)
    } else {
        TEXT
    };
    if look != ButtonLook::Off {
        entity.insert((Button, Hovered::default()));
    }
    entity.with_children(|inside| {
        if !key.is_empty() {
            inside.spawn(text(
                key,
                14.0,
                if look == ButtonLook::Off { color } else { GOLD },
            ));
        }
        inside.spawn(text(label, 18.0, color));
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonLook {
    On,
    Off,
    Chosen,
}

#[allow(clippy::type_complexity)]
fn color_buttons(
    mut buttons: Query<
        (&Hovered, Has<Chosen>, &mut BackgroundColor),
        (With<Button>, Changed<Hovered>),
    >,
) {
    for (hovered, chosen, mut color) in &mut buttons {
        let base = if chosen { CHOSEN } else { BUTTON };
        color.0 = if hovered.get() {
            base.lighter(0.09)
        } else {
            base
        };
    }
}

fn press(
    click: On<Activate>,
    actions: Query<&Action>,
    mut table: ResMut<Table>,
    mut tool: ResMut<Tool>,
    mut quality: ResMut<Quality>,
) {
    let Ok(action) = actions.get(click.entity) else {
        return;
    };
    match action {
        Action::Quality => quality.high = !quality.high,
        Action::PlaysFoes => table.plays_foes = !table.plays_foes,
        // Not while something is still being shown.
        _ if !table.is_calm() => {}
        Action::Choose(new) => {
            *tool = if *tool == *new {
                Tool::Walk
            } else {
                new.clone()
            };
        }
        Action::Run(command) => {
            table.run(command.clone());
            *tool = Tool::Walk;
        }
        Action::Remove => {
            if let Tool::Carry(unit) = *tool {
                table.run(Command::Remove(unit));
                *tool = Tool::Walk;
            }
        }
    }
}

fn rebuild(
    mut commands: Commands,
    table: Res<Table>,
    tool: Res<Tool>,
    quality: Res<Quality>,
    font: Res<TitleFont>,
    old: Query<Entity, With<Interface>>,
    mut calm: Local<Option<bool>>,
) {
    // While events are shown, the table changes with each of them.
    let now_calm = table.is_calm();
    if !(table.is_changed() || tool.is_changed() || quality.is_changed()) && *calm == Some(now_calm)
    {
        return;
    }
    *calm = Some(now_calm);
    for entity in &old {
        commands.entity(entity).despawn();
    }
    commands
        .spawn((
            Interface,
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|screen| {
            switches(screen, &table, &quality);
            if table.battle().phase == Phase::Setup {
                setup(screen, &table, &tool, &font);
            } else {
                order(screen, &table);
                log(screen, &table);
                actions(screen, &table, &tool);
            }
        });
}

/// A row that is centered over the whole width.
fn row(edge: Node) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..edge
        },
        Pickable::IGNORE,
    )
}

fn switches(screen: &mut ChildSpawnerCommands, table: &Table, quality: &Quality) {
    screen
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: px(14),
                top: px(14),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::End,
                row_gap: px(6),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|column| {
            let effects = if quality.high {
                "Effects: full"
            } else {
                "Effects: light"
            };
            button(column, effects, "L", Action::Quality, ButtonLook::On);
            let foes = if table.plays_foes {
                "Foes: automatic"
            } else {
                "Foes: by the GM"
            };
            button(column, foes, "", Action::PlaysFoes, ButtonLook::On);
        });
}

fn setup(screen: &mut ChildSpawnerCommands, table: &Table, tool: &Tool, font: &TitleFont) {
    let left = Node {
        position_type: PositionType::Absolute,
        left: px(14),
        top: px(14),
        width: px(236),
        flex_direction: FlexDirection::Column,
        row_gap: px(6),
        ..default()
    };
    screen.spawn(panel(left)).with_children(|list| {
        list.spawn((
            Text::new(&table.battle().map.name),
            TextFont {
                font: font.0.clone().into(),
                font_size: FontSize::Px(23.0),
                ..default()
            },
            TextColor(GOLD),
        ));
        let mut side = None;
        for (index, sheet) in roster::everyone().into_iter().enumerate() {
            if side != Some(sheet.side) {
                side = Some(sheet.side);
                let title = if sheet.side == Side::Party {
                    "Party"
                } else {
                    "Foes"
                };
                list.spawn(text(title, 15.0, side_color(sheet.side)));
            }
            let tool_for_it = Tool::Place(index);
            let look = if *tool == tool_for_it {
                ButtonLook::Chosen
            } else {
                ButtonLook::On
            };
            button(list, &sheet.name, "", Action::Choose(tool_for_it), look);
        }
    });
    screen
        .spawn(row(Node {
            bottom: px(20),
            ..default()
        }))
        .with_children(|bottom| {
            let node = Node {
                column_gap: px(14),
                align_items: AlignItems::Center,
                ..default()
            };
            bottom.spawn(panel(node)).with_children(|bar| {
                let hint = match tool {
                    Tool::Place(_) => "Click a square to place it. Esc to stop.",
                    Tool::Carry(_) => "Click a square to put it there.",
                    _ => "Choose a creature on the left, or click one on the board to move it.",
                };
                bar.spawn(text(hint, 17.0, DIM));
                if matches!(tool, Tool::Carry(_)) {
                    button(bar, "Remove", "X", Action::Remove, ButtonLook::On);
                }
                button(
                    bar,
                    "Start the fight",
                    "Enter",
                    Action::Run(Command::Start),
                    ButtonLook::Chosen,
                );
            });
        });
}

/// Initiative, from the one whose turn it is.
fn order(screen: &mut ChildSpawnerCommands, table: &Table) {
    let battle = table.battle();
    screen
        .spawn(row(Node {
            top: px(12),
            ..default()
        }))
        .with_children(|top| {
            top.spawn((
                Node {
                    column_gap: px(5),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|cards| {
                for (id, rolled) in &battle.order {
                    let Some(unit) = battle.unit(*id).filter(|u| u.is_up()) else {
                        continue;
                    };
                    let active = battle.active().is_some_and(|a| a.id == *id);
                    let color = side_color(unit.sheet.side);
                    cards
                        .spawn((
                            Node {
                                width: px(if active { 92 } else { 72 }),
                                padding: UiRect::axes(px(6), px(if active { 7 } else { 4 })),
                                border: UiRect {
                                    top: px(3),
                                    ..UiRect::all(px(1))
                                },
                                border_radius: BorderRadius::all(px(6)),
                                flex_direction: FlexDirection::Column,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(if active {
                                CHOSEN.with_alpha(0.95)
                            } else {
                                PANEL
                            }),
                            BorderColor {
                                top: color,
                                ..BorderColor::all(if active { GOLD } else { EDGE })
                            },
                            Pickable::IGNORE,
                        ))
                        .with_children(|card| {
                            let size = if active { 17.0 } else { 14.0 };
                            card.spawn((text(&unit.sheet.name, size, TEXT), TextLayout::no_wrap()));
                            card.spawn(text(rolled.to_string(), 12.0, DIM));
                        });
                }
            });
        });
}

fn log(screen: &mut ChildSpawnerCommands, table: &Table) {
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(14),
        bottom: px(20),
        width: px(292),
        flex_direction: FlexDirection::Column,
        row_gap: px(2),
        ..default()
    };
    // Not ahead of what is being shown.
    let ahead = table
        .coming
        .iter()
        .filter(|event| Table::is_noted(event))
        .count();
    let shown = &table.log[..table.log.len().saturating_sub(ahead)];
    if shown.is_empty() {
        return;
    }
    screen
        .spawn((panel(node), Pickable::IGNORE))
        .with_children(|list| {
            let last = shown.len().saturating_sub(6);
            for (i, line) in shown[last..].iter().enumerate() {
                let newest = last + i + 1 == shown.len();
                list.spawn(text(line, 15.0, if newest { TEXT } else { DIM }));
            }
        });
}

fn actions(screen: &mut ChildSpawnerCommands, table: &Table, tool: &Tool) {
    let battle = table.battle();
    let Some(unit) = battle.active() else { return };
    screen
        .spawn(row(Node {
            bottom: px(20),
            ..default()
        }))
        .with_children(|bottom| {
            let node = Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(8),
                ..default()
            };
            bottom.spawn(panel(node)).with_children(|bar| {
                bar.spawn((
                    Node {
                        column_gap: px(16),
                        align_items: AlignItems::Baseline,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|line| {
                    line.spawn(text(&unit.sheet.name, 21.0, side_color(unit.sheet.side)));
                    line.spawn(text(
                        format!("HP {}/{}", unit.hp, unit.sheet.max_hp),
                        17.0,
                        TEXT,
                    ));
                    line.spawn(text(format!("AC {}", unit.sheet.ac), 17.0, TEXT));
                    line.spawn(text(format!("{} ft left", battle.feet_left()), 17.0, TEXT));
                    let action = if battle.turn.acted {
                        "Action used"
                    } else {
                        "Action ready"
                    };
                    let color = if battle.turn.acted { DIM } else { GOLD };
                    line.spawn(text(action, 17.0, color));
                });
                bar.spawn((
                    Node {
                        column_gap: px(7),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|buttons| {
                    // Those of the app are only to look at.
                    let mine =
                        table.is_calm() && (unit.sheet.side == Side::Party || !table.plays_foes);
                    let can = |on: bool| {
                        if mine && on {
                            ButtonLook::On
                        } else {
                            ButtonLook::Off
                        }
                    };
                    for (index, ability) in unit.sheet.abilities.iter().enumerate() {
                        let label = match ability.uses {
                            Some(uses) => format!("{} ({uses})", ability.name),
                            None => ability.name.clone(),
                        };
                        let look = if *tool == Tool::Aim(index) {
                            ButtonLook::Chosen
                        } else {
                            can(!battle.turn.acted && ability.uses != Some(0))
                        };
                        let key = (index + 1).to_string();
                        button(
                            buttons,
                            &label,
                            &key,
                            Action::Choose(Tool::Aim(index)),
                            look,
                        );
                    }
                    let free = can(!battle.turn.acted);
                    button(buttons, "Dash", "", Action::Run(Command::Dash), free);
                    button(
                        buttons,
                        "Disengage",
                        "",
                        Action::Run(Command::Disengage),
                        free,
                    );
                    button(
                        buttons,
                        "End turn",
                        "Space",
                        Action::Run(Command::EndTurn),
                        can(true),
                    );
                });
            });
        });
}

/// Says what is under the pointer, next to it.
fn tell(
    mut commands: Commands,
    table: Res<Table>,
    tool: Res<Tool>,
    pointed: Res<Pointed>,
    camera: Single<(&Camera, &GlobalTransform)>,
    old: Query<Entity, With<Hint>>,
) {
    for hint in &old {
        commands.entity(hint).despawn();
    }
    let battle = table.battle();
    let Some(at) = pointed.0.filter(|_| table.is_calm()) else {
        return;
    };
    let mut lines = vec![];
    if let Some(unit) = battle.unit_at(at) {
        let sheet = &unit.sheet;
        let line = format!(
            "{}  HP {}/{}  AC {}",
            sheet.name, unit.hp, sheet.max_hp, sheet.ac
        );
        lines.push((line, side_color(sheet.side)));
        let chosen = match (battle.active(), tool.as_ref()) {
            (Some(me), Tool::Aim(index)) => me.sheet.abilities.get(*index),
            (Some(me), _) => default_attack(battle, unit).and_then(|command| match command {
                Command::Use { ability, .. } => me.sheet.abilities.get(ability),
                _ => None,
            }),
            _ => None,
        };
        if let (Some(me), Some(ability)) = (battle.active(), chosen)
            && me.id != unit.id
        {
            match (
                battle.may_aim(me.at, at, ability),
                battle.chance(me, ability, unit),
            ) {
                (Err(refusal), _) => lines.push((refusal.0, DIM)),
                (Ok(()), Some(chance)) => {
                    let mut line = format!("{}: {chance}% for {}", ability.name, ability.damage);
                    if battle.map.sight(me.at, at) == adventure_table::Sight::Cover {
                        line += ", in cover";
                    }
                    if battle.hampered(me, ability) {
                        line += ", enemy too close";
                    }
                    lines.push((line, GOLD));
                }
                _ => {}
            }
        }
    }
    if let (Some(me), Tool::Aim(index)) = (battle.active(), tool.as_ref()) {
        if let Some(ability) = me.sheet.abilities.get(*index)
            && let Kind::Burst { radius, dc, .. } = ability.kind
        {
            match battle.may_aim(me.at, at, ability) {
                Ok(()) => {
                    let hit = battle.caught(at, radius).len();
                    let line = format!(
                        "{}: {hit} caught, {}, DC {dc}",
                        ability.name, ability.damage
                    );
                    lines.push((line, GOLD));
                }
                Err(refusal) => lines.push((refusal.0, DIM)),
            }
        }
    } else if battle.phase == Phase::Fight && lines.is_empty() {
        match battle.steps().feet(at) {
            Some(feet) => lines.push((format!("{feet} ft"), TEXT)),
            None => return,
        }
    }
    let (camera, place) = *camera;
    let spot = crate::board::place(&battle.map, at);
    let Ok(on_screen) = camera.world_to_viewport(place, spot) else {
        return;
    };
    if lines.is_empty() {
        return;
    }
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(on_screen.x + 30.0),
        top: px(on_screen.y + 12.0),
        flex_direction: FlexDirection::Column,
        ..default()
    };
    commands
        .spawn((Hint, panel(node), Pickable::IGNORE, GlobalZIndex(5)))
        .with_children(|hint| {
            for (line, color) in lines {
                hint.spawn((text(line, 16.0, color), TextLayout::no_wrap()));
            }
        });
}

/// Words that rise from a place on the board.
#[derive(Component)]
pub struct Float {
    at: Vec3,
    age: f32,
    color: Color,
}

impl Float {
    pub fn bundle(words: impl Into<String>, at: Vec3, color: Color, big: bool) -> impl Bundle {
        (
            Self {
                at,
                age: 0.0,
                color,
            },
            Node {
                position_type: PositionType::Absolute,
                left: px(-500),
                ..default()
            },
            text(words, if big { 38.0 } else { 22.0 }, color),
            TextLayout::no_wrap(),
            TextShadow {
                offset: Vec2::splat(2.0),
                color: Color::BLACK,
            },
            GlobalZIndex(3),
        )
    }
}

fn float(
    mut commands: Commands,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut floats: Query<(
        Entity,
        &mut Float,
        &mut Node,
        &mut TextColor,
        &mut TextShadow,
        &ComputedNode,
    )>,
    time: Res<Time>,
) {
    const LIFE: f32 = 1.5;
    for (entity, mut float, mut node, mut color, mut shadow, size) in &mut floats {
        float.age += time.delta_secs();
        if float.age > LIFE {
            commands.entity(entity).despawn();
            continue;
        }
        let gone = float.age / LIFE;
        let up = 1.0 - (1.0 - gone).powi(3);
        if let Ok(at) = camera
            .0
            .world_to_viewport(camera.1, float.at + Vec3::Y * up)
        {
            let wide = size.size().x * size.inverse_scale_factor();
            node.left = px(at.x - wide / 2.0);
            node.top = px(at.y - 20.0);
        }
        let alpha = ((1.0 - gone) * 3.0).min(1.0);
        color.0 = float.color.with_alpha(alpha);
        shadow.color = Color::BLACK.with_alpha(alpha);
    }
}

/// Large words over the board.
#[derive(Resource)]
pub struct Banner {
    text: String,
    color: Color,
    age: f32,
    lasts: bool,
}

impl Banner {
    pub fn new(text: &str, color: Color) -> Self {
        Self {
            text: text.into(),
            color,
            age: 0.0,
            lasts: false,
        }
    }

    /// One that does not go away.
    pub fn lasting(text: &str, color: Color) -> Self {
        Self {
            lasts: true,
            ..Self::new(text, color)
        }
    }
}

#[derive(Component)]
struct BannerText;

fn banner(
    mut commands: Commands,
    banner: Option<ResMut<Banner>>,
    mut shown: Query<(&mut Text, &mut TextColor, &mut TextShadow), With<BannerText>>,
    font: Res<TitleFont>,
    time: Res<Time>,
) {
    let Some(mut banner) = banner else { return };
    banner.age += time.delta_secs();
    let fade = if banner.lasts {
        1.0
    } else {
        ((1.6 - banner.age) * 3.0).clamp(0.0, 1.0)
    };
    let alpha = (banner.age * 4.0).min(1.0) * fade;
    let Ok((mut words, mut color, mut shadow)) = shown.single_mut() else {
        commands
            .spawn(row(Node {
                top: percent(24),
                ..default()
            }))
            .with_child((
                BannerText,
                Text::default(),
                TextFont {
                    font: font.0.clone().into(),
                    font_size: FontSize::Px(62.0),
                    ..default()
                },
                TextColor(banner.color.with_alpha(0.0)),
                TextShadow {
                    offset: Vec2::splat(3.0),
                    color: Color::NONE,
                },
                Pickable::IGNORE,
            ));
        return;
    };
    if words.0 != banner.text {
        words.0.clone_from(&banner.text);
    }
    color.0 = banner.color.with_alpha(alpha);
    shadow.color = Color::BLACK.with_alpha(alpha * 0.7);
}

/// The hit points over a creature.
#[derive(Component)]
struct Bar {
    mini: Entity,
}

#[derive(Component)]
struct Fill;

const BAR: f32 = 54.0;

fn add_bars(mut commands: Commands, new: Query<(Entity, &Mini), Added<Mini>>, table: Res<Table>) {
    for (mini, creature) in &new {
        let Some(unit) = table.battle().unit(creature.unit) else {
            continue;
        };
        commands.spawn((
            Bar { mini },
            Node {
                position_type: PositionType::Absolute,
                left: px(-500),
                width: px(BAR),
                height: px(7),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.75)),
            BorderColor::all(Color::BLACK),
            Pickable::IGNORE,
            children![(
                Fill,
                Node {
                    width: percent(100),
                    height: percent(100),
                    border_radius: BorderRadius::all(px(3)),
                    ..default()
                },
                BackgroundColor(side_color(unit.sheet.side)),
                Pickable::IGNORE,
            )],
        ));
    }
}

fn bars(
    mut commands: Commands,
    mut bars: Query<(Entity, &Bar, &mut Node, &mut Visibility, &Children), Without<Fill>>,
    mut fills: Query<&mut Node, With<Fill>>,
    minis: Query<(&Mini, &Transform)>,
    camera: Single<(&Camera, &GlobalTransform)>,
    table: Res<Table>,
    time: Res<Time>,
) {
    for (entity, bar, mut node, mut visibility, children) in &mut bars {
        let Ok((mini, transform)) = minis.get(bar.mini) else {
            commands.entity(entity).despawn();
            continue;
        };
        let full = table
            .battle()
            .unit(mini.unit)
            .map_or(1, |u| u.sheet.max_hp)
            .max(1);
        let above = transform.translation + Vec3::Y * 2.75;
        match camera.0.world_to_viewport(camera.1, above) {
            Ok(at) if mini.hp > 0 => {
                node.left = px(at.x - BAR / 2.0);
                node.top = px(at.y);
                visibility.set_if_neq(Visibility::Inherited);
            }
            _ => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
        for child in children {
            if let Ok(mut fill) = fills.get_mut(*child)
                && let Val::Percent(mut now) = fill.width
            {
                now.smooth_nudge(
                    &(100.0 * mini.hp as f32 / full as f32),
                    8.0,
                    time.delta_secs(),
                );
                fill.width = percent(now);
            }
        }
    }
}
