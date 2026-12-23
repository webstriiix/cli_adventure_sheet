use super::*;
use crate::app::dice::{D20Mode, RollKind, RollRequest};
use glam::Vec3;
use ratatui::style::Color;
use tinhorn_core::view_math::project_to_cell;

const AREA: Rect = Rect::new(1, 2, 84, 24);

fn settled(expr: &str) -> DiceTray {
    let mut dice = DiceTray::new(RollRequest {
        title: "Roll".into(),
        kind: RollKind::Custom(expr.into()),
        mode: D20Mode::Normal,
        note: String::new(),
        damage: None,
    });
    dice.tray.arena_w = AREA.width.into();
    dice.tray.arena_h = AREA.height.into();
    for _ in 0..2000 {
        if dice.tray.all_settled() {
            break;
        }
        dice.tray.update(tinhorn_core::physics::STEP);
    }
    dice.finished = true;
    dice.zoom = 1.0;
    dice
}

fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> String + 'a {
    |name| {
        let found = pairs.iter().find(|(key, _)| *key == name);
        found
            .map(|(_, value)| value.to_string())
            .unwrap_or_default()
    }
}

#[test]
fn images_only_go_to_terminals_that_show_them() {
    use dice_image::supported;
    assert!(supported(env(&[("TERM", "xterm-kitty")])));
    assert!(supported(env(&[("TERM_PROGRAM", "WezTerm")])));
    assert!(!supported(env(&[("TERM", "xterm-256color")])));
    let inside_tmux = [("KITTY_WINDOW_ID", "1"), ("TMUX", "/tmp/tmux")];
    assert!(!supported(env(&inside_tmux)));
}

#[test]
fn a_file_is_not_used_over_ssh() {
    let local = [("XDG_RUNTIME_DIR", "/run/user/1000")];
    assert!(SharedFiles::new(env(&local)).is_some());
    let remote = [
        ("XDG_RUNTIME_DIR", "/run/user/0"),
        ("SSH_TTY", "/dev/pts/0"),
    ];
    assert!(SharedFiles::new(env(&remote)).is_none());
    assert!(SharedFiles::new(env(&[])).is_none());
}

#[test]
fn an_image_is_sent_in_chunks() {
    let mut out = Vec::new();
    // Noise, so that it stays large when compressed.
    let mut seed = 1u32;
    let rgb: Vec<u8> = (0..60 * 60 * 3)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .collect();
    dice_image::show(&mut out, &rgb, (60, 60), AREA, None).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("\x1b[3;2H"), "at the corner of the tray");
    let codes: Vec<&str> = text.split("\x1b_G").skip(1).collect();
    assert!(codes.len() > 2);
    assert!(codes[0].contains("s=60,v=60,c=84,r=24,o=z,m=1;"));
    assert!(codes[1].starts_with("m=1;"));
    assert!(codes.last().unwrap().starts_with("m=0;"));
    for code in codes {
        let data = code.split_once(';').unwrap().1;
        assert!(data.split_once("\x1b\\").unwrap().0.len() <= 4096);
    }
}

#[test]
fn a_picture_turns_into_block_characters() {
    let dice = settled("1d20");
    let view = view(&dice, AREA, Output::Blocks, FULL);
    assert_eq!((view.width, view.height), (84 * 4, 24 * 8));
    // Red on the left half, blue on the right half.
    let row = |x| {
        if x < view.width / 2 {
            [255, 0, 0]
        } else {
            [0, 0, 255]
        }
    };
    let rgb = (0..view.width * view.height).flat_map(|i| row(i % view.width));
    let picture = Picture {
        width: view.width,
        height: view.height,
        rgb: rgb.collect(),
    };
    let mut buf = Buffer::empty(Rect::new(0, 0, 90, 30));
    dice_arena::render_picture(&dice.tray, false, &picture, &view.camera, AREA, &mut buf);
    assert_eq!(buf[(1, 2)].bg, Color::Rgb(255, 0, 0));
    assert_eq!(buf[(84, 25)].bg, Color::Rgb(0, 0, 255));
    assert_eq!(buf[(0, 2)].bg, Color::Reset, "outside the tray");
}

