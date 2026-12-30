use super::*;
use crate::app::dice::{D20Mode, RollKind, RollRequest};
use crate::dice_scene::Picture;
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
        mode_note: String::new(),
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
    // Absolute on every system.
    let dir = std::env::temp_dir();
    let dir = dir.to_str().unwrap();
    let local = [("XDG_RUNTIME_DIR", dir)];
    assert!(SharedFiles::new(env(&local)).is_some());
    let remote = [("XDG_RUNTIME_DIR", dir), ("SSH_TTY", "/dev/pts/0")];
    assert!(SharedFiles::new(env(&remote)).is_none());
    assert!(SharedFiles::new(env(&[])).is_none());
}

#[test]
fn dice_at_the_edge_of_the_screen_are_cut_off() {
    let piece = |to, from| Piece {
        from,
        to,
        size: 50,
        layer: 7,
    };
    let pieces = [
        piece((-20, 35), (0, 0)),
        piece((790, 580), (50, 0)),
        piece((900, 0), (0, 50)),
    ];
    let cells = (Size::new(80, 30), (10, 20));
    let mut out = Vec::new();
    let pixels = [0; 100 * 100 * 4];
    dice_image::show_pieces(&mut out, &pixels, (100, 100), &pieces, cells, None).unwrap();
    let out = String::from_utf8(out).unwrap();
    // Ten pixels to the right and below are left of the second one.
    assert!(out.contains("\x1b[2;1H\x1b_Ga=p,i=7320,p=1,q=2,C=1,z=7,x=20,y=0,w=30,h=50,X=0,Y=15;"));
    assert!(
        out.contains("\x1b[30;80H\x1b_Ga=p,i=7320,p=2,q=2,C=1,z=7,x=50,y=0,w=10,h=20,X=0,Y=0;")
    );
    assert!(!out.contains("p=3"), "the third one is off the screen");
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
    let view = view(&dice, AREA, Output::Blocks);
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
    let picture = Picture::test(view.width, view.height, rgb.collect(), view.camera);
    let mut buf = Buffer::empty(Rect::new(0, 0, 90, 30));
    dice_arena::render_picture(&dice.tray, false, &picture, AREA, &mut buf);
    assert_eq!(buf[(1, 2)].bg, Color::Rgb(255, 0, 0));
    assert_eq!(buf[(84, 25)].bg, Color::Rgb(0, 0, 255));
    assert_eq!(buf[(0, 2)].bg, Color::Reset, "outside the tray");
}

#[test]
fn every_die_is_in_the_picture() {
    for _ in 0..40 {
        let dice = settled("3d10+d20");
        let camera = view(&dice, AREA, Output::Image).camera;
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
fn the_image_is_removed_with_the_popup() {
    let mut screen = DiceScreen {
        shown: Some((AREA, 1)),
        ..DiceScreen::default()
    };
    let mut out = Vec::new();
    screen.flush(&mut out).unwrap();
    assert!(String::from_utf8(out).unwrap().contains("a=d,d=I"));
    let mut out = Vec::new();
    screen.flush(&mut out).unwrap();
    assert!(out.is_empty(), "only once");
}

/// Needs a Vulkan driver; one that draws on the CPU will do. Writes pictures to
/// the directory in `DICE_PICTURES` to look at them.
#[test]
#[ignore = "needs a Vulkan driver"]
fn bevy_draws_the_dice() {
    let _ = tracing_subscriber::fmt().with_test_writer().try_init();
    let mut screen = DiceScreen {
        output: Output::Image,
        any_adapter: true,
        ..DiceScreen::default()
    };
    screen.start();
    let mut buf = Buffer::empty(Rect::new(0, 0, 90, 30));
    for (name, expr) in [
        ("d20", "1d20"),
        ("mixed", "2d20kh1+d12+d10+d8+d6+d4+d100"),
        ("d4", "3d4"),
        ("d10", "3d10"),
        ("d100", "d100"),
    ] {
        let dice = settled(expr);
        let start = std::time::Instant::now();
        let mut out = Vec::new();
        loop {
            screen.render(&dice, AREA, &mut buf);
            screen.flush(&mut out).unwrap();
            if !screen.pending() {
                break;
            }
            assert!(start.elapsed().as_secs() < 30, "no picture arrived");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let scene = screen.scene.as_ref().unwrap();
        let picture = scene.latest().expect("Bevy did not start");
        let values: Vec<_> = dice
            .tray
            .dice
            .iter()
            .map(|d| (d.sides, d.final_value))
            .collect();
        println!("{name}: {:?} {values:?}", start.elapsed());
        // There is nothing but dice.
        let brightness = |x: f32, y: f32| -> u32 {
            let (width, height) = (picture.width as f32, picture.height as f32);
            let (x, y) = (x / 84.0 * width, y / 24.0 * height);
            let i = ((y as u32 * picture.width + x as u32) * 3) as usize;
            picture.rgb[i..i + 3].iter().map(|c| u32::from(*c)).sum()
        };
        for piece in crate::dice_scene::shape::pieces(&dice.tray.dice) {
            let center = piece.center(&dice.tray.dice[piece.die], DIE_R);
            let (x, y) = project_to_cell(&picture.camera, center, 84.0, 24.0).unwrap();
            assert!(brightness(x, y) > 40, "no {piece:?} at {x}, {y}");
        }
        assert_eq!(brightness(0.0, 0.0), 0);
        assert!(!out.is_empty(), "nothing was sent to the terminal");
        if let Ok(dir) = std::env::var("DICE_PICTURES") {
            let rgb = picture.rgb.clone();
            let (width, height) = (picture.width, picture.height);
            let image = image::RgbImage::from_raw(width, height, rgb).unwrap();
            image.save(format!("{dir}/{name}.png")).unwrap();
        }
    }
}
