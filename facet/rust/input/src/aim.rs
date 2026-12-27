// SPDX-FileCopyrightText: 2013, 2016 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the pointer goes when someone moves it.
use facet_displays::desk::screen_at;
use facet_geometry::{Point, Rect, View};
use facet_placement::area::{Barrier, confine, near_corner};

/// The window that someone pulls around with the pointer.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pulled {
    Nothing,
    Window,
    Border,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub from: Point,
    pub to: Point,
    /// It comes from a device that only says how far it moved. Nothing holds back the others at the edge of a screen.
    pub relative: bool,
    /// Since the last motion.
    pub seconds: f64,
    /// How many pixels it takes to get over the edge of a screen, and whether corners take many more.
    pub resistance: f64,
    pub corners: bool,
    pub pulled: Pulled,
}

/// Where a program wants to keep the pointer, seen from the top left corner of its window.
pub struct Cage<'a> {
    pub region: View<'a, f64>,
    pub origin: Point,
}

/// Why the edge of a screen holds the pointer. What was pushed for one reason doesn't count for the next.
#[derive(Clone, Copy)]
enum Reason {
    Edge,
    Pulling,
    PullingBorder,
    /// Something appears when the pointer touches the edge here.
    Hidden,
    Corner,
}

/// This close to a corner, in pixels, it is the corner that holds the pointer, and so hard that it is easy to hit.
const CORNER: f64 = 15.0;
const CORNER_RESISTANCE: f64 = 2000.0;

impl Motion {
    /// The place on this screen or, if the pointer hasn't been pushed hard enough yet, at the edge of the last one.
    /// `screens` are in whole pixels, and `exact` is the one with the place.
    fn past_barrier(&self, to: Point, exact: &Rect<f64>, screens: &[Rect<i32>], barrier: &mut Barrier, hidden: impl Fn(Point) -> bool) -> Point {
        let last = screen_at(screens, self.from.x, self.from.y).map(|i| Rect::from(screens[i]));
        let Some(last) = last.filter(|_| self.relative && !exact.contains_point(self.from.x, self.from.y)) else {
            barrier.release();
            return to;
        };
        let held = confine(to, &last);
        let (reason, strength) = match self.pulled {
            Pulled::Window => (Reason::Pulling, 1.5 * self.resistance),
            Pulled::Border => (Reason::PullingBorder, 1.5 * self.resistance),
            Pulled::Nothing if self.corners && near_corner(held, &last, CORNER) => (Reason::Corner, CORNER_RESISTANCE),
            Pulled::Nothing if hidden(held) => (Reason::Hidden, 2.0 * self.resistance),
            Pulled::Nothing => (Reason::Edge, self.resistance),
        };
        barrier.push(to, held, reason as i32, strength, self.seconds)
    }

    /// Where the pointer ends up, or nothing if it stays. `hidden` says whether something appears at an edge.
    pub fn end(&self, screens: &[Rect<f64>], barrier: &mut Barrier, cage: Option<Cage>, hidden: impl Fn(Point) -> bool) -> Option<Point> {
        let whole: Vec<_> = screens.iter().map(Rect::rounded).collect();
        let nearest = screen_at(&whole, self.to.x, self.to.y)?;
        let to = confine(self.to, &whole[nearest].into());
        let to = self.past_barrier(to, &screens[nearest], &whole, barrier, hidden);
        let to = cage.map_or(to, |cage| cage.kept(self.from, to));
        (!same_place(to, self.from) && on_screen(&whole, to)).then_some(to)
    }
}

impl Cage<'_> {
    /// Along the border of the cage, the pointer still moves in one direction.
    fn kept(&self, from: Point, to: Point) -> Point {
        let inside = |at: Point| self.region.contains_point(at.x, at.y);
        let (now, wish) = (from - self.origin, to - self.origin);
        let (down, across) = (Point { x: now.x, y: wish.y }, Point { x: wish.x, y: now.y });
        if inside(wish) {
            to
        } else if inside(down) {
            down + self.origin
        } else if inside(across) {
            across + self.origin
        } else {
            from
        }
    }
}

/// Whether two places are the same for Qt, which doesn't look at the last digits.
fn same_place(a: Point, b: Point) -> bool {
    let same = |a: f64, b: f64| {
        let apart = (a - b).abs();
        if a == 0.0 || b == 0.0 { apart <= 1e-12 } else { apart * 1e12 <= a.abs().min(b.abs()) }
    };
    same(a.x, b.x) && same(a.y, b.y)
}

