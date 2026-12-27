// SPDX-FileCopyrightText: 2007 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2008 Lucas Murray <lmurray@undefinedfire.com>
// SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The way from one virtual desktop to another. Places count in desktops: 1.2 is a fifth past the second one.
use crate::spring::Pulled;
use crate::zoom::Place;
use facet_geometry::Point;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Path {
    pub start: Point,
    pub end: Point,
}

impl Path {
    /// The shortest way if there is no edge, and the first desktop comes again after the last.
    pub fn shortest(self, grid: Place) -> Path {
        let (left, right) = shortest(self.start.x, self.end.x, grid.x);
        let (top, bottom) = shortest(self.start.y, self.end.y, grid.y);
        Path { start: Point { x: left, y: top }, end: Point { x: right, y: bottom } }
    }
}

fn shortest(mut start: f64, mut end: f64, count: i32) -> (f64, f64) {
    let count = f64::from(count);
    let low = |start: f64, end: f64| if start >= count && end >= count { (start % count, end % count) } else { (start, end) };
    (start, end) = low(start, end);
    // If it is more than half the way around, the other direction is shorter. Nothing may be negative, so the lower one
    // goes up.
    if (start - end).abs() > count / 2.0 {
        let (lower, higher) = if start < end { (&mut start, end) } else { (&mut end, start) };
        while *lower < higher {
            *lower += count;
        }
        (start, end) = low(start, end);
    }
    (start, end)
}

/// Where fingers may move the desktops: anywhere if they go around, else up to the last one.
pub(crate) fn within(place: Point, grid: Place, around: bool) -> Point {
    let along = |place: f64, count: i32| {
        let count = f64::from(count);
        match place {
            _ if around && place < 0.0 => place + (-place / count).ceil() * count,
            _ if around => place,
            _ if place < 0.0 => 0.0,
            _ if place > count - 1.0 => count - 1.0,
            _ => place,
        }
    };
    Point { x: along(place.x, grid.x), y: along(place.y, grid.y) }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Rests,
    Springs,
    /// Fingers hold it.
    Held,
}

/// How the desktops are laid out.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Desktops {
    pub grid: Place,
    /// The size of one of them, in pixels
    pub size: Place,
    /// The first one comes again after the last one.
    pub around: bool,
}

/// What a window is while desktops slide.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub everywhere: bool,
    /// It's the wallpaper.
    pub desktop: bool,
    /// Someone takes it to the other desktop.
    pub taken: bool,
    /// It's on a desktop that is in view.
    pub in_view: bool,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Nothing,
    AsAlways,
    WithDesktops,
}

/// The slide of one screen.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Slide {
    way: Way,
    springs: [Pulled; 2],
    held: Point,
    /// Where the current frame is.
    place: Point,
    around: bool,
}

impl Slide {
    /// With `factor`, all animations are slower.
    pub fn new(factor: f64) -> Self {
        let nowhere = Point { x: 0.0, y: 0.0 };
        Slide { way: Way::Rests, springs: [Self::spring(factor); 2], held: nowhere, place: nowhere, around: false }
    }

    fn spring(factor: f64) -> Pulled { Pulled::new(300.0 / factor, 1.1) }
    pub fn configure(&mut self, factor: f64) { self.springs = [Self::spring(factor); 2]; }
    pub fn way(&self) -> Way { self.way }
    pub fn stop(&mut self) { self.way = Way::Rests; }

    /// Where the springs are, in desktops.
    fn sprung(&self, size: Place) -> Point {
        let [x, y] = &self.springs;
        Point { x: x.position() / f64::from(size.x), y: y.position() / f64::from(size.y) }
    }

    /// Goes to a desktop, from another one or from wherever it is.
    pub fn go(&mut self, from: Place, to: Place, desktops: &Desktops) {
        let start = match self.way {
            Way::Rests => Point { x: from.x.into(), y: from.y.into() },
            Way::Springs => self.sprung(desktops.size),
            Way::Held => self.held,
        };
        let path = Path { start, end: Point { x: to.x.into(), y: to.y.into() } };
        let Path { start, end } = if desktops.around { path.shortest(desktops.grid) } else { path };
        let (width, height) = (f64::from(desktops.size.x), f64::from(desktops.size.y));
        self.springs[0].pull(start.x * width, end.x * width);
        self.springs[1].pull(start.y * height, end.y * height);
        self.way = Way::Springs;
    }

    /// Fingers hold it so far away from a desktop.
    pub fn hold(&mut self, desktop: Place, by: Point, desktops: &Desktops) {
        let place = Point { x: f64::from(desktop.x) + by.x, y: f64::from(desktop.y) + by.y };
        self.held = within(place, desktops.grid, desktops.around);
        self.way = Way::Held;
    }

    /// The next frame. Whether they go around counts from here on, even if nothing moves: windows of this screen can be on
    /// another one, which may be drawn first when the next slide begins.
    pub fn frame(&mut self, milliseconds: i64, desktops: &Desktops) {
        self.around = desktops.around;
        match self.way {
            Way::Rests => {}
            Way::Springs => {
                self.springs.iter_mut().for_each(|spring| spring.advance(milliseconds));
                self.place = self.sprung(desktops.size);
            }
            Way::Held => self.place = self.held,
        }
    }

    pub fn has_arrived(&self) -> bool { self.way == Way::Springs && !self.springs.iter().any(Pulled::is_moving) }

