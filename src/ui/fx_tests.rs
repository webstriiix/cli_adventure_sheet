use super::*;

const SCREEN: Rect = Rect::new(0, 0, 100, 34);

fn sheet() -> Snapshot {
    Snapshot {
        screen: Screen::CharacterSheet,
        character: None,
        tab: 0,
        sub_tab: 0,
        hp: (20, 30, 0),
        slots: [0; 9],
        pact_spent: 0,
        inspiration: false,
        natural: None,
        refreshing: false,
    }
}

fn fx() -> Fx {
    Fx {
        ready: true,
        ..Fx::default()
    }
}

fn places() -> Mouse {
    let mouse = Mouse::default();
    mouse.content.set(Rect::new(23, 4, 76, 28));
    mouse.page.set(Rect::new(23, 6, 76, 26));
    mouse.hp_bar.set(Some(Rect::new(26, 10, 34, 1)));
    mouse
}

fn text(buf: &mut Buffer) {
    for row in buf.area.rows() {
        let line: String = (0..row.width)
            .map(|x| char::from(b'a' + ((x + row.y) % 26) as u8))
            .collect();
        buf.set_string(0, row.y, line, Style::new());
    }
}

/// What starts when the sheet goes from `before` to `after`.
fn started(before: &Snapshot, after: &Snapshot) -> Vec<Kind> {
    let (mut fx, mouse) = (fx(), places());
    let mut buf = Buffer::empty(SCREEN);
    fx.draw(before.clone(), &mouse, &mut buf);
    assert!(fx.wait().is_none());
    fx.draw(after.clone(), &mouse, &mut buf);
    fx.playing.iter().map(|p| p.kind).collect()
}

#[test]
fn hp_changes_show_their_amount() {
    let mut hurt = sheet();
    hurt.hp = (12, 30, 0);
    let bar = (20.0 / 30.0, 12.0 / 30.0);
    assert_eq!(started(&sheet(), &hurt), [Kind::Hit { amount: 8, bar }]);
    let bar = (bar.1, bar.0);
    assert_eq!(started(&hurt, &sheet()), [Kind::Heal { amount: 8, bar }]);

    // Temporary HP take part of the damage.
    let mut shielded = sheet();
    shielded.hp = (20, 30, 5);
    let hit = started(&shielded, &hurt);
    assert!(matches!(hit[..], [Kind::Hit { amount: 13, .. }]), "{hit:?}");
}

#[test]
fn news_from_the_server_is_no_damage() {
    let mut old = sheet();
    old.refreshing = true;
    let mut new = sheet();
    new.hp = (3, 30, 0);
    assert_eq!(started(&old, &new), []);
}

#[test]
fn a_natural_20_or_1_counts_once() {
    for (natural, kind) in [
        (20, Some(Kind::Critical)),
        (1, Some(Kind::Fumble)),
        (12, None),
    ] {
        let mut rolled = sheet();
        rolled.natural = Some(natural);
        assert_eq!(started(&sheet(), &rolled), Vec::from_iter(kind));
        assert_eq!(started(&rolled, &rolled), []);
    }
}

#[test]
fn every_animation_ends_and_leaves_the_screen_as_it_was() {
    let bar = (0.8, 0.2);
    let kinds = [
        Kind::Slide {
            area: places().content.get(),
            forward: true,
        },
        Kind::Slide {
            area: SCREEN,
            forward: false,
        },
        Kind::Unfold(Rect::new(20, 5, 50, 20)),
        Kind::Cursor {
            from: Rect::new(23, 8, 76, 1),
            to: Rect::new(23, 12, 76, 1),
        },
        Kind::Hit { amount: 999, bar },
        Kind::Heal { amount: 7, bar },
        Kind::Sparks {
            from: Rect::new(30, 0, 5, 1),
            color: Color::Cyan,
        },
        Kind::Embers,
        Kind::Critical,
        Kind::Fumble,
        Kind::LongRest,
    ];
    // Also on screens where nothing fits.
    for size in [(100, 34), (80, 24), (30, 8), (3, 2)] {
        let area = Rect::new(0, 0, size.0, size.1);
        for kind in kinds {
            let (mut fx, mouse) = (fx(), places());
            let mut still = Buffer::empty(area);
            text(&mut still);
            if area != SCREEN {
                mouse.content.set(area);
                mouse.hp_bar.set(None);
            }
            fx.start(kind);
            let mut changed = false;
            let mut frames = 0;
            while fx.wait().is_some() {
                let mut buf = still.clone();
                // Rects of the last frame can reach out of a smaller screen.
                if area == SCREEN || !matches!(kind, Kind::Slide { .. }) {
                    fx.draw(sheet(), &mouse, &mut buf);
                }
                changed |= buf != still;
                fx.tick(1.0 / 60.0);
                frames += 1;
                assert!(frames < 60 * 4, "{kind:?} never ends");
            }
            // An unfolding popup needs the screen under it.
            if area == SCREEN && !matches!(kind, Kind::Unfold(_)) {
                assert!(changed, "{kind:?} shows nothing");
            }
            let mut buf = still.clone();
            fx.draw(sheet(), &mouse, &mut buf);
            assert_eq!(buf, still, "{kind:?} at {size:?}");
        }
    }
}

#[test]
fn a_key_ends_what_hides_the_screen() {
    let mut fx = fx();
    fx.long_rest();
    fx.start(Kind::Embers);
    fx.skip();
    let left: Vec<Kind> = fx.playing.iter().map(|p| p.kind).collect();
    assert_eq!(left, [Kind::Embers]);
}

#[test]
fn a_calm_app_stays_still() {
    let mut fx = fx();
    fx.look.calm = true;
    let (mouse, mut buf) = (places(), Buffer::empty(SCREEN));
    text(&mut buf);
    let still = buf.clone();
    let mut hurt = sheet();
    hurt.hp = (1, 30, 0);
    fx.draw(sheet(), &mouse, &mut buf);
    fx.draw(hurt, &mouse, &mut buf);
    fx.long_rest();
    assert_eq!(buf, still);
    assert!(fx.wait().is_none());
}

#[test]
fn the_bar_shows_that_someone_still_stands() {
    let mut buf = Buffer::empty(Rect::new(0, 0, 10, 1));
    for (part, shown) in [
        (0.0, "──────────"),
        (0.01, "╸─────────"),
        (0.55, "━━━━━╸────"),
        (1.0, "━━━━━━━━━━"),
    ] {
        let area = buf.area;
        hp_bar(&mut buf, area, part, Color::Green);
        let line: String = (0..10).map(|x| buf[(x, 0)].symbol()).collect();
        assert_eq!(line, shown, "{part}");
    }
}
