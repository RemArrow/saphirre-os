// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a window goes when it gets maximized, in one direction or in both, and where it was before.
use crate::area::{Span, rect, spans};
use crate::drag::{HORIZONTAL, Size, VERTICAL, max, size};
use facet_geometry::Rect;

/// Takes the edges in some directions from one rectangle, and the others from another.
pub fn mix(free: &Rect<f64>, held: &Rect<f64>, directions: u8) -> Rect<f64> {
    let ([x, y], held) = (spans(free), spans(held));
    rect([if directions & HORIZONTAL != 0 { held[0] } else { x }, if directions & VERTICAL != 0 { held[1] } else { y }])
}

/// The new place of a Wayland window that was maximized in some directions (`old`) and is now in others (`new`). `saved` is
/// where it was before. If nobody knows, it is empty, and then the program decides about its size: 0 asks it to.
pub fn wayland(window: &Rect<f64>, area: &Rect<f64>, saved: &Rect<f64>, least: Size, old: u8, new: u8) -> Rect<f64> {
    let known = !saved.is_empty();
    let ([x, y], area, saved) = (spans(window), spans(area), spans(saved));
    let one = |direction, window: Span, area: Span, saved: Span, least| {
        if new & direction != 0 {
            area
        } else if old & direction == 0 {
            window
        } else if known {
            let sized = Span { from: window.from, to: window.from + max(saved.length(), least) };
            sized.starting_at(saved.center() - sized.length() / 2.0)
        } else {
            Span { from: area.from, to: area.from }
        }
    };
    rect([one(HORIZONTAL, x, area[0], saved[0], least.width), one(VERTICAL, y, area[1], saved[1], least.height)])
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub to: Rect<f64>,
    /// Nobody knows where the window was. It needs a free place, and `to` only says how big it should be.
    pub search: bool,
}

/// The same for an X11 window. `window` is where it is, and `wanted` where it was told to be.
pub fn x11(window: &Rect<f64>, wanted: &Rect<f64>, area: &Rect<f64>, saved: &Rect<f64>, old: u8, new: u8) -> Step {
    let at = |x: f64, y: f64, width: f64, height: f64| Step { to: Rect::new(x, y, x + width, y + height), search: false };
    let look = |width: f64, height: f64| Step { to: Rect::new(0.0, 0.0, width, height), search: true };
    let (now, room, before) = (size(window), size(area), size(saved));
    // KWin loses what is behind the point in these places, and only there.
    let whole = |number: f64| f64::from(number as i32);
    match new {
        VERTICAL if old & HORIZONTAL == 0 => at(window.left, area.top, now.width, room.height),
        VERTICAL if before.width == 0.0 => look(now.width * 2.0 / 3.0, room.height),
        VERTICAL => at(saved.left, area.top, whole(before.width), whole(room.height)),
        HORIZONTAL if old & VERTICAL == 0 => at(area.left, window.top, room.width, now.height),
        HORIZONTAL if before.height == 0.0 => look(room.width, now.height * 2.0 / 3.0),
        HORIZONTAL => at(whole(area.left), whole(saved.top), whole(room.width), whole(before.height)),
        0 => {
            // If it was maximized in one direction, there may be nothing saved for the other one.
            let free = mix(wanted, saved, old);
            if !free.is_empty() {
                return Step { to: free, search: false };
            }
            let one = |before: f64, room: f64| whole(if before > 0.0 { before } else { room * 2.0 / 3.0 });
            look(one(before.width, room.width), one(before.height, room.height))
        }
        _ => Step { to: *area, search: false },
    }
}

/// How a new window gets maximized that is too large for its place.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Oversize {
    pub maximized: u8,
    /// It only wants to be big, so it is made to fit instead.
    pub fit: bool,
}