fn on_screen(screens: &[Rect<i32>], at: Point) -> bool {
    screens.iter().any(|screen| screen.contains_point(at.x.floor() as i32, at.y.floor() as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [Rect<f64>; 2] = [Rect { left: 0.0, top: 0.0, right: 1000.0, bottom: 800.0 }, Rect { left: 1000.0, top: 0.0, right: 2000.0, bottom: 600.0 }];
    fn at(x: f64, y: f64) -> Point { Point { x, y } }
    fn motion(from: Point, to: Point) -> Motion {
        Motion { from, to, relative: true, seconds: 0.0, resistance: 100.0, corners: true, pulled: Pulled::Nothing }
    }
    fn end(motion: Motion) -> Option<Point> { motion.end(&SCREENS, &mut Barrier::default(), None, |_| false) }

    #[test]
    fn on_one_screen() {
        assert_eq!(end(motion(at(10.0, 10.0), at(20.0, 30.0))), Some(at(20.0, 30.0)));
        assert_eq!(end(motion(at(10.0, 10.0), at(-20.0, 900.0))), Some(at(0.0, 799.0)));
        assert_eq!(end(motion(at(0.0, 10.0), at(-20.0, 10.0))), None);
        assert_eq!(end(motion(at(10.0, 10.0), at(10.0, 10.0 + 1e-12))), None);
        assert_eq!(motion(at(1.0, 1.0), at(2.0, 2.0)).end(&[], &mut Barrier::default(), None, |_| false), None);
    }

    #[test]
    fn over_the_edge() {
        let far = |x| motion(at(900.0, 300.0), at(x, 300.0));
        assert_eq!(end(far(1050.0)), Some(at(999.0, 300.0)));
        assert_eq!(end(far(1149.0)), Some(at(1049.0, 300.0)));
        assert_eq!(end(Motion { relative: false, ..far(1050.0) }), Some(at(1050.0, 300.0)));
        assert_eq!(end(Motion { resistance: 0.0, ..far(1050.0) }), Some(at(1050.0, 300.0)));
        // Harder with a window, with something hidden at the edge, and most of all in a corner
        assert_eq!(end(Motion { pulled: Pulled::Window, ..far(1149.0) }), Some(at(999.0, 300.0)));
        assert_eq!(end(Motion { pulled: Pulled::Border, ..far(1199.0) }), Some(at(1049.0, 300.0)));
        assert_eq!(far(1198.0).end(&SCREENS, &mut Barrier::default(), None, |at| at.x == 999.0), Some(at(999.0, 300.0)));
        let corner = motion(at(900.0, 5.0), at(1900.0, 5.0));
        assert_eq!(end(corner), Some(at(999.0, 5.0)));
        assert_eq!(end(Motion { corners: false, ..corner }), Some(at(1800.0, 5.0)));
    }

    #[test]
    fn pushing_adds_up() {
        let mut barrier = Barrier::default();
        let mut push = |to, pulled| Motion { pulled, ..motion(at(999.0, 300.0), at(to, 300.0)) }.end(&SCREENS, &mut barrier, None, |_| false);
        assert_eq!(push(1059.0, Pulled::Nothing), None);
        assert_eq!(push(1059.0, Pulled::Nothing), Some(at(1019.0, 300.0)));
        assert_eq!(push(1059.0, Pulled::Nothing), None);
        assert_eq!(push(1139.0, Pulled::Window), None);
        // Back on the screen, it is forgotten
        assert_eq!(push(990.0, Pulled::Window), Some(at(990.0, 300.0)));
        assert_eq!(push(1139.0, Pulled::Window), None);
    }

    #[test]
    fn in_a_cage() {
        let rects = [Rect::new(0.0, 0.0, 100.0, 50.0), Rect::new(0.0, 50.0, 50.0, 100.0)];
        let go = |from, to| {
            let region = View { bounds: Rect::new(0.0, 0.0, 100.0, 100.0), rects: &rects };
            motion(from, to).end(&SCREENS, &mut Barrier::default(), Some(Cage { region, origin: at(200.0, 200.0) }), |_| false)
        };
        assert_eq!(go(at(210.0, 210.0), at(290.0, 240.0)), Some(at(290.0, 240.0)));
        assert_eq!(go(at(210.0, 210.0), at(330.0, 240.0)), Some(at(210.0, 240.0)));
        assert_eq!(go(at(260.0, 210.0), at(270.0, 270.0)), Some(at(270.0, 210.0)));
        assert_eq!(go(at(299.0, 249.0), at(330.0, 330.0)), None);
    }

    #[test]
    fn between_screens() {
        let whole = SCREENS.map(|screen| screen.rounded());
        assert!(on_screen(&whole, at(999.9, 799.9)));
        assert!(!on_screen(&whole, at(1000.0, 700.0)));
        assert!(!on_screen(&whole, at(-0.1, 0.0)));
        // Half a pixel wide is as good as nothing
        assert_eq!(motion(at(5.0, 5.0), at(9.0, 9.0)).end(&[Rect::new(0.0, 0.0, 0.4, 600.0)], &mut Barrier::default(), None, |_| false), None);
    }
}
