// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::shake::Detector;
use crate::slide::{Path, within};
use crate::spring::{Spring, State};
use crate::time::{Clock, Timeline};
use crate::zoom::{Neighbours, Place, Push, Tracking, step, translation};
use facet_geometry::{Point, Rect};

const MS: i64 = 1_000_000;

fn at(x: i32, y: i32) -> Place { Place { x, y } }

#[test]
fn clock_goes_with_the_frames() {
    let mut clock = Clock::default();
    assert_eq!(clock.tick(5 * MS, 0), 0);
    assert_eq!(clock.tick(12 * MS, 0), 7);
    // Half a millisecond waits for the other half.
    assert_eq!((clock.tick(12 * MS + MS / 2, 0), clock.tick(13 * MS, 0)), (0, 1));
    // Time doesn't go back.
    assert_eq!((clock.tick(3 * MS, 0), clock.tick(15 * MS, 0)), (0, 2));
    // After a pause, one frame at 50 Hz, and never more than one at 60 Hz for faster displays.
    assert_eq!((clock.tick(900 * MS, 50_000), clock.tick(1800 * MS, 240_000)), (20, 16));
}

#[test]
fn timeline_ends_and_turns_around() {
    let mut line = Timeline { duration: 100, strict_target: true, ..Timeline::default() };
    line.advance(0, 0);
    line.advance(30 * MS, 0);
    assert_eq!((line.elapsed, line.position()), (30, 0.3));
    line.set_direction(true);
    assert_eq!((line.elapsed, line.position()), (70, 1.0 - 0.7));
    line.set_duration(200);
    assert_eq!(line.elapsed, 140);
    line.advance(900 * MS, 0);
    assert!(line.done && line.elapsed == 200 && line.position() == 0.0);
    // Strict: it stays done. Relaxed: it goes on.
    line.set_direction(false);
    assert!(line.done);
    line.strict_target = false;
    line.set_direction(true);
    assert!(!line.done || line.elapsed == line.duration);
    line.set_elapsed(500);
    assert!(line.done && line.elapsed == 200);
    line.reset();
    assert!(!line.done && line.elapsed == 0);
}

#[test]
fn only_a_shaken_pointer_counts() {
    let mut detector = Detector::default();
    let mut shake = |width: f64, interval: i64| {
        detector.reset();
        (0..40).any(|i| detector.update(Point { x: f64::from(i % 2) * width, y: 0.0 }, i64::from(i) * 20_000, interval, 4.0))
    };
    assert!(shake(200.0, 1_000_000));
    assert!(!shake(90.0, 1_000_000), "too small");
    assert!(!shake(200.0, 60_000), "too slow");
    // A long way in one direction
    assert!(!(0..40).any(|i| detector.update(Point { x: f64::from(i) * 200.0, y: 0.0 }, i64::from(i) * 20_000, 1_000_000, 4.0)));
}

#[test]
fn zoom_arrives_exactly() {
    assert_eq!(step(1.0, 2.0, 1.0, 50, 100), 1.5);
    assert_eq!(step(1.9, 2.0, 1.0, 50, 100), 2.0);
    assert_eq!(step(1.2, 1.0, 2.0, 50, 100), 1.0);
}

#[test]
fn zoom_follows_the_pointer() {
    let size = at(1000, 600);
    assert_eq!(translation(Tracking::Proportional, 2.0, at(500, 100), size), at(-500, -100));
    assert_eq!(translation(Tracking::Centered, 2.0, at(500, 100), size), at(-500, 0));
    assert_eq!(translation(Tracking::CenteredStrict, 2.0, at(500, 100), size), at(-500, 100));
    assert_eq!(translation(Tracking::Disabled, 2.0, at(1000, 600), size), at(-1000, -600));
    use Tracking::*;
    assert_eq!([-1, 0, 1, 2, 3, 4, 5].map(Tracking::new), [Proportional, Proportional, Centered, Proportional, Disabled, CenteredStrict, Proportional]);
}

#[test]
fn zoom_is_pushed_at_the_edge() {
    let (size, screen) = (at(1000, 600), Rect::new(0, 0, 1000, 600));
    let mut push = Push { zoom: 1.0, fixed: at(0, 0), movement: at(0, 0) };
    // The place under the pointer stays where it is.
    assert_eq!(push.aim(2.0, at(400, 300), size), at(400, 300));
    assert_eq!(push.push(at(400, 300), &screen, Neighbours::default()), at(-400, -300));
    let place = push.aim(2.0, at(702, 300), size);
    assert_eq!(place, at(1004, 300));
    let mut other = push;
    assert_eq!(push.push(place, &screen, Neighbours::default()), at(-404, -300));
    assert_eq!(other.push(place, &screen, Neighbours { right: true, ..Neighbours::default() }), at(-400, -300));
}

