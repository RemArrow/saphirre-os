// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2010 Sebastian Sauer <sebsauer@kdab.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How much the magnifier enlarges, and which part of the screen it shows.
use facet_displays::desk;
use facet_geometry::Rect;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
}

/// What the visible part does when the pointer moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tracking {
    Proportional,
    /// Never shows anything beyond the screen.
    Centered,
    /// It stays until the pointer touches an edge.
    Push,
    Disabled,
    CenteredStrict,
}

impl Tracking {
    /// By the number in the settings.
    fn read(number: u32) -> Option<Tracking> {
        use Tracking::*;
        [Proportional, Centered, Push, Disabled, CenteredStrict].get(number as usize).copied()
    }
}

/// With the names and numbers of the settings file. The delay is in milliseconds.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// One step makes everything so many times as big.
    pub factor: f64,
    /// A shortcut moves by the visible part divided by this.
    pub moving: f64,
    pub tracking: u32,
    /// How long the pointer has to rest before the keyboard's focus counts.
    pub delay: i32,
}

/// Somebody zooms. The numbers of the pinches say how far apart the fingers are since the beginning.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    /// To a certain zoom
    To,
    In,
    Out,
    Off,
    Spread,
    Squeeze,
    LetGo,
}

/// What has become of the zoom that we want in the end.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Nothing,
    Other,
    /// There was none before, so somebody has to say from now on where the pointer and the focus are.
    Begins,
    Ends,
}

/// Times are in milliseconds since midnight.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    pub zoom: f64,
    pub target: f64,
    /// Where the way to the target began.
    source: f64,
    pub settings: Settings,
    /// Everything is drawn so far away from where it is.
    pub translation: Place,
    pointer: Place,
    push: Push,
    focus: Place,
    focused: bool,
    /// Negative if there was none yet.
    pointer_time: i32,
    focus_time: i32,
    /// The last number of a pinch.
    pinch: f64,
}

impl Default for Zoom {
    fn default() -> Self {
        let place = Place::default();
        Zoom {
            zoom: 1.0,
            target: 1.0,
            source: 1.0,
            settings: Settings { factor: 1.25, moving: 20.0, tracking: 0, delay: 350 },
            translation: place,
            pointer: place,
            push: Push { zoom: 1.0, fixed: place, movement: place },
            focus: place,
            focused: false,
            pointer_time: -1,
            focus_time: -1,
            pinch: 0.0,
        }
    }
}

impl Zoom {
    /// Without `follows`, nobody says where the focus is.
    pub fn configure(&mut self, settings: Settings, follows: bool) {
        self.settings = Settings { factor: settings.factor.max(0.1), moving: settings.moving.max(0.1), ..settings };
        self.focused &= follows;
    }

    /// How long a change of the zoom takes, in milliseconds.
    pub fn duration(&self) -> i32 { (150.0 * self.settings.factor) as i32 }

    pub fn active(&self) -> bool { self.zoom != 1.0 || self.zoom != self.target }

    /// Whether it matters where the screens are.
    pub fn pushes(&self) -> bool { Tracking::read(self.settings.tracking) == Some(Tracking::Push) }

    fn stays(&self) -> bool { Tracking::read(self.settings.tracking) == Some(Tracking::Disabled) }

    pub fn wish(&mut self, wish: Wish, number: f64, pointer: Place) -> Change {
        match wish {
            Wish::To | Wish::In => {
                self.source = self.zoom;
                let change = self.aim(if wish == Wish::In { self.target * self.settings.factor } else { number }, pointer);
                self.pointer = pointer;
                if self.stays() { self.push.fixed = pointer; }
                change
            }
            Wish::Out => {
                self.source = self.zoom;
                let (before, factor) = (self.target, self.settings.factor);
                let first = self.aim(before / factor, pointer);
                if factor > 1.0 && self.target < 1.01 || factor < 1.0 && self.target > 0.99 {
                    self.aim(1.0, pointer);
                }
                if self.stays() { self.push.fixed = pointer; }
                match change(before, self.target) {
                    // There and back
                    Change::Nothing if first != Change::Nothing => Change::Other,
                    change => change,
                }
            }
            Wish::Off => {
                self.source = self.zoom;
                self.aim(1.0, pointer)
            }
            Wish::Spread | Wish::Squeeze => {
                let step = if wish == Wish::Spread { number - self.pinch } else { self.pinch - number };
                self.pinch = number;
                // The higher the zoom, the bigger the steps, so that it feels even. And it's there at once.
                let change = self.aim(self.target + step * (self.target / 2.0), pointer);
                self.zoom = self.target;
                change
            }
            Wish::LetGo => {
                self.pinch = 0.0;
                if self.target < 1.15 { self.wish(Wish::To, 1.0, pointer) } else { Change::Nothing }
            }
        }
    }

