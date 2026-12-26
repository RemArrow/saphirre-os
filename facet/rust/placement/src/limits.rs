// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How big a window may be, and what an X11 program gets when it asks for another size or place.
use crate::drag::{HORIZONTAL, Size, VERTICAL, between, max, min, size};
use facet_geometry::{Margins, Point, Rect};

/// Someone who pulls an edge past the other one asks for less than nothing.
fn something(size: Size) -> Size { Size { width: if size.width < 1.0 { 1.0 } else { size.width }, height: if size.height < 1.0 { 1.0 } else { size.height } } }

/// The closest size that a window allows. If its smallest size is larger than its biggest one, the smallest counts.
pub fn allowed(wish: Size, least: Size, most: Size) -> Size {
    let wish = something(wish);
    let one = |wish, least, most| between(wish, least, max(least, most));
    Size { width: one(wish.width, least.width, most.width), height: one(wish.height, least.height, most.height) }
}

/// The same for an X11 window, whose inside is never smaller than the borders around it.
pub fn allowed_x11(wish: Size, least: Size, most: Size, borders: Option<Size>) -> Size {
    let wish = something(wish);
    let one = |wish, least, most, border: Option<f64>| max(border.map_or(least, |border| max(least, max(0.0, border))), min(most, wish));
    Size {
        width: one(wish.width, least.width, most.width, borders.map(|size| size.width)),
        height: one(wish.height, least.height, most.height, borders.map(|size| size.height)),
    }
}

/// Not larger than the area.
pub fn fitting(wish: Size, area: &Rect<f64>) -> Size {
    let most = size(area);
    Size { width: if wish.width > most.width { most.width } else { wish.width }, height: if wish.height > most.height { most.height } else { wish.height } }
}

/// What stays where it is when an X11 window gets another size or a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fixed {
    Start,
    Middle,
    End,
}

/// The gravities of X11 from 1 to 9 are the places in three rows of three. Everything else is like the first one.
fn fixed(gravity: u32) -> [Fixed; 2] {
    let one = |place| [Fixed::Start, Fixed::Middle, Fixed::End][place as usize % 3];
    let place = if (1..=9).contains(&gravity) { gravity - 1 } else { 0 };
    [one(place), one(place / 3)]
}
const CENTER: u32 = 5;
const STATIC: u32 = 10;

/// Gives an X11 window another size.
pub fn resized(window: &Rect<f64>, to: Size, gravity: u32) -> Rect<f64> {
    let now = size(window);
    let [across, down] = fixed(gravity);
    let one = |fixed, start: f64, now: f64, to: f64| match fixed {
        Fixed::Start => start,
        Fixed::Middle => (start + now / 2.0) - to / 2.0,
        Fixed::End => start + now - to,
    };
    let (x, y) = (one(across, window.left, now.width, to.width), one(down, window.top, now.height, to.height));
    Rect::new(x, y, x + to.width, y + to.height)
}

/// How far the inside of an X11 window moves to make room for its frame. The frame is in pixels of the X server, the way
/// is not.
pub fn shift(frame: &Margins<i32>, gravity: u32, scale: f64) -> Point {
    let way = |pixels: i32| f64::from(pixels) / scale;
    match gravity {
        STATIC => return Point::default(),
        CENTER => return Point { x: way(frame.left.wrapping_sub(frame.right) / 2), y: way(frame.top.wrapping_sub(frame.bottom) / 2) },
        _ => {}
    }
    let one = |fixed, before, after| match fixed {
        Fixed::Start => way(before),
        Fixed::Middle => 0.0,
        Fixed::End => -way(after),
    };
    let [across, down] = fixed(gravity);
    Point { x: one(across, frame.left, frame.right), y: one(down, frame.top, frame.bottom) }
}

// What a ConfigureWindow request is about, as in xcb.
const X: u32 = 1;
const Y: u32 = 2;
const WIDTH: u32 = 4;
const HEIGHT: u32 = 8;
const GEOMETRY: u32 = X | Y | WIDTH | HEIGHT;

/// What an X11 program would like to change about its window, and to what.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Wish {
    pub about: u32,
    pub place: Point,
    pub size: Size,
}

impl Wish {
    /// The new place of the window's inside, which is at `now`. The program doesn't know about the frame, so the place
    /// it wants is the one from before the window was shifted for it.
    pub fn place(&self, now: Point, shift: Point) -> Point {
        let mut place = now - shift;
        if self.about & X != 0 {
            place.x = self.place.x;
        }
        if self.about & Y != 0 {
            place.y = self.place.y;
        }
        place + shift
    }

    /// The new size of the window's inside.
    pub fn size(&self, now: Size) -> Size {
        Size { width: if self.about & WIDTH != 0 { self.size.width } else { now.width }, height: if self.about & HEIGHT != 0 { self.size.height } else { now.height } }
    }
}

/// Why an X11 program may not decide about its window by itself.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Reasons {
    /// It wants no frame, so it can do what it likes.
    pub frameless: bool,
    pub tiled: bool,
    pub maximized: u8,
    /// Whether the window rules say no when nothing else does, and when something else does.
    pub rules_free: bool,
    pub rules_held: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permission {
    /// What of the wish comes true. Nothing if this is 0.
    pub about: u32,
    /// The window leaves its tile for it.
    pub untile: bool,
}

