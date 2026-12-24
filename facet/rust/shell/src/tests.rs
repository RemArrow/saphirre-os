// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use facet_geometry::{Margins, Point};
use keyboard::{keyboard, suggestions};
use panel::Panel;
use popup::Positioner;

const fn rect(left: f64, top: f64, right: f64, bottom: f64) -> Rect<f64> { Rect { left, top, right, bottom } }
const SCREEN: Rect<f64> = rect(0.0, 0.0, 1920.0, 1080.0);
const OUTPUT: Rect<i32> = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };

/// A menu below a button.
fn menu(left: i32, top: i32) -> Positioner {
    Positioner {
        rect: Rect { left, top, right: left + 100, bottom: top + 30 },
        offset: Point { x: 0.0, y: 0.0 },
        size: Size { width: 200.0, height: 300.0 },
        parent_scale: 1.0,
        popup_scale: 1.0,
        anchor: BOTTOM | LEFT,
        gravity: BOTTOM | RIGHT,
        flip: 0,
        slide: 0,
        resize: 0,
    }
}

#[test]
fn a_menu_opens_below_its_button() {
    assert_eq!(menu(500, 100).place(SCREEN), rect(500.0, 130.0, 700.0, 430.0));
    // Without permission it stays there, even if nobody can see it.
    assert_eq!(menu(1900, 1000).place(SCREEN), rect(1900.0, 1030.0, 2100.0, 1330.0));
}

#[test]
fn a_menu_without_room_flips_slides_or_shrinks() {
    let near_corner = menu(1800, 1000);
    assert_eq!(Positioner { flip: 3, ..near_corner }.place(SCREEN), rect(1700.0, 700.0, 1900.0, 1000.0));
    assert_eq!(Positioner { slide: 3, ..near_corner }.place(SCREEN), rect(1720.0, 780.0, 1920.0, 1080.0));
    assert_eq!(Positioner { resize: 3, ..near_corner }.place(SCREEN), rect(1800.0, 1030.0, 1920.0, 1080.0));
    // Flipping to where there is no room either would not help, so the next thing is tried.
    let tall = Positioner { size: Size { width: 200.0, height: 1060.0 }, flip: 2, slide: 2, ..menu(500, 1000) };
    assert_eq!(tall.place(SCREEN), rect(500.0, 20.0, 700.0, 1080.0));
}

#[test]
fn popups_follow_the_scales_of_both_windows() {
    let scaled = Positioner { parent_scale: 2.0, popup_scale: 1.5, ..menu(500, 100) };
    let place = scaled.place(SCREEN);
    assert_eq!((place.left, place.top, place.bottom), (250.0, 65.0, 265.0));
}

#[test]
fn panels_take_their_space_one_after_the_other() {
    let mut work = OUTPUT;
    let bottom = Panel { size: Size { width: 0.0, height: 44.0 }, anchor: LEFT | RIGHT | BOTTOM, zone: 44.0, edge: BOTTOM, ..Default::default() };
    assert_eq!(bottom.place(OUTPUT, &mut work), rect(0.0, 1036.0, 1920.0, 1080.0));
    let side = Panel {
        size: Size { width: 60.0, height: 0.0 },
        margins: Margins { left: 5.5, top: 10.0, right: 0.0, bottom: 10.0 },
        anchor: LEFT | TOP | BOTTOM,
        zone: 60.0,
        edge: LEFT,
        ..Default::default()
    };
    assert_eq!(side.place(OUTPUT, &mut work), rect(5.5, 10.0, 65.5, 1026.0));
    assert_eq!(work, Rect { left: 65, top: 0, right: 1920, bottom: 1036 });
    // The wallpaper lies behind both.
    let wallpaper = Panel { anchor: 15, zone: -1.0, ..Default::default() };
    assert_eq!(wallpaper.place(OUTPUT, &mut work), SCREEN);
}

#[test]
fn a_panel_without_room_takes_nothing() {
    let mut work = OUTPUT;
    let margins = Margins { left: 0.0, top: 600.0, right: 0.0, bottom: 600.0 };
    let panel = Panel { margins, anchor: 15, zone: 10.0, edge: TOP, ..Default::default() };
    assert!(panel.place(OUTPUT, &mut work).is_empty());
    assert_eq!(work, OUTPUT);
}

#[test]
fn the_keyboard_covers_no_panel() {
    let bar = Panel { anchor: 15, keyboard: rect(300.0, 700.0, 1600.0, 1080.0), ..Default::default() };
    assert_eq!(bar.place(OUTPUT, &mut OUTPUT.clone()).bottom, 700.0);
    assert_eq!(Panel { zone: -1.0, ..bar }.place(OUTPUT, &mut OUTPUT.clone()).bottom, 1080.0);
}

#[test]
fn the_keyboard_is_at_the_bottom() {
    let area = rect(100.0, 0.0, 1920.0, 1036.0);
    assert_eq!(keyboard(rect(0.0, 0.0, 1000.0, 300.0), area, SCREEN), rect(510.0, 736.0, 1510.0, 1036.0));
    assert_eq!(keyboard(rect(0.0, 0.0, 1900.0, 300.0), area, SCREEN), rect(10.0, 736.0, 1910.0, 1036.0));
}

#[test]
fn suggestions_do_not_hide_the_text() {
    let size = Size { width: 300.0, height: 100.0 };
    assert_eq!(suggestions(size, rect(500.0, 500.0, 502.0, 520.0), SCREEN), rect(500.0, 520.0, 800.0, 620.0));
    assert_eq!(suggestions(size, rect(1800.0, 1040.0, 1802.0, 1060.0), SCREEN), rect(1620.0, 940.0, 1920.0, 1040.0));
}