#[test]
fn springs_come_to_rest() {
    let spring = Spring { step: 0.01, anchor: 100.0, strength: 200.0, damping: 2.0 * 200.0_f64.sqrt() * 1.1 };
    let (mut last, mut part) = ([State::default(); 2], 1.0);
    spring.advance(&mut last, &mut part, 5);
    assert_eq!(part, 0.5);
    assert!(last[0].position == 0.0 && last[1].position > 0.0 && last[1].velocity > 0.0);
    let mut highest = 0.0_f64;
    for _ in 0..200 {
        spring.advance(&mut last, &mut part, 10);
        highest = highest.max(last[1].position);
    }
    assert!((last[1].position - 100.0).abs() < 0.01 && highest <= 100.0, "{last:?}");
}

#[test]
fn slides_take_the_shorter_way() {
    let path = |from: (f64, f64), to: (f64, f64)| {
        let path = Path { start: Point { x: from.0, y: from.1 }, end: Point { x: to.0, y: to.1 } }.shortest(at(4, 3));
        ((path.start.x, path.start.y), (path.end.x, path.end.y))
    };
    assert_eq!(path((0.0, 0.0), (1.0, 1.0)), ((0.0, 0.0), (1.0, 1.0)));
    // From the first to the last goes left, which is from the one after the last.
    assert_eq!(path((0.0, 0.0), (3.0, 2.0)), ((4.0, 3.0), (3.0, 2.0)));
    assert_eq!(path((3.0, 2.0), (0.0, 0.0)), ((3.0, 2.0), (4.0, 3.0)));
    // Half the way around is as good in both directions.
    assert_eq!(path((0.0, 0.0), (2.0, 0.0)), ((0.0, 0.0), (2.0, 0.0)));
    assert_eq!(path((4.5, 0.0), (5.0, 0.0)), ((0.5, 0.0), (1.0, 0.0)));
}

#[test]
fn fingers_stop_at_the_last_desktop() {
    let place = |x: f64, around: bool| within(Point { x, y: 0.0 }, at(3, 1), around).x;
    assert_eq!((place(-0.5, false), place(1.25, false), place(2.5, false)), (0.0, 1.25, 2.0));
    assert_eq!((place(-0.5, true), place(1.25, true), place(2.5, true), place(-6.0, true)), (2.5, 1.25, 2.5, 0.0));
}

mod animate {
    use crate::animate::{Attribute, Change, Extent, Meta, Pair, Running, extent};

