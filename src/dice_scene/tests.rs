use super::*;

#[test]
fn a_failed_start_is_reported() {
    let (views, _) = channel();
    let (sender, pictures) = channel::<Picture>();
    drop(sender);
    let mut scene = DiceScene {
        views: Some(views),
        pictures,
        sent: 0,
        first: 1,
        view: None,
        latest: None,
        ready: false,
        failed: false,
    };
    scene.receive();
    assert!(scene.latest().is_none());
    assert!(scene.failed);
    assert!(!scene.pending(), "nothing to wait for");
}
