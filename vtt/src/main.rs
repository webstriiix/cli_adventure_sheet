//! A 3D virtual tabletop. See README.md for how to use it.

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::window::WindowResolution;

mod board;
mod camera;
mod film;
mod hud;
mod input;
mod marks;
mod minis;
mod play;
mod quality;
mod roster;
mod sparks;
mod table;

/// What the command line asks for.
#[derive(Resource, Debug, Clone, Default)]
pub struct Options {
    /// The map file, instead of the one that comes with the app.
    pub map: Option<std::path::PathBuf>,
    /// Start without shadows and glow.
    pub low: bool,
    /// Decides the dice, for a fight that goes the same way every time.
    pub seed: Option<u64>,
    /// Play a fight by itself and save it as a video.
    pub film: Option<std::path::PathBuf>,
}

const HELP: &str = "\
adventure_vtt [--map FILE] [--low] [--seed NUMBER] [--film VIDEO.mp4]

  --map FILE     play on this map
  --low          start with fewer effects, for a slow computer
  --seed NUMBER  roll the same dice every time
  --film VIDEO   let a fight play by itself and save it (needs ffmpeg)";

fn options() -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--map" => options.map = Some(value()?.into()),
            "--low" => options.low = true,
            "--seed" => {
                options.seed = Some(value()?.parse().map_err(|_| "--seed needs a number")?);
            }
            "--film" => options.film = Some(value()?.into()),
            _ => return Err(HELP.into()),
        }
    }
    Ok(options)
}

/// Models load before anything is on the table.
#[derive(States, Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Stage {
    #[default]
    Loading,
    Table,
}

fn main() {
    let options = options().unwrap_or_else(|text| {
        eprintln!("{text}");
        std::process::exit(2);
    });
    let table = table::Table::open(&options).unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(1);
    });

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Adventure Table".into(),
                    resolution: WindowResolution::new(1280, 720),
                    ..default()
                }),
                ..default()
            })
            .set(AssetPlugin {
                file_path: assets_folder(),
                ..default()
            })
            .set(RenderPlugin {
                // Else the first pictures of a video lack what is still compiled.
                synchronous_pipeline_compilation: options.film.is_some(),
                ..default()
            }),
    )
    .insert_resource(ClearColor(Color::srgb(0.012, 0.014, 0.022)))
    .insert_resource(table)
    .init_state::<Stage>()
    .add_plugins((
        board::plugin,
        camera::plugin,
        hud::plugin,
        input::plugin,
        marks::plugin,
        minis::plugin,
        play::plugin,
        quality::plugin,
        sparks::plugin,
    ));
    if let Some(file) = &options.film {
        app.add_plugins(film::Film::new(file.clone()));
    }
    app.insert_resource(options).run();
}

/// `assets` next to the program, or that of the source when run with cargo.
fn assets_folder() -> String {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("assets")))
        .filter(|folder| folder.is_dir());
    match beside {
        Some(folder) => folder.to_string_lossy().into_owned(),
        None => concat!(env!("CARGO_MANIFEST_DIR"), "/assets").into(),
    }
}