    #[test]
    fn numbers_in_meta() {
        let mut meta = Meta(0);
        for (kind, value) in [(0, 0x15), (1, 0x2a), (3, 7), (5, 1), (9, 9)] {
            meta.set(kind, value);
        }
        assert_eq!(meta, Meta(0x15 << 5 | 0xa | 1 << 11 | 1 << 13));
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 7].map(|kind| meta.get(kind)), [0x15, 0xa, 0, 1, 0, 1, 2, 0]);
        // The axis has the same place as two of the others.
        meta.set(6, 5);
        meta.set(5, 0);
        assert_eq!(meta, Meta(0x15 << 5 | 0xa | 1 << 10));
    }
    use facet_geometry::{Point, Rect};

    const SCREEN: Rect<f64> = Rect { left: 1000.0, top: 0.0, right: 2000.0, bottom: 800.0 };
    const WINDOW: Rect<f64> = Rect { left: 1100.0, top: 100.0, right: 1300.0, bottom: 200.0 };
    const MISSING: Pair = Pair { at: [0.0, 0.0], given: false };
    const LEFT: u32 = 1;
    const TOP: u32 = 2;
    const RIGHT: u32 = 4;
    const BOTTOM: u32 = 8;

    fn pair(x: f32, y: f32) -> Pair { Pair { at: [x, y], given: true } }
    fn change(attribute: Attribute, meta: u32, from: Pair, to: Pair) -> Change { Change { attribute, meta: Meta(meta), from, to } }
    fn started(change: Change) -> Running { Running { change, reaches: [0.0, 1.0] } }

    #[test]
    fn missing_values_come_from_the_window() {
        let complete = |attribute: Attribute, meta: u32, mut from: Pair, mut to: Pair| {
            let mut meta = Meta(meta);
            attribute.complete(&mut meta, [Some(&mut from), Some(&mut to)], &SCREEN, &WINDOW);
            (meta.0, from, to)
        };
        let corner = RIGHT | BOTTOM;
        assert_eq!(complete(Attribute::Opacity, 0, pair(0.0, 0.0), MISSING), (0, pair(0.0, 0.0), pair(1.0, 1.0)));
        assert_eq!(complete(Attribute::Size, 0, MISSING, pair(5.0, 6.0)), (0, pair(200.0, 100.0), pair(5.0, 6.0)));
        assert_eq!(complete(Attribute::Position, 0, MISSING, MISSING), (corner << 5 | corner, pair(1300.0, 200.0), pair(1300.0, 200.0)));
        assert_eq!(complete(Attribute::Rotation, TOP, MISSING, pair(90.0, 0.0)), (TOP << 5 | TOP, pair(0.0, 0.0), pair(90.0, 0.0)));
        assert_eq!(complete(Attribute::CrossFade, 0, MISSING, MISSING), (0, pair(0.0, 0.0), pair(1.0, 0.0)));
        // Parts of the screen: both of the start, and the height of the target.
        let relative = 0b1011 << 10;
        assert_eq!(complete(Attribute::Position, relative, pair(0.5, 0.25), pair(7.0, 0.5)).1, pair(1500.0, 200.0));
        assert_eq!(complete(Attribute::Position, relative, pair(0.5, 0.25), pair(7.0, 0.5)).2, pair(7.0, 400.0));
        assert_eq!(complete(Attribute::Scale, relative, pair(0.5, 0.25), pair(7.0, 0.5)).1, pair(2.5, 2.0));
        assert_eq!(complete(Attribute::Translation, relative, pair(0.5, 0.25), pair(7.0, 0.5)).1, pair(100.0, 25.0));
    }

    #[test]
    fn scaled_windows_stay_at_their_anchor() {
        let half = |meta| change(Attribute::Scale, meta, pair(0.0, 0.0), pair(1.0, 1.0)).motion(0.5, 0.5, &WINDOW);
        assert_eq!((half(0).by, half(0).scale), (Point { x: 50.0, y: 25.0 }, Point { x: 0.5, y: 0.5 }));
        assert_eq!(half(LEFT | TOP).by, Point { x: 0.0, y: 0.0 });
        assert_eq!(half(RIGHT | BOTTOM).by, Point { x: 100.0, y: 50.0 });
        // Less than 0 leaves a direction alone.
        let flat = change(Attribute::Size, LEFT, pair(100.0, -1.0), pair(200.0, -1.0)).motion(0.5, 0.5, &WINDOW);
        assert_eq!((flat.by, flat.scale), (Point { x: 0.0, y: 0.0 }, Point { x: 0.75, y: 1.0 }));
    }

    #[test]
    fn moved_windows_take_their_anchor_along() {
        let corner = (LEFT | TOP) << 5 | LEFT | TOP;
        let moves = change(Attribute::Position, corner, pair(1100.0, 100.0), pair(1500.0, 300.0));
        assert_eq!(moves.motion(0.5, 0.5, &WINDOW).by, Point { x: 200.0, y: 100.0 });
        assert_eq!(change(Attribute::Translation, 0, pair(-10.0, 0.0), pair(10.0, 40.0)).motion(0.75, 0.75, &WINDOW).by, Point { x: 5.0, y: 30.0 });
        // From the upper left corner to the middle.
        let turn = change(Attribute::Rotation, (LEFT | TOP) << 5, pair(0.0, 0.0), pair(90.0, 0.0)).turn(0.5, &WINDOW);
        assert_eq!((turn.angle, turn.around), (45.0, Point { x: 50.0, y: 25.0 }));
    }

    #[test]
    fn clipping_opens_from_the_anchor() {
        let window = Rect::new(100, 100, 300, 200);
        let opens = |meta| change(Attribute::Clip, meta, pair(0.0, 1.0), pair(1.0, 1.0)).clip(&window, 0.5);
        let left = (LEFT | TOP) << 5 | LEFT | TOP;
        assert_eq!((opens(left), opens(0)), (Rect::new(100, 100, 200, 200), Rect::new(150, 100, 250, 200)));
        assert_eq!(opens((RIGHT | TOP) << 5 | RIGHT | TOP), Rect::new(200, 100, 300, 200));
    }

    #[test]
    fn everything_an_animation_reaches_is_redrawn() {
        let shadow = Rect::new(1090.0, 90.0, 1310.0, 210.0);
        let of = |running: &[Running]| extent(running, &WINDOW, &shadow);
        let fades = started(change(Attribute::Opacity, 0, pair(0.0, 0.0), pair(1.0, 1.0)));
        let turns = started(change(Attribute::Rotation, 0, pair(0.0, 0.0), pair(90.0, 0.0)));
        let own = started(change(Attribute::Generic, 0, pair(0.0, 0.0), pair(1.0, 1.0)));
        assert_eq!(of(&[]).0, Extent::Nothing);
        assert_eq!(of(&[fades]), (Extent::Window, shadow));
        // In any order, also when the last one alone would need less.
        assert_eq!((of(&[turns, fades]).0, of(&[fades, turns]).0), (Extent::AllScreens, Extent::AllScreens));
        assert_eq!(of(&[turns, own, fades]).0, Extent::Scene);

        // Twice as large around the middle, and in both directions, although both values are the same.
        let grows = started(change(Attribute::Scale, 0, pair(1.0, 1.0), pair(2.0, 2.0)));
        assert_eq!(of(&[grows]).1, Rect::new(979.0, 29.0, 1421.0, 271.0));
        let springs = Running { reaches: [0.0, 1.1], ..started(change(Attribute::Scale, LEFT | TOP, pair(0.0, 0.0), pair(1.0, 1.0))) };
        let area = of(&[springs]).1;
        assert!((area.left - 1088.0).abs() < 0.001 && (area.right - 1332.0).abs() < 0.001, "{area:?}");

        let slides = started(change(Attribute::Translation, 0, pair(0.0, 0.0), pair(100.0, 0.0)));
        assert_eq!(of(&[slides]).1, Rect::new(1089.0, 89.0, 1411.0, 211.0));
        // Something small that moves, which once was nowhere at all.
        let shrinks = started(change(Attribute::Scale, 0, pair(0.05, 0.05), pair(0.1, 0.1)));
        let area = of(&[shrinks, slides]).1;
        assert!(area.left < 1189.0 && area.right > 1311.0 && area.top < 144.0 && area.bottom > 156.0, "{area:?}");
        // A window without a height can't be made higher by a factor.
        let flat = Rect::new(1100.0, 100.0, 1300.0, 100.0);
        let taller = started(change(Attribute::Size, 0, pair(100.0, 100.0), pair(200.0, 200.0)));
        assert_eq!(extent(&[taller], &flat, &flat).0, Extent::AllScreens);
    }
}

