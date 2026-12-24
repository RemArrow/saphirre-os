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
