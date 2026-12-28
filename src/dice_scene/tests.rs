use std::io::BufReader;

use super::process::{read_picture, write_picture};
use super::*;

#[test]
fn a_failed_start_is_reported() {
    let (_, pictures) = std::sync::mpsc::channel::<Picture>();
    let (process, _) = Process::start(false).unwrap();
    let mut scene = DiceScene::new(false);
    scene.renderer = Some(Renderer {
        process,
        pictures,
        started: Instant::now(),
        ready: false,
    });
    scene.receive();
    assert!(scene.latest().is_none());
    assert!(scene.failed());
    assert!(!scene.pending(), "nothing to wait for");
    assert!(scene.renderer.is_none());
    scene.show(warm_up());
    assert!(scene.renderer.is_none(), "it is not tried again");
}

#[test]
fn a_picture_survives_the_way_between_the_processes() {
    let view = warm_up();
    let pixels: Vec<u8> = (0..=255).collect();
    let mut picture = Picture::test(8, 8, pixels.clone(), view.camera.clone());
    picture.pieces = vec![Piece {
        from: (1, 2),
        to: (-3, 4),
        size: 5,
        layer: 6,
    }];
    let mut data = Vec::new();
    write_picture(&mut data, &picture).unwrap();
    write_picture(&mut data, &picture).unwrap();
    let mut input = BufReader::new(data.as_slice());
    for _ in 0..2 {
        let read = read_picture(&mut input).unwrap();
        assert_eq!((read.width, read.height, read.rgb), (8, 8, pixels.clone()));
        assert_eq!(read.pieces, picture.pieces);
        assert_eq!(read.camera.position, view.camera.position);
    }
    assert!(read_picture(&mut input).is_err(), "the end");
}

#[test]
fn a_view_survives_the_way_between_the_processes() {
    let mut view = warm_up();
    view.dice[0].rotation = Quat::from_rotation_y(1.234_567);
    view.dice[0].position = Vec3::new(0.1, -1e-7, 1234.567);
    let text = serde_json::to_string(&view).unwrap();
    assert!(serde_json::from_str::<View>(&text).unwrap() == view);
}

#[test]
fn bevy_ends_when_it_is_idle_but_the_picture_stays() {
    let (_sender, pictures) = std::sync::mpsc::channel::<Picture>();
    let (process, _) = Process::start(false).unwrap();
    let mut scene = DiceScene::new(false);
    scene.renderer = Some(Renderer {
        process,
        pictures,
        started: Instant::now(),
        ready: true,
    });
    let view = warm_up();
    scene.view = Some(view.clone());
    scene.sent = 1;
    let long_ago = Instant::now().checked_sub(REST).unwrap();
    scene.used = long_ago;
    scene.rest();
    assert!(scene.renderer.is_some(), "a picture is still to come");

    scene.latest = Some(Picture::test(1, 1, vec![0; 3], view.camera.clone()));
    scene.used = Instant::now();
    scene.rest();
    assert!(scene.renderer.is_some(), "another roll can follow");
    scene.used = long_ago;
    scene.rest();
    assert!(scene.renderer.is_none());
    assert!(scene.latest().is_some());
    assert!(!scene.failed(), "it starts again for the next roll");
    assert_eq!(scene.until_rest(), None);
}