mod lamp {
    use crate::lamp::{Goal, Side, Surroundings, aim, bend};
    use crate::zoom::Place;
    use facet_geometry::Rect;
    use facet_geometry::quads::{Quad, Vertex};

    const WINDOW: Rect<i32> = Rect { left: 100, top: 100, right: 500, bottom: 400 };
    const SCREEN: Rect<f64> = Rect { left: 0.0, top: 0.0, right: 1000.0, bottom: 800.0 };

    #[test]
    fn without_an_icon_the_pointer_is_the_goal() {
        let to = |x, y| {
            let Goal { icon, side } = aim(&WINDOW, &Rect::default(), &Surroundings { pointer: Place { x, y }, ..Default::default() });
            (icon.left, icon.top, side)
        };
        // From inside, to the nearest border.
        assert_eq!([to(120, 250), to(300, 110), to(300, 399), to(480, 250)], [(100, 250, Side::Left), (300, 100, Side::Top), (300, 400, Side::Bottom), (500, 250, Side::Right)]);
        assert_eq!([to(50, 250), to(300, 90), to(300, 600), to(700, 250)], [(50, 250, Side::Left), (300, 90, Side::Top), (300, 600, Side::Bottom), (700, 250, Side::Right)]);
        // The borders that don't belong to it any more.
        assert_eq!([to(300, 400), to(500, 250)], [(300, 400, Side::Bottom), (500, 250, Side::Right)]);
    }

    #[test]
    fn icons_are_where_their_panel_is() {
        let icon = Rect::new(300, 760, 340, 800);
        let mut around = Surroundings { panel: Rect::new(0.0, 760.0, 1000.0, 800.0), panel_screen: SCREEN, window_screen: SCREEN, icon_screen: SCREEN, ..Default::default() };
        assert_eq!(aim(&WINDOW, &icon, &around), Goal { icon, side: Side::Bottom });
        around.panel_hidden = true;
        assert_eq!(aim(&WINDOW, &icon, &around).icon, Rect::new(300, 800, 340, 840));
        around.panel = Rect::new(0.0, 0.0, 40.0, 800.0);
        assert_eq!(aim(&WINDOW, &Rect::new(0, 300, 40, 340), &around), Goal { icon: Rect::new(-40, 300, 0, 340), side: Side::Left });
        // Without a panel, the edge of the screen says it.
        around.panel = Rect::default();
        assert_eq!([aim(&WINDOW, &icon, &around).side, aim(&WINDOW, &Rect::new(960, 300, 1000, 340), &around).side], [Side::Bottom, Side::Right]);
    }