    fn aim(&mut self, target: f64, pointer: Place) -> Change {
        let before = self.target;
        self.target = target.clamp(1.0, 100.0);
        let change = change(before, self.target);
        if change == Change::Begins {
            self.pointer = pointer;
            // At the pointer, and not where the last zoom ended
            if self.zoom == 1.0 { self.push.fixed = pointer; }
        }
        change
    }

    /// Says whether anything has to be drawn again.
    pub fn pointer(&mut self, to: Place, now: i32) -> bool {
        if self.zoom == 1.0 { return false; }
        (self.pointer, self.pointer_time) = (to, now);
        true
    }

    /// The focus or the place where somebody types. As with the pointer.
    pub fn focus(&mut self, to: Place, now: i32) -> bool {
        if self.zoom == 1.0 { return false; }
        (self.focus, self.focus_time, self.focused) = (to, now, true);
        true
    }

    /// A shortcut moves the visible part left or right, up or down.
    pub fn shove(&mut self, x: i32, y: i32, size: Place) {
        let along = |way: i32, size: i32| {
            let step = (f64::from(size) / self.zoom / self.settings.moving).max(1.0);
            (f64::from(way.signum()) * step) as i32
        };
        self.push.movement = Place { x: along(x, size.x), y: along(y, size.y) };
    }

    /// One step of that movement
    pub fn glide(&mut self, size: Place) {
        let Push { fixed, movement, .. } = self.push;
        let along = |from: i32, way: i32, size: i32| from.saturating_add(way).min(size).max(0);
        self.push.fixed = Place { x: along(fixed.x, movement.x, size.x), y: along(fixed.y, movement.y, size.y) };
        self.pointer = self.push.fixed;
    }

    /// Goes on with the zoom and finds the visible part. The change takes `total` milliseconds, `time` of them are over
    /// since the last frame. `size` is that of all screens together, and `screens` can be empty unless it pushes.
    pub fn frame(&mut self, time: i32, total: i64, size: Place, screens: &[Rect<i32>]) {
        if self.zoom != self.target { self.zoom = step(self.zoom, self.target, self.source, time, total); }
        if self.zoom == 1.0 { self.focused = false; }
        let stays = self.stays();
        // Somebody who works with the pointer doesn't want the picture to jump to the focus all the time.
        let rests = || stays || self.settings.delay <= 0 || self.pointer_time < 0 || self.focus_time - self.pointer_time > self.settings.delay;
        let point = if self.focused && rests() { self.focus } else { self.pointer };
        if self.focused && stays { self.push.fixed = self.focus; }

        self.translation = match Tracking::read(self.settings.tracking) {
            Some(Tracking::Push) => {
                let at = self.push.aim(self.zoom, point, size);
                let there = |x: i32, y: i32| screens.iter().any(|screen| screen.contains_point(x, y));
                let Some(screen) = desk::screen_at(screens, at.x.into(), at.y.into()).map(|i| screens[i]) else { return };
                // It goes on beyond an edge if there is another screen.
                let neighbours = Neighbours {
                    left: there(screen.left - 1, at.y),
                    top: there(at.x, screen.top - 1),
                    right: there(screen.right + 1, at.y),
                    bottom: there(at.x, screen.bottom + 1),
                };
                self.push.push(at, &screen, neighbours)
            }
            Some(Tracking::Disabled) => translation(Tracking::Disabled, self.zoom, self.push.fixed, size),
            Some(tracking) => {
                self.push.fixed = self.pointer;
                translation(tracking, self.zoom, point, size)
            }
            None => return,
        };
    }
}

fn change(from: f64, to: f64) -> Change {
    if from == to {
        Change::Nothing
    } else if from == 1.0 {
        Change::Begins
    } else if to == 1.0 {
        Change::Ends
    } else {
        Change::Other
    }
}

impl Tracking {
    /// People can write any number into the settings file. One that means nothing is what nobody has to choose.
    pub fn new(number: i32) -> Tracking {
        [Tracking::Centered, Tracking::Disabled, Tracking::CenteredStrict].into_iter().find(|tracking| *tracking as i32 == number).unwrap_or(Tracking::Proportional)
    }
}

/// The next zoom on the way from `source` to `target`, which takes `total` milliseconds.
fn step(zoom: f64, target: f64, source: f64, time: i32, total: i64) -> f64 {
    let step = f64::from((target - source).abs() as f32 * time as f32 / total as f32);
    if target > zoom { (zoom + step).min(target) } else { (zoom - step).max(target) }
}