/// `area` is the place for windows, `screen` all of the screen and `all` everything around all screens. `asked` are the
/// directions that the program wants anyway.
///
/// A window that is larger than the screen even without its frame wants no maximizing, as long as it can be moved around on
/// several screens.
pub fn oversize(window: Size, inside: Size, area: Size, screen: Size, all: Size, asked: u8) -> Oversize {
    let mut result = Oversize { maximized: asked, fit: false };
    for (direction, window, inside, area, screen, all) in [
        (HORIZONTAL, window.width, inside.width, area.width, screen.width, all.width),
        (VERTICAL, window.height, inside.height, area.height, screen.height, all.height),
    ] {
        if window >= area {
            result.maximized |= direction;
        }
        if window < all && inside > screen + 1.0 {
            result.maximized &= !direction;
            result.fit = true;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: u8 = HORIZONTAL | VERTICAL;
    const AREA: Rect<f64> = Rect { left: 1000.0, top: 30.0, right: 2500.0, bottom: 930.0 };
    const WINDOW: Rect<f64> = Rect { left: 1100.0, top: 100.0, right: 1500.0, bottom: 400.0 };
    const LEAST: Size = Size { width: 150.0, height: 150.0 };
    const UNKNOWN: Rect<f64> = Rect { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };

    fn there(to: Rect<f64>) -> Step { Step { to, search: false } }
    fn look(width: f64, height: f64) -> Step { Step { to: Rect::new(0.0, 0.0, width, height), search: true } }

    #[test]
    fn one_direction_or_both() {
        let tall = Rect { top: AREA.top, bottom: AREA.bottom, ..WINDOW };
        assert_eq!(mix(&WINDOW, &AREA, VERTICAL), tall);
        assert_eq!(wayland(&WINDOW, &AREA, &UNKNOWN, LEAST, 0, VERTICAL), tall);
        assert_eq!(x11(&WINDOW, &WINDOW, &AREA, &UNKNOWN, 0, VERTICAL), there(tall));
        assert_eq!(wayland(&WINDOW, &AREA, &UNKNOWN, LEAST, 0, FULL), AREA);
        assert_eq!(x11(&WINDOW, &WINDOW, &AREA, &UNKNOWN, 0, FULL), there(AREA));
    }

    #[test]
    fn going_back() {
        assert_eq!(wayland(&AREA, &AREA, &WINDOW, LEAST, FULL, 0), WINDOW);
        assert_eq!(x11(&AREA, &AREA, &AREA, &WINDOW, FULL, 0), there(WINDOW));
        let wide = Rect { left: AREA.left, right: AREA.right, ..WINDOW };
        assert_eq!(wayland(&AREA, &AREA, &WINDOW, LEAST, FULL, HORIZONTAL), wide);
        assert_eq!(x11(&AREA, &AREA, &AREA, &WINDOW, FULL, HORIZONTAL), there(wide));
        // The program has got pickier in the meantime. The middle stays where it was.
        let small = Size { width: 600.0, height: 100.0 };
        assert_eq!(wayland(&AREA, &AREA, &WINDOW, small, FULL, 0), Rect { left: 1000.0, right: 1600.0, ..WINDOW });
    }

    #[test]
    fn nowhere_to_go_back_to() {
        assert_eq!(wayland(&AREA, &AREA, &UNKNOWN, LEAST, FULL, 0), Rect::new(1000.0, 30.0, 1000.0, 30.0));
        assert_eq!(x11(&AREA, &AREA, &AREA, &UNKNOWN, FULL, 0), look(1000.0, 600.0));
        assert_eq!(x11(&AREA, &AREA, &AREA, &UNKNOWN, FULL, VERTICAL), look(1000.0, 900.0));
        assert_eq!(x11(&AREA, &AREA, &AREA, &UNKNOWN, FULL, HORIZONTAL), look(1500.0, 600.0));
        // One direction is known. The other one was never saved.
        let half = Rect { left: 1100.0, right: 1500.5, ..UNKNOWN };
        assert_eq!(x11(&AREA, &AREA, &AREA, &half, FULL, 0), look(400.0, 600.0));
    }

    #[test]
    fn too_large_for_the_screen() {
        let size = |width, height| Size { width, height };
        let (area, screen) = (size(1920.0, 1040.0), size(1920.0, 1080.0));
        let try_it = |window: Size, all| oversize(window, size(window.width - 2.0, window.height - 30.0), area, screen, all, 0);
        let one = |maximized| Oversize { maximized, fit: false };
        assert_eq!(try_it(size(800.0, 600.0), screen), one(0));
        assert_eq!(try_it(size(1920.0, 600.0), screen), one(HORIZONTAL));
        assert_eq!(try_it(size(2000.0, 1200.0), screen), one(FULL));
        // With a second screen, it may just want to be on both.
        assert_eq!(try_it(size(2000.0, 1040.0), size(3840.0, 1080.0)), Oversize { maximized: VERTICAL, fit: true });
    }
}
