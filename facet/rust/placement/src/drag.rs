// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2023 Yifan Zhu <fanzhuyifan@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What happens to a window while someone pulls it around or pulls one of its edges. The rules for how far it may leave the
//! screen are explained in KWin's doc/moveresizerestriction.
use crate::snap::Edge::{self, End, Start};
use crate::snap::Gravity;
use facet_geometry::{Answer, Margins, Point, Rect, View, subtracted};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// Like `std::min` and `std::max`, which don't mind if a window has no sensible size for a moment.
pub(crate) fn min(a: f64, b: f64) -> f64 { if b < a { b } else { a } }
pub(crate) fn max(a: f64, b: f64) -> f64 { if a < b { b } else { a } }
pub(crate) fn between(value: f64, low: f64, high: f64) -> f64 { if value < low { low } else if high < value { high } else { value } }

/// As exact as Qt's comparison of numbers.
fn about_equal(a: f64, b: f64) -> bool { (a - b).abs() * 1e12 <= min(a.abs(), b.abs()) }

pub(crate) fn size(rect: &Rect<f64>) -> Size { Size { width: rect.right - rect.left, height: rect.bottom - rect.top } }

/// Moves the edges that someone pulls. `offset` is where in the window the pointer was at the start, from 0 to 1.
pub fn pull(window: &Rect<f64>, offset: Point, pointer: Point, gravity: Gravity) -> Rect<f64> {
    let Size { width, height } = size(window);
    let mut pulled = *window;
    let [sideways, vertical] = gravity.edges();
    match sideways {
        Some(Start) => pulled.left = pointer.x - offset.x * width,
        Some(End) => pulled.right = pointer.x + (1.0 - offset.x) * width,
        None => {}
    }
    match vertical {
        Some(Start) => pulled.top = pointer.y - offset.y * height,
        Some(End) => pulled.bottom = pointer.y + (1.0 - offset.y) * height,
        None => {}
    }
    pulled
}

/// Moves a window so that the pointer is at `offset` in it, from 0 to 1.
pub fn hang(window: &Rect<f64>, offset: Point, pointer: Point) -> Rect<f64> {
    let Size { width, height } = size(window);
    let to = Point { x: pointer.x - offset.x * width, y: pointer.y - offset.y * height };
    // One corner exactly there, and the other one goes along.
    Rect { left: to.x, top: to.y, right: window.right + (to.x - window.left), bottom: window.bottom + (to.y - window.top) }
}

/// Gives a window this size by moving the edges that someone pulls.
pub fn set_size(window: &Rect<f64>, size: Size, gravity: Gravity) -> Rect<f64> {
    let mut sized = *window;
    let [sideways, vertical] = gravity.edges();
    match sideways {
        Some(Start) => sized.left = sized.right - size.width,
        Some(End) => sized.right = sized.left + size.width,
        None => {}
    }
    match vertical {
        Some(Start) => sized.top = sized.bottom - size.height,
        Some(End) => sized.bottom = sized.top + size.height,
        None => {}
    }
    sized
}

/// Moves the corner that [`Field::resized`] speaks of to where that says.
pub fn move_corner(window: &Rect<f64>, to: Point, gravity: Gravity) -> Rect<f64> {
    let mut moved = *window;
    let [sideways, vertical] = gravity.edges();
    match sideways {
        Some(Start) => moved.left = to.x,
        Some(End) => moved.right = to.x,
        None => {}
    }
    match vertical {
        Some(Start) => moved.top = to.y,
        // The title bar stays where it is, so only the pointer decides about this edge.
        Some(End) if sideways.is_none() => moved.bottom = to.y,
        _ => {}
    }
    moved
}

/// What is left of a rectangle after taking others away from it.
struct Rest {
    bounds: Rect<f64>,
    rects: Vec<Rect<f64>>,
}

impl Rest {
    fn new(bounds: Rect<f64>) -> Rest { Rest { bounds, rects: Vec::new() } }
    fn view(&self) -> View<'_, f64> { View { bounds: self.bounds, rects: &self.rects } }

    fn remove(&mut self, rect: Rect<f64>) {
        let mut rects = Vec::new();
        self.bounds = match subtracted(&self.view(), &View { bounds: rect, rects: &[] }, &mut rects) {
            Answer::Left => return,
            Answer::Empty | Answer::Right => Rect::default(),
            Answer::One(bounds) => {
                rects.clear();
                bounds
            }
            Answer::Many(bounds) => bounds,
        };
        self.rects = rects;
    }
}

/// Where windows can be, and how much of a title bar has to stay visible.
pub struct Field<'a> {
    /// Around all screens.
    pub area: Rect<f64>,
    pub screens: &'a [Rect<f64>],
    /// What panels keep for themselves.
    pub struts: &'a [Rect<f64>],
    pub visible: Size,
}