/// How far everything moves so that the point is in view.
fn translation(tracking: Tracking, zoom: f64, point: Place, size: Place) -> Place {
    let along = |point: i32, size: i32| {
        let centered = (f64::from(size / 2) - f64::from(point) * zoom) as i32;
        match tracking {
            Tracking::Proportional => proportional(point, zoom),
            Tracking::CenteredStrict => centered,
            _ => centered.max((f64::from(size) - f64::from(size) * zoom) as i32).min(0),
        }
    };
    Place { x: along(point.x, size.x), y: along(point.y, size.y) }
}

fn proportional(point: i32, zoom: f64) -> i32 { -((f64::from(point) * (zoom - 1.0)) as i32) }

/// Sides of a screen where another one begins.
#[derive(Clone, Copy, Default)]
struct Neighbours {
    left: bool,
    top: bool,
    right: bool,
    bottom: bool,
}

/// The visible part stays until the pointer touches the edge of a screen, and then moves that way.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Push {
    zoom: f64,
    /// This point of the screen is shown where it is.
    fixed: Place,
    movement: Place,
}

impl Push {
    /// Where the pointer appears on the screen.
    fn aim(&mut self, zoom: f64, pointer: Place, size: Place) -> Place {
        if zoom != self.zoom && zoom > 1.0 {
            // Zooms towards the pointer by keeping it at the same place.
            let factor = (self.zoom - 1.0) / (zoom - 1.0);
            let anchor = |fixed: i32, pointer: i32, size: i32| {
                let way = f64::from(fixed - pointer) * factor;
                pointer.saturating_add((way + 0.5_f64.copysign(way)) as i32).max(0).min(size)
            };
            self.fixed = Place { x: anchor(self.fixed.x, pointer.x, size.x), y: anchor(self.fixed.y, pointer.y, size.y) };
        }
        self.zoom = zoom;
        let shown = |fixed: i32, pointer: i32| (f64::from(pointer) * zoom - f64::from(fixed) * (zoom - 1.0)) as i32;
        Place { x: shown(self.fixed.x, pointer.x), y: shown(self.fixed.y, pointer.y) }
    }

