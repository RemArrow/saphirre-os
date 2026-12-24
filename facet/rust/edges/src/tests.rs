// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use facet_geometry::{Point, Rect};

const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect<i32> { Rect { left, top, right, bottom } }
const LEFT_SCREEN: Rect<i32> = rect(0, 0, 1920, 1080);
const RIGHT_SCREEN: Rect<i32> = rect(1920, 0, 3840, 1080);
const BOTH: [Rect<i32>; 2] = [LEFT_SCREEN, RIGHT_SCREEN];

fn screen(area: Rect<i32>, all_corners: bool) -> Screen { Screen { area, full: rect(0, 0, 3840, 1080), offset: 40, target: 8, all_corners } }
fn side(area: Rect<i32>, border: Border, all_corners: bool) -> Vec<(Border, Rect<i32>)> {
    let found = screen(area, all_corners).side(border, &BOTH);
    found.parts[..found.len].iter().map(|part| (Border(part.border), part.geometry)).collect()
}

#[test]
fn there_is_no_edge_between_two_screens() {
    assert_eq!(side(LEFT_SCREEN, RIGHT, false), []);
    assert_eq!(side(RIGHT_SCREEN, LEFT, true), []);
}

#[test]
fn outer_edges_leave_room_for_their_corners() {
    let corners_and_side = [
        (TOP_LEFT, rect(0, 0, 8, 8)),
        (BOTTOM_LEFT, rect(0, 1072, 8, 1080)),
        (LEFT, rect(0, 40, 8, 1040)),
    ];
    assert_eq!(side(LEFT_SCREEN, LEFT, false), corners_and_side);
    // The top goes on to the next screen, so it is only shorter at its outer end.
    assert_eq!(side(LEFT_SCREEN, TOP, false), [(TOP, rect(40, 0, 1920, 8))]);
    // With corners on every screen, both ends are.
    assert_eq!(side(LEFT_SCREEN, TOP, true), [(TOP, rect(40, 0, 1880, 8))]);
    assert_eq!(side(LEFT_SCREEN, LEFT, true), corners_and_side[2..]);
}

#[test]
fn a_hidden_panel_gets_the_pixels_next_to_it() {
    let frame = Rect { left: 100.4, top: 1040.0, right: 900.6, bottom: 1080.0 };
    assert_eq!(BOTTOM.panel(LEFT_SCREEN, frame), Some(rect(100, 1079, 901, 1080)));
    assert_eq!(TOP_LEFT.panel(LEFT_SCREEN, frame), None);
}

#[test]
fn progress_goes_up_to_256() {
    let area = LEFT.approach(LEFT_SCREEN, 40);
    let at = |x| LEFT.progress(area, Point { x, y: 500.0 }, 40);
    assert_eq!([at(0.0), at(20.0), at(39.9), at(40.0)], [Some(256), Some(128), Some(1), None]);
}

#[test]
fn only_the_outermost_pixels_count() {
    let corner = BOTTOM_RIGHT.approach(LEFT_SCREEN, 8);
    assert!(BOTTOM_RIGHT.hit(corner, Pixel { x: 1919, y: 1079 }));
    assert!(!BOTTOM_RIGHT.hit(corner, Pixel { x: 1918, y: 1079 }));
    assert!(!BOTTOM_RIGHT.hit(corner, Pixel { x: 1920, y: 1079 }));
}

const PATIENCE: Patience = Patience { delay: 75_000, cooldown: 350_000 };
const HERE: Pixel = Pixel { x: 0, y: 500 };

#[test]
fn an_edge_has_to_be_pushed_for_a_while() {
    let mut attempt = Attempt::default();
    let mut push = |now, pos| attempt.check(pos, now, true, false, PATIENCE);
    assert_eq!([push(0, HERE), push(74_999, HERE), push(75_000, HERE)], [Contact::Push, Contact::Push, Contact::Trigger]);
    // It rests, and longer if the pointer stays.
    assert_eq!([push(100_000, HERE), push(374_999, HERE)], [Contact::Nothing; 2]);
    assert_eq!([push(649_999, HERE), push(724_999, HERE)], [Contact::Push, Contact::Trigger]);
}

#[test]
fn sliding_along_an_edge_is_not_pushing() {
    let mut attempt = Attempt::default();
    let far = Pixel { x: 0, y: 531 };
    assert_eq!(attempt.check(HERE, 0, true, false, PATIENCE), Contact::Push);
    assert_eq!(attempt.check(far, 80_000, true, false, PATIENCE), Contact::Push);
    assert_eq!(attempt.check(far, 90_000, true, false, PATIENCE), Contact::Trigger);
}

#[test]
fn leaving_ends_the_attempt_only_when_far_away() {
    for (x, then) in [(30, Contact::Trigger), (31, Contact::Push)] {
        let mut attempt = Attempt::default();
        attempt.check(HERE, 0, true, false, PATIENCE);
        assert_eq!(attempt.check(Pixel { x, ..HERE }, 10_000, false, false, PATIENCE), Contact::Nothing);
        assert_eq!(attempt.check(HERE, 80_000, true, false, PATIENCE), then);
    }
}

#[test]
fn without_pushing_back_an_edge_triggers_at_once() {
    assert_eq!(Attempt::default().check(HERE, 0, true, true, PATIENCE), Contact::Trigger);
}

#[test]
fn the_pointer_is_pushed_inwards_and_comes_out_opposite() {
    let size = Pixel { x: 3840, y: 1080 };
    let corner = Pixel { x: 0, y: 1079 };
    assert_eq!(BOTTOM_LEFT.push(corner, Pixel { x: 1, y: 1 }), Pixel { x: 1, y: 1078 });
    assert_eq!(BOTTOM_LEFT.warp(corner, size, true, true), Pixel { x: 3837, y: 2 });
    assert_eq!(BOTTOM_LEFT.warp(corner, size, false, true), Pixel { x: 0, y: 2 });
}