impl Field<'_> {
    /// Where the visible part of the title bar may be: its top left corner, or its top right corner if someone pulls the
    /// right side.
    fn allowed(&self, window: &Rect<f64>, gravity: Gravity, visible: Size) -> Rest {
        let sideways = gravity.edges()[0];
        let mut start = self.area;
        match sideways {
            Some(Start) => start.right = min(start.right, window.right),
            Some(End) => start.left = max(start.left, window.left),
            None => {}
        }
        if sideways.is_some() {
            start.bottom = min(start.bottom, window.bottom);
        }
        // Keeps the part this far away from everything where it can't be seen.
        let (away, inside) = if sideways == Some(End) {
            (Margins { left: 0.0, top: visible.height, right: visible.width, bottom: 0.0 }, Margins { left: -visible.width, top: 0.0, right: 0.0, bottom: -visible.height })
        } else {
            (Margins { left: visible.width, top: visible.height, right: 0.0, bottom: 0.0 }, Margins { left: 0.0, top: 0.0, right: -visible.width, bottom: -visible.height })
        };
        let mut unseen = Rest::new(self.area);
        self.screens.iter().for_each(|screen| unseen.remove(*screen));
        let mut allowed = Rest::new(start.grown(&inside));
        for hidden in self.struts.iter().chain(unseen.view().rects()) {
            allowed.remove(hidden.grown(&away));
        }
        allowed
    }

    /// The closest place for the top left corner of a moved window.
    pub fn moved(&self, window: &Rect<f64>) -> Option<Point> {
        let Size { width, height } = size(window);
        let visible = Size { width: min(self.visible.width, width), height: min(self.visible.height, height) };
        let corner = Point { x: window.left, y: window.top };
        closest(self.allowed(window, Gravity::Center, visible).view().rects().iter().map(|rect| {
            // Any part of the title bar will do, also its right end.
            let place = Point { x: between(corner.x, rect.left - width + visible.width, rect.right), y: between(corner.y, rect.top, rect.bottom) };
            (place, distance(corner, place))
        }))
    }

    /// The closest place for a corner of a resized window: the top right one if someone pulls the right side, the bottom
    /// left one if they pull only the bottom, else the top left one.
    pub fn resized(&self, window: &Rect<f64>, gravity: Gravity, least: Size, most: Size) -> Option<Point> {
        let mut visible = self.visible;
        let Size { width, height } = size(window);
        if gravity == Gravity::Bottom {
            return Some(Point { x: window.left, y: if height < visible.height { window.top + visible.height } else { window.bottom } });
        }
        if gravity == Gravity::Top {
            visible.width = min(width, visible.width);
        }
        let [sideways, vertical] = gravity.edges();
        let corner = Point { x: if sideways == Some(End) { window.right } else { window.left }, y: window.top };
        closest(self.allowed(window, gravity, visible).view().rects().iter().filter_map(|rect| {
            let mut rect = *rect;
            match sideways {
                None => rect.left = rect.left - width + visible.width,
                Some(Start) => rect.left = self.area.left,
                Some(End) => rect.right = self.area.right,
            }
            if vertical.is_some() {
                rect.bottom = min(rect.bottom, window.bottom - least.height);
                rect.top = max(rect.top, window.bottom - most.height);
            }
            match sideways {
                Some(Start) => {
                    rect.right = min(rect.right, window.right - least.width);
                    rect.left = max(rect.left, window.right - most.width);
                }
                Some(End) => {
                    rect.left = max(rect.left, window.left + least.width);
                    rect.right = min(rect.right, window.left + most.width);
                }
                None => {}
            }
            // With the size limits, there may be no place left. One line is enough.
            if rect.top > rect.bottom || rect.left > rect.right {
                return None;
            }
            let place = Point { x: between(corner.x, rect.left, rect.right), y: between(corner.y, rect.top, rect.bottom) };
            // A corner can go anywhere, but nobody pulls the top edge sideways, or the others up and down.
            let possible = match gravity {
                Gravity::Top => about_equal(place.x, corner.x),
                Gravity::TopLeft | Gravity::TopRight => true,
                _ => about_equal(place.y, corner.y),
            };
            Some((place, if possible { distance(corner, place) } else { f64::MAX }))
        }))
    }
}

fn distance(from: Point, to: Point) -> f64 { (to.x - from.x).hypot(to.y - from.y) }

/// The first one of those that are closest.
fn closest(places: impl Iterator<Item = (Point, f64)>) -> Option<Point> {
    places.reduce(|best, other| if other.1 < best.1 { other } else { best }).map(|(place, _)| place)
}