    /// Which desktops can be in view. Once a column or a row was, all desktops after it count, too.
    pub fn in_view(&self, desktops: impl Iterator<Item = Place>, grid: Place) -> impl Iterator<Item = bool> {
        let (x, y) = (self.place.x as i32, self.place.y as i32);
        let near = |desktop: i32, place: i32, count: i32| {
            let desktop = desktop.checked_rem(count);
            desktop == place.checked_rem(count) || desktop == place.wrapping_add(1).checked_rem(count)
        };
        desktops.scan((false, false), move |seen, desktop| {
            seen.0 |= near(desktop.x, x, grid.x);
            seen.1 |= near(desktop.y, y, grid.y);
            Some(seen.0 && seen.1)
        })
    }

    pub fn window(&self, window: Window, wallpaper_slides: bool) -> Paint {
        match window {
            _ if self.way == Way::Rests => Paint::AsAlways,
            Window { everywhere: true, desktop, .. } => if desktop && wallpaper_slides { Paint::WithDesktops } else { Paint::AsAlways },
            Window { taken: true, .. } => Paint::AsAlways,
            Window { in_view, .. } => if in_view { Paint::WithDesktops } else { Paint::Nothing },
        }
    }

    /// How many pixels a desktop is away. `size` is that of the screen and the gap after it.
    pub fn shift(&self, desktop: Place, grid: Place, size: Place) -> Place {
        let place = within(self.place, grid, true);
        let along = |desktop: i32, place: f64, count: i32, size: i32| {
            let count = f64::from(count);
            let place = if self.around { place % count } else { place };
            let way = f64::from(desktop) - place;
            // The first one is also the one after the last.
            let way = if desktop == 0 && place > count - 1.0 { way + count } else { way };
            (way * f64::from(size)) as i32
        };
        Place { x: along(desktop.x, place.x, grid.x, size.x), y: along(desktop.y, place.y, grid.y, size.y) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32) -> Place { Place { x, y } }
    fn desktops(around: bool) -> Desktops { Desktops { grid: at(3, 2), size: at(1000, 500), around } }
    fn seen(slide: &Slide) -> Vec<bool> { slide.in_view((0..6).map(|i| at(i % 3, i / 3)), at(3, 2)).collect() }

    #[test]
    fn a_slide_ends_at_its_desktop() {
        let mut slide = Slide::new(1.0);
        let all = desktops(false);
        slide.go(at(0, 0), at(1, 0), &all);
        slide.frame(0, &all);
        assert_eq!((slide.shift(at(0, 0), all.grid, all.size), slide.shift(at(1, 0), all.grid, all.size)), (at(0, 0), at(1000, 0)));
        let mut last = 0;
        for _ in 0..200 {
            slide.frame(16, &all);
            let now = -slide.shift(at(0, 0), all.grid, all.size).x;
            assert!(now >= last);
            last = now;
        }
        assert!(last >= 999 && slide.has_arrived());
        slide.stop();
        assert!(!slide.has_arrived());
    }

    #[test]
    fn it_goes_around() {
        let mut slide = Slide::new(1.0);
        let all = desktops(true);
        slide.go(at(2, 0), at(0, 0), &all);
        for _ in 0..8 { slide.frame(16, &all); }
        // The first desktop comes from the right, and the last one goes to the left.
        let (first, last) = (slide.shift(at(0, 0), all.grid, all.size).x, slide.shift(at(2, 0), all.grid, all.size).x);
        assert!(first > 0 && first < 1000 && last < 0 && (first - last - 1000).abs() <= 1, "{first} {last}");
        assert_eq!(seen(&slide), [true, true, true, true, true, true]);
    }

    #[test]
    fn fingers_hold_it() {
        let mut slide = Slide::new(1.0);
        let all = desktops(false);
        slide.hold(at(1, 0), Point { x: 0.25, y: -3.0 }, &all);
        slide.frame(16, &all);
        assert_eq!(slide.shift(at(1, 0), all.grid, all.size), at(-250, 0));
        // The first column is not in view, but everything after the second one counts.
        assert_eq!(seen(&slide), [false, true, true, true, true, true]);
        slide.go(at(9, 9), at(1, 0), &all);
        slide.frame(0, &all);
        assert_eq!(slide.shift(at(1, 0), all.grid, all.size), at(-250, 0));
        // Without animations
        slide.configure(0.0);
        slide.go(at(9, 9), at(2, 1), &all);
        slide.frame(16, &all);
        assert_eq!(slide.shift(at(2, 1), all.grid, all.size), at(0, 0));
        assert!(slide.has_arrived());
    }

    #[test]
    fn windows() {
        let window = |everywhere, desktop, taken, in_view| Window { everywhere, desktop, taken, in_view };
        let mut slide = Slide::new(1.0);
        assert_eq!(slide.window(window(false, false, false, false), true), Paint::AsAlways);
        slide.hold(at(0, 0), Point { x: 0.5, y: 0.0 }, &desktops(false));
        assert_eq!(slide.window(window(false, false, false, false), true), Paint::Nothing);
        assert_eq!(slide.window(window(false, true, false, true), false), Paint::WithDesktops);
        assert_eq!(slide.window(window(false, false, true, false), false), Paint::AsAlways);
        assert_eq!(slide.window(window(true, true, true, false), true), Paint::WithDesktops);
        assert_eq!(slide.window(window(true, true, false, true), false), Paint::AsAlways);
        assert_eq!(slide.window(window(true, false, false, true), true), Paint::AsAlways);
    }

    #[test]
    fn no_desktops() {
        let mut slide = Slide::new(1.0);
        let none = Desktops { grid: at(0, 0), size: at(0, 0), around: false };
        slide.go(at(0, 0), at(-1, -1), &none);
        slide.frame(16, &none);
        slide.shift(at(-1, -1), none.grid, none.size);
        assert_eq!(slide.in_view([at(-1, -1)].into_iter(), none.grid).count(), 1);
    }
}