#[test]
fn every_die_is_in_the_picture() {
    for _ in 0..40 {
        let dice = settled("3d10+d20");
        let camera = view(&dice, AREA, Output::Image, FULL).camera;
        for die in &dice.tray.dice {
            for side in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
                let point = die.pos + side * 0.5;
                let (x, y) = project_to_cell(&camera, point, 84.0, 24.0).unwrap();
                assert!((0.0..84.0).contains(&x) && (0.0..24.0).contains(&y));
            }
        }
    }
}

#[test]
fn a_picture_is_sent_once_and_removed_with_the_popup() {
    let mut dice = settled("1d20");
    let mut screen = DiceScreen {
        output: Output::Image,
        size: SMALLEST,
        ..DiceScreen::default()
    };
    let mut buf = Buffer::empty(Rect::new(0, 0, 90, 30));
    let mut frame = |screen: &mut DiceScreen, dice: Option<&DiceTray>| {
        if let Some(dice) = dice {
            screen.render(dice, AREA, &mut buf);
        }
        let mut out = Vec::new();
        screen.flush(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    let width = |text: &str| -> u32 {
        let rest = text.split_once("s=").unwrap().1;
        rest.split_once(',').unwrap().0.parse().unwrap()
    };

    dice.zoom = 0.9;
    let moving = frame(&mut screen, Some(&dice));
    assert!(screen.pending(), "a large picture is still to come");
    dice.zoom = 1.0;
    dice.tray.particles.clear();
    let still = frame(&mut screen, Some(&dice));
    assert_eq!(width(&still), width(&moving) * 2);
    assert!(!screen.pending());
    assert!(frame(&mut screen, Some(&dice)).is_empty(), "already shown");

    assert!(frame(&mut screen, None).contains("a=d,d=I"));
    assert!(frame(&mut screen, None).is_empty(), "only once");
}

#[test]
fn slow_computers_get_smaller_pictures_of_moving_dice() {
    let mut screen = DiceScreen::default();
    let mut play = |full: f32| {
        for _ in 0..100 {
            let share = (screen.size as f32 / FULL as f32).powi(2);
            screen.adapt(Duration::from_secs_f32(full / 1000.0 * share), screen.size);
        }
        screen.size
    };
    assert_eq!(play(5.0), FULL);
    assert_eq!(play(20.0), 6);
    assert_eq!(play(500.0), SMALLEST);
    assert_eq!(play(5.0), FULL);
}

/// Writes pictures to the directory in `DICE_PICTURES` to look at them.
#[test]
fn the_dice_are_in_front_of_the_felt() {
    for (name, expr) in [
        ("d20", "1d20"),
        ("mixed", "2d20kh1+d12+3d10+d8+d6+d4+d100"),
        ("d4", "3d4"),
        ("d10", "3d10"),
    ] {
        let dice = settled(expr);
        let mut view = view(&dice, AREA, Output::Image, FULL);
        (view.width, view.height) = (84 * 12, 24 * 24);
        let start = std::time::Instant::now();
        let picture = draw(&view);
        let values = dice.tray.dice.iter().map(|d| (d.sides, d.final_value));
        println!(
            "{name}: {:?} {:?}",
            start.elapsed(),
            values.collect::<Vec<_>>()
        );

        if let Ok(dir) = std::env::var("DICE_PICTURES") {
            let image =
                image::RgbImage::from_raw(view.width, view.height, picture.rgb.clone()).unwrap();
            image.save(format!("{dir}/{name}.png")).unwrap();
        }

        // Felt is much greener than any die.
        let green = |x: f32, y: f32| {
            let i = (y as usize * view.width as usize + x as usize) * 3;
            let [r, g, b] = [0, 1, 2].map(|c| picture.rgb[i + c]);
            g > 30 && u32::from(g) * 10 > u32::from(r.max(b)) * 13
        };
        for die in &dice.tray.dice {
            let (x, y) = project_to_cell(&view.camera, die.pos, 84.0, 24.0).unwrap();
            assert!(!green(x * 12.0, y * 24.0), "no d{} at {x}, {y}", die.sides);
        }
        let felt = (0..view.width * view.height)
            .filter(|i| green((i % view.width) as f32, (i / view.width) as f32));
        assert!(felt.count() as u32 > view.width * view.height / 5);
    }
}
