use facet_geometry::Rect;

/// How close things have to be to pull a window towards them.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zones {
    pub border: f64,
    pub window: f64,
    pub center: f64,
    /// Only snap where the window is over the edge already.
    pub only_beyond: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    Start,
    End,
}
use Edge::{End, Start};

/// From left to right, or from top to bottom.
#[derive(Clone, Copy, Debug)]
struct Span {
    start: f64,
    end: f64,
}

fn spans(rect: &Rect<f64>) -> [Span; 2] { [Span { start: rect.left, end: rect.right }, Span { start: rect.top, end: rect.bottom }] }

impl Span {
    fn center(&self) -> f64 { (self.start + self.end) / 2.0 }
    fn length(&self) -> f64 { self.end - self.start }
    fn is_beside(&self, other: &Span) -> bool { self.start <= other.end && other.start <= self.end }
    fn touches(&self, other: &Span) -> bool { self.start == other.end || self.end == other.start }

    /// How far an edge is over a line, seen from the inside.
    fn beyond(&self, edge: Edge, line: f64) -> f64 {
        match edge {
            Start => line - self.start,
            End => self.end - line,
        }
    }

    /// Whether to snap to a line that is this far away.
    fn attracts(beyond: f64, distance: f64, only_beyond: bool) -> bool { beyond.abs() < distance && (!only_beyond || beyond > 0.0) }
}

/// A window that is moved, seen along one axis.
struct Moved {
    /// Where the pointer has it.
    at: Span,
    /// Where it goes.
    to: Span,
    /// How far it is to the closest line so far.
    distance: f64,
    only_beyond: bool,
}

impl Moved {
    fn snap(&mut self, edge: Edge, line: f64, zone: f64) -> Option<f64> {
        let beyond = self.at.beyond(edge, line);
        if !Span::attracts(beyond, self.distance.min(zone), self.only_beyond) {
            return None;
        }
        self.distance = beyond.abs();
        let length = self.at.length();
        self.go_to(if edge == Start { line } else { line - length });
        Some(beyond)
    }

    /// Once a window is inside a border and close to it, nothing else pulls it away.
    fn snap_to_border(&mut self, edge: Edge, line: f64, zone: f64) {
        if let Some(beyond) = self.snap(edge, line, zone) {
            self.distance = beyond;
        }
    }

    fn go_to(&mut self, start: f64) { self.to = Span { start, end: start + self.at.length() }; }
}

/// Where a window goes that is moved to `window`. `maximized` is for sideways, and for up and down.
///
/// With `unrestricted`, a window can be above the area without being taken for one at its top edge.
pub fn snap_position(window: &Rect<f64>, area: &Rect<f64>, others: &[Rect<f64>], zones: &Zones, adjust: f64, maximized: [bool; 2], unrestricted: bool) -> (f64, f64) {
    let area = spans(area);
    let mut axes = spans(window).map(|at| Moved { at, to: at, distance: f64::INFINITY, only_beyond: zones.only_beyond });

    for i in 0..2 {
        // It takes more to pull a maximized window out of its place.
        let zone = if maximized[i] { (zones.border + 2.0).max(area[i].length() / 16.0) } else { zones.border };
        axes[i].snap_to_border(Start, area[i].start, zone * adjust);
        axes[i].snap_to_border(End, area[i].end, zone * adjust);
    }

    let zone = zones.window * adjust;
    for other in others {
        let other = spans(other);
        // Side by side.
        for i in [0, 1] {
            if !maximized[i] && axes[1 - i].at.is_beside(&other[1 - i]) {
                axes[i].snap(Start, other[i].end, zone);
                axes[i].snap(End, other[i].start, zone);
            }
        }
        // If they touch now, the corners can go together too.
        for i in [1, 0] {
            if !maximized[i] && axes[1 - i].to.touches(&other[1 - i]) {
                axes[i].snap(End, other[i].end, zone);
                axes[i].snap(Start, other[i].start, zone);
            }
        }
    }

    let zone = zones.center * adjust;
    let to_center = [0, 1].map(|i| {
        let distance = (area[i].center() - (axes[i].at.start + axes[i].at.length() / 2.0)).abs();
        (distance < zone && distance < axes[i].distance).then_some(area[i].center() - axes[i].at.length() / 2.0)
    });
    match to_center {
        [Some(x), Some(y)] => return (x, y),
        [x, y] if zones.border > 0.0 => {
            let at_side = axes[0].to.start == area[0].start || axes[0].to.start == area[0].end - axes[0].at.length();
            let top = axes[1].to.start;
            let at_top = top == area[1].start || (!unrestricted && top < area[1].start);
            if let (true, Some(y)) = (at_side, y) {
                axes[1].go_to(y);
            } else if let (true, Some(x)) = (at_top || top == area[1].end - axes[1].at.length(), x) {
                axes[0].go_to(x);
            }
        }
        _ => {}
    }
    (axes[0].to.start, axes[1].to.start)
}

/// Which edge or which corner of a window someone pulls. The numbers are those of `KWin::Gravity`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gravity {
    Center,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Gravity {
    /// Which edges move: from left to right, and from top to bottom.
    pub(crate) fn edges(self) -> [Option<Edge>; 2] {
        use Gravity::*;
        let sideways = match self {
            Left | TopLeft | BottomLeft => Some(Start),
            Right | TopRight | BottomRight => Some(End),
            Center | Top | Bottom => None,
        };
        let vertical = match self {
            Top | TopLeft | TopRight => Some(Start),
            Bottom | BottomLeft | BottomRight => Some(End),
            Center | Left | Right => None,
        };
        [sideways, vertical]
    }
}

/// A window that is resized, seen along one axis.
struct Resized {
    now: Span,
    edge: Option<Edge>,
    distance: f64,
    only_beyond: bool,
}

impl Resized {
    /// Snaps the edge that moves to the line that is meant for it.
    fn snap(&mut self, for_start: f64, for_end: f64) {
        let Some(edge) = self.edge else { return };
        let line = if edge == Start { for_start } else { for_end };
        let beyond = self.now.beyond(edge, line);
        if Span::attracts(beyond, self.distance, self.only_beyond) {
            self.distance = beyond.abs();
            match edge {
                Start => self.now.start = line,
                End => self.now.end = line,
            }
        }
    }
}

/// The size and position of a window that is resized to `window`.
pub fn snap_size(window: &Rect<f64>, area: &Rect<f64>, others: &[Rect<f64>], zones: &Zones, gravity: Gravity) -> Rect<f64> {
    let (area, before) = (spans(area), spans(window));
    let edges = gravity.edges();
    let mut axes = [0, 1].map(|i| Resized { now: before[i], edge: edges[i], distance: zones.border, only_beyond: zones.only_beyond });
    for (axis, area) in axes.iter_mut().zip(&area) {
        axis.snap(area.start, area.end);
        axis.distance = zones.window;
    }
    for other in others {
        let other = spans(other);
        if before[0].is_beside(&other[0]) {
            axes[1].snap(other[1].end, other[1].start);
        }
        if axes[1].now.is_beside(&other[1]) {
            axes[0].snap(other[0].end, other[0].start);
        }
        for i in [1, 0] {
            if axes[1 - i].now.touches(&other[1 - i]) {
                axes[i].snap(other[i].start, other[i].end);
            }
        }
    }
    let [x, y] = axes.map(|axis| axis.now);
    Rect::new(x.start, y.start, x.end, y.end)
}