    #[test]
    fn windows_end_in_their_icon() {
        let whole = Quad([(0.0, 0.0), (400.0, 0.0), (400.0, 300.0), (0.0, 300.0)].map(|(x, y)| Vertex { x, y, u: 0.0, v: 0.0 }));
        let corners = |icon, side, progress| {
            let mut quads = [whole];
            bend(&mut quads, &WINDOW, &Goal { icon, side }, progress);
            quads[0].0.map(|corner| (corner.x, corner.y))
        };
        let below = Rect::new(300, 760, 340, 800);
        assert_eq!(corners(below, Side::Bottom, 0.0), whole.0.map(|corner| (corner.x, corner.y)));
        assert_eq!(corners(below, Side::Bottom, 1.0), [(200.0, 660.0), (240.0, 660.0), (240.0, 660.0), (200.0, 660.0)]);
        assert_eq!(corners(Rect::new(0, 200, 40, 240), Side::Left, 1.0), [(-60.0, 100.0), (-60.0, 100.0), (-60.0, 140.0), (-60.0, 140.0)]);
        // The lower end goes first.
        let half = corners(below, Side::Bottom, 0.5);
        assert!(half[0].1 < half[3].1 - 300.0 && half[3].0 > half[0].0, "{half:?}");
        // Corners behind the edge of a panel don't fly away, and ones right at it don't get lost.
        let covered = corners(Rect::new(300, 390, 340, 430), Side::Bottom, 0.5);
        assert_eq!((covered[2], covered[3]), ((240.0, 290.0), (200.0, 290.0)));
        assert_eq!(corners(Rect::new(300, 400, 340, 440), Side::Bottom, 0.0)[3], (0.0, 300.0));
    }
}

mod notice {
    use crate::notice::{Obstacle, way_out};
    use facet_geometry::{Point, Rect};

    const SCREEN: Rect<f64> = Rect { left: 0.0, top: 0.0, right: 1000.0, bottom: 800.0 };

    fn at(x: f64, y: f64) -> Rect<f64> { Rect::new(x, y, x + 200.0, y + 100.0) }

    #[test]
    fn notifications_leave_by_the_nearest_side() {
        let way = |x, y| way_out(&at(x, y), &SCREEN, &[]);
        assert_eq!([way(10.0, 10.0), way(790.0, 300.0)], [Point { x: -200.0, y: 0.0 }, Point { x: 200.0, y: 0.0 }]);
        assert_eq!([way(400.0, 10.0), way(400.0, 690.0)], [Point { x: 0.0, y: -100.0 }, Point { x: 0.0, y: 100.0 }]);
        // Further inside, half of the way is enough to the side, and none up or down.
        assert_eq!([way(150.0, 10.0), way(400.0, 200.0)], [Point { x: -100.0, y: 0.0 }, Point { x: 0.0, y: 0.0 }]);
    }

    #[test]
    fn they_go_behind_what_is_next_to_them() {
        let panel = |area| Obstacle { area, panel: true };
        let bottom = panel(Rect::new(0.0, 760.0, 1000.0, 800.0));
        let right = panel(Rect::new(950.0, 0.0, 1000.0, 800.0));
        let below = Obstacle { area: at(400.0, 650.0), panel: false };
        assert_eq!(way_out(&at(400.0, 640.0), &SCREEN, &[right, bottom]), Point { x: 0.0, y: 20.0 });
        assert_eq!(way_out(&at(740.0, 640.0), &SCREEN, &[right, bottom]), Point { x: 10.0, y: 0.0 });
        assert_eq!(way_out(&at(400.0, 540.0), &SCREEN, &[bottom, below]), Point { x: 0.0, y: 0.0 });
        // The nearest one counts, and one that is too far away doesn't.
        assert_eq!(way_out(&at(400.0, 640.0), &SCREEN, &[bottom, panel(Rect::new(0.0, 750.0, 1000.0, 760.0))]), Point { x: 0.0, y: 10.0 });
        assert_eq!(way_out(&at(400.0, 500.0), &SCREEN, &[bottom]), Point { x: 0.0, y: 0.0 });
    }
}