    /// Moves on if the pointer is at an edge of the screen without a neighbour, and says how far everything moves.
    fn push(&mut self, at: Place, screen: &Rect<i32>, neighbours: Neighbours) -> Place {
        const THRESHOLD: i32 = 4;
        let along = |at: i32, low: i32, high: i32, below: bool, above: bool| {
            let beyond = if at < low + THRESHOLD && !below {
                at - THRESHOLD - low
            } else if at > high - THRESHOLD && !above {
                at + THRESHOLD - high
            } else {
                0
            };
            (f64::from(beyond) / self.zoom) as i32
        };
        self.movement = Place {
            x: along(at.x, screen.left, screen.right, neighbours.left, neighbours.right),
            y: along(at.y, screen.top, screen.bottom, neighbours.top, neighbours.bottom),
        };
        self.fixed = Place { x: self.fixed.x + self.movement.x, y: self.fixed.y + self.movement.y };
        Place { x: proportional(self.fixed.x, self.zoom), y: proportional(self.fixed.y, self.zoom) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Place = at(1000, 600);

    const fn at(x: i32, y: i32) -> Place { Place { x, y } }

    fn with(tracking: u32) -> Zoom {
        let mut zoom = Zoom::default();
        zoom.configure(Settings { factor: 2.0, moving: 20.0, tracking, delay: 350 }, true);
        zoom
    }

    #[test]
    fn zoom_arrives_exactly() {
        assert_eq!(step(1.0, 2.0, 1.0, 50, 100), 1.5);
        assert_eq!(step(1.9, 2.0, 1.0, 50, 100), 2.0);
        assert_eq!(step(1.2, 1.0, 2.0, 50, 100), 1.0);
    }

    #[test]
    fn zoom_follows_the_pointer() {
        let size = SIZE;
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
    fn begins_at_the_pointer_and_ends() {
        let mut zoom = with(1);
        assert!(!zoom.active() && !zoom.pointer(at(1, 1), 5));
        assert_eq!(zoom.wish(Wish::In, 0.0, at(400, 300)), Change::Begins);
        assert_eq!(zoom.duration(), 300);
        zoom.frame(150, 300, SIZE, &[]);
        assert_eq!((zoom.zoom, zoom.translation), (1.5, at(-100, -150)));
        zoom.frame(150, 300, SIZE, &[]);
        assert_eq!((zoom.zoom, zoom.translation), (2.0, at(-300, -300)));
        assert_eq!(zoom.wish(Wish::In, 0.0, at(400, 300)), Change::Other);
        assert_eq!(zoom.wish(Wish::To, 1e9, at(400, 300)), Change::Other);
        assert_eq!((zoom.target, zoom.wish(Wish::In, 0.0, at(0, 0))), (100.0, Change::Nothing));
        assert_eq!(zoom.wish(Wish::Off, 0.0, at(0, 0)), Change::Ends);
        assert!(zoom.active());
        zoom.frame(300, 300, SIZE, &[]);
        assert!(!zoom.active());
    }

    #[test]
    fn a_small_rest_is_none() {
        let mut zoom = with(0);
        zoom.wish(Wish::To, 2.01, at(0, 0));
        assert_eq!((zoom.wish(Wish::Out, 0.0, at(0, 0)), zoom.target), (Change::Ends, 1.0));
        // With a factor below 1, "out" would enlarge, which it doesn't.
        zoom.configure(Settings { factor: 0.5, ..zoom.settings }, true);
        assert_eq!((zoom.wish(Wish::Out, 0.0, at(0, 0)), zoom.target), (Change::Other, 1.0));
        zoom.configure(Settings { factor: f64::NAN, moving: -3.0, ..zoom.settings }, true);
        assert_eq!((zoom.settings.factor, zoom.settings.moving), (0.1, 0.1));
    }

    #[test]
    fn fingers() {
        let mut zoom = with(0);
        assert_eq!(zoom.wish(Wish::Spread, 0.2, at(9, 9)), Change::Begins);
        assert_eq!((zoom.zoom, zoom.target), (1.1, 1.1));
        assert_eq!(zoom.wish(Wish::LetGo, 0.0, at(9, 9)), Change::Ends);
        zoom.wish(Wish::Spread, 1.0, at(9, 9));
        zoom.wish(Wish::Spread, 1.5, at(9, 9));
        assert_eq!((zoom.target, zoom.wish(Wish::LetGo, 0.0, at(9, 9))), (1.875, Change::Nothing));
        zoom.wish(Wish::Squeeze, 0.2, at(9, 9));
        assert_eq!(zoom.zoom, 1.6875);
    }

    #[test]
    fn the_focus_waits_for_the_pointer() {
        let follow = |tracking: u32, pointer: Option<i32>, focus: i32| {
            let mut zoom = with(tracking);
            zoom.wish(Wish::To, 2.0, at(100, 100));
            zoom.frame(1, 1, SIZE, &[]);
            if let Some(time) = pointer { zoom.pointer(at(200, 200), time); }
            zoom.focus(at(500, 400), focus);
            zoom.frame(1, 1, SIZE, &[]);
            zoom.translation
        };
        assert_eq!(follow(0, None, 0), at(-500, -400));
        assert_eq!(follow(0, Some(1000), 1351), at(-500, -400));
        assert_eq!(follow(0, Some(1000), 1350), at(-200, -200));
        // After midnight, it's in the past for a while.
        assert_eq!(follow(0, Some(86_399_999), 5000), at(-200, -200));
        // Only the focus counts.
        assert_eq!(follow(3, Some(1000), 1001), at(-500, -500));
    }

    #[test]
    fn shortcuts_move_it() {
        let mut zoom = with(3);
        zoom.wish(Wish::To, 2.0, at(500, 300));
        zoom.frame(1, 1, SIZE, &[]);
        zoom.shove(-1, 0, SIZE);
        zoom.glide(SIZE);
        assert_eq!((zoom.push.movement, zoom.push.fixed), (at(-25, 0), at(475, 300)));
        for _ in 0..100 { zoom.glide(SIZE); }
        assert_eq!(zoom.push.fixed, at(0, 300));
        zoom.shove(0, 1, at(10, 10));
        assert_eq!(zoom.push.movement, at(0, 1));
    }

    #[test]
    fn unknown_ways_and_no_screens_leave_it_where_it_is() {
        for tracking in [2, 5, u32::MAX] {
            let mut zoom = with(tracking);
            zoom.wish(Wish::To, 2.0, at(500, 300));
            zoom.frame(1, 1, SIZE, &[]);
            assert_eq!((zoom.zoom, zoom.translation), (2.0, at(0, 0)));
        }
    }

    #[test]
    fn pushes_only_at_the_outer_edge() {
        let screens = [Rect::new(0, 0, 1000, 600), Rect::new(1000, 0, 2000, 600)];
        let push = |x: i32| {
            let mut zoom = with(2);
            zoom.wish(Wish::To, 2.0, at(x, 300));
            zoom.frame(1, 1, at(2000, 600), &screens);
            zoom.push.movement
        };
        assert_eq!((push(0), push(999), push(1000), push(1999)), (at(-2, 0), at(0, 0), at(0, 0), at(1, 0)));
    }
}