impl Reasons {
    /// Maximizing and tiling is what the user wants, so a program can't undo it.
    pub fn permit(&self, about: u32) -> Permission {
        let held = !self.frameless && (self.tiled || self.maximized != 0);
        if !(if held { self.rules_held } else { self.rules_free }) {
            return Permission { about, untile: true };
        }
        // If it is maximized in one direction, the other one is still free, unless the rules forbid everything.
        let rest = match self.maximized {
            _ if self.frameless || self.tiled || self.rules_free => 0,
            VERTICAL => about & !(Y | HEIGHT),
            HORIZONTAL => about & !(X | WIDTH),
            _ => 0,
        };
        Permission { about: if rest & GEOMETRY != 0 { rest } else { 0 }, untile: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANY: Size = Size { width: 2147483647.0, height: 2147483647.0 };
    fn wide(width: f64, height: f64) -> Size { Size { width, height } }
    fn point(x: f64, y: f64) -> Point { Point { x, y } }

    #[test]
    fn between_least_and_most() {
        assert_eq!(allowed(wide(50.0, 900.0), wide(100.0, 100.0), wide(800.0, 600.0)), wide(100.0, 600.0));
        assert_eq!(allowed(wide(-50.0, 0.5), wide(0.0, 0.0), ANY), wide(1.0, 1.0));
        // A window that contradicts itself.
        assert_eq!(allowed(wide(500.0, 500.0), wide(300.0, 100.0), wide(200.0, 600.0)), wide(300.0, 500.0));
        assert!(allowed(wide(f64::NAN, 1.0), wide(0.0, 0.0), ANY).width.is_nan());
    }

    #[test]
    fn borders_need_an_inside() {
        let least = wide(3.0, 40.0);
        assert_eq!(allowed_x11(wide(1.0, 1.0), least, ANY, None), least);
        assert_eq!(allowed_x11(wide(1.0, 1.0), least, ANY, Some(wide(10.0, 30.0))), wide(10.0, 40.0));
        assert_eq!(allowed_x11(wide(500.0, 500.0), wide(300.0, 0.0), wide(200.0, 100.0), None), wide(300.0, 100.0));
        // Programs can ask for a smallest size below 0. Only a frame rules that out.
        assert_eq!(allowed_x11(wide(9.0, 9.0), wide(-5.0, -5.0), wide(-3.0, -3.0), None), wide(-3.0, -3.0));
        assert_eq!(allowed_x11(wide(9.0, 9.0), wide(-5.0, -5.0), wide(-3.0, -3.0), Some(wide(-1.0, 0.0))), wide(0.0, 0.0));
        assert_eq!(allowed_x11(wide(f64::NAN, 1.0), wide(0.0, 0.0), wide(200.0, 100.0), None), wide(200.0, 1.0));
    }

    #[test]
    fn growing_from_the_right_place() {
        let window = Rect::new(100.0, 100.0, 300.0, 200.0);
        let grown = |gravity| resized(&window, wide(300.0, 160.0), gravity);
        assert_eq!(grown(1), Rect::new(100.0, 100.0, 400.0, 260.0));
        assert_eq!(grown(2), Rect::new(50.0, 100.0, 350.0, 260.0));
        assert_eq!(grown(6), Rect::new(0.0, 70.0, 300.0, 230.0));
        assert_eq!(grown(7), Rect::new(100.0, 40.0, 400.0, 200.0));
        assert_eq!(grown(9), Rect::new(0.0, 40.0, 300.0, 200.0));
        for gravity in [0, STATIC, 11, u32::MAX] {
            assert_eq!(grown(gravity), grown(1));
        }
        assert_eq!(fitting(wide(300.0, 50.0), &window), wide(200.0, 50.0));
    }

    #[test]
    fn making_room_for_the_frame() {
        let frame = Margins { left: 6, top: 40, right: 3, bottom: 8 };
        assert_eq!(shift(&frame, 1, 2.0), point(3.0, 20.0));
        assert_eq!(shift(&frame, 2, 2.0), point(0.0, 20.0));
        assert_eq!(shift(&frame, 9, 2.0), point(-1.5, -4.0));
        // Whole pixels here, although nowhere else in the middle.
        assert_eq!(shift(&frame, CENTER, 2.0), point(0.5, 8.0));
        assert_eq!(shift(&frame, STATIC, 2.0), point(0.0, 0.0));
        assert_eq!(shift(&frame, 77, 1.0), point(6.0, 40.0));
    }

    #[test]
    fn wishes() {
        let wish = Wish { about: X | HEIGHT, place: point(10.0, 20.0), size: wide(30.0, 40.0) };
        assert_eq!(wish.place(point(100.0, 100.0), point(3.0, 20.0)), point(13.0, 100.0));
        assert_eq!(wish.size(wide(500.0, 600.0)), wide(500.0, 40.0));
    }

    #[test]
    fn what_programs_may_do() {
        let free = Reasons { frameless: false, tiled: false, maximized: 0, rules_free: false, rules_held: true };
        let all = GEOMETRY;
        assert_eq!(free.permit(all), Permission { about: all, untile: true });
        let no = Permission { about: 0, untile: false };
        assert_eq!(Reasons { tiled: true, ..free }.permit(all), no);
        assert_eq!(Reasons { maximized: 3, ..free }.permit(all), no);
        assert_eq!(Reasons { maximized: 3, frameless: true, ..free }.permit(all), Permission { about: all, untile: true });
        let tall = Reasons { maximized: VERTICAL, ..free };
        assert_eq!(tall.permit(all), Permission { about: X | WIDTH, untile: false });
        assert_eq!(tall.permit(Y | 64), no);
        assert_eq!(Reasons { rules_free: true, ..tall }.permit(all), no);
        assert_eq!(Reasons { rules_held: false, ..tall }.permit(all), Permission { about: all, untile: true });
        assert_eq!(Reasons { rules_free: true, ..free }.permit(all), no);
    }
}