/// Which edges someone pulls who grabs a window with a key held down, so at any place inside. Each third is a side, and in
/// the middle it is the closer one of left and right.
pub fn grip(at: Point, window: Size) -> Gravity {
    let (x, y) = (at.x.trunc(), at.y.trunc());
    let left = x < window.width / 3.0;
    let right = x >= 2.0 * window.width / 3.0;
    if y < window.height / 3.0 {
        if left { Gravity::TopLeft } else if right { Gravity::TopRight } else { Gravity::Top }
    } else if y >= 2.0 * window.height / 3.0 {
        if left { Gravity::BottomLeft } else if right { Gravity::BottomRight } else { Gravity::Bottom }
    } else if x < window.width / 2.0 {
        Gravity::Left
    } else {
        Gravity::Right
    }
}

/// The directions in which a window is maximized, as in `KWin::MaximizeMode`.
pub(crate) const VERTICAL: u8 = 1;
pub(crate) const HORIZONTAL: u8 = 2;

/// What happens to a window that someone pulls while something else holds it in place.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Nothing does, it follows the pointer.
    Free,
    /// It leaves its tile.
    Tile,
    /// It is maximized in fewer directions.
    Maximized,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resize {
    pub hold: Hold,
    /// The directions in which it stays maximized.
    pub maximized: u8,
    /// Its size when it isn't.
    pub free: Rect<f64>,
}

/// `to` is where the pointer pulls the window, `free` where it was before it was maximized.
pub fn resize_step(to: &Rect<f64>, free: &Rect<f64>, tiled: bool, maximized: u8, gravity: Gravity) -> Resize {
    if tiled {
        return Resize { hold: Hold::Tile, maximized, free: *to };
    }
    let (left, right) = (to.left, to.right);
    let (pulled, free) = match gravity.edges() {
        // Pulling one edge keeps the other direction as it is.
        [Some(_), None] => (HORIZONTAL, Rect { left, right, ..*free }),
        [None, Some(_)] => (VERTICAL, Rect { top: to.top, bottom: to.bottom, ..*free }),
        _ => (HORIZONTAL | VERTICAL, *to),
    };
    let hold = if maximized & pulled != 0 { Hold::Maximized } else { Hold::Free };
    Resize { hold, maximized: maximized & !pulled, free }
}

/// A maximized window only comes loose if it is moved in that direction. `from` is not `to`.
pub fn move_step(from: &Rect<f64>, to: &Rect<f64>, tiled: bool, maximized: u8) -> Hold {
    let (old, new) = (size(from), size(to));
    let sideways = to.left != from.left || new.width != old.width;
    let vertical = to.top != from.top || new.height != old.height;
    if maximized & HORIZONTAL != 0 && sideways || maximized & VERTICAL != 0 && vertical {
        Hold::Maximized
    } else if maximized == 0 && tiled {
        Hold::Tile
    } else {
        Hold::Free
    }
}

/// What a window becomes when it is dropped at the edge of a screen.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// The sides it will be at, as in `KWin::QuickTileFlag`. 0 for none.
    pub tile: u8,
    pub maximize: bool,
    /// Another screen is right behind this edge, so the pointer may just be passing through.
    pub passing: bool,
}

/// Which edges do something.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Edges {
    pub tile: bool,
    pub maximize: bool,
    /// How much of the left and right edge belongs to the corners, from 0 to 1.
    pub corner: f64,
}

/// `area` is what a maximized window takes on the pointer's screen, `others` are the other screens.
pub fn target(x: i32, y: i32, area: &Rect<f64>, others: &[Rect<i32>], edges: &Edges) -> Target {
    const LEFT: u8 = 1;
    const RIGHT: u8 = 2;
    const TOP: u8 = 4;
    const BOTTOM: u8 = 8;
    let (px, py) = (f64::from(x), f64::from(y));
    let screen_at = |x: i32, y: i32| others.iter().any(|screen| screen.contains_point(x, y));
    let Size { width, height } = size(area);
    let side: Option<Edge> = match () {
        _ if !edges.tile => None,
        _ if px <= area.left + 20.0 => Some(Start),
        _ if px >= area.left + width - 20.0 => Some(End),
        _ => None,
    };
    if let Some(side) = side {
        let corner = if py <= area.top + height * edges.corner {
            TOP
        } else if py >= area.top + height - height * edges.corner {
            BOTTOM
        } else {
            0
        };
        let (tile, behind) = if side == Start { (LEFT, area.left - 1.0) } else { (RIGHT, area.right + 1.0) };
        Target { tile: tile | corner, maximize: false, passing: screen_at(behind as i32, y) }
    } else if edges.maximize && py <= area.top + 5.0 {
        Target { tile: 0, maximize: true, passing: screen_at(x, (area.top - 1.0) as i32) }
    } else {
        Target::default()
    }
}
