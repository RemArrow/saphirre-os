// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2022 Arjen Hiemstra <ahiemstra@heimr.nl>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Rect;
use std::array::from_fn;

/// A corner: where it is, and which part of the picture goes there.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub x: f64,
    pub y: f64,
    pub u: f64,
    pub v: f64,
}

/// A part of a window, for effects that bend it. The corners go clockwise from the top left.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quad(pub [Vertex; 4]);

/// From one side to the opposite one.
#[derive(Clone, Copy, Debug)]
struct Extent {
    from: f64,
    to: f64,
}

impl Extent {
    fn of(values: impl Iterator<Item = f64>) -> Extent {
        values.fold(Extent { from: f64::INFINITY, to: f64::NEG_INFINITY }, |e, value| Extent { from: e.from.min(value), to: e.to.max(value) })
    }
    fn is_empty(&self) -> bool { self.from == self.to }

    /// The pieces of this between lines that are `step` apart, one of which is at `origin`.
    fn pieces(self, origin: f64, step: f64) -> impl Iterator<Item = Extent> + Clone {
        let first = origin + ((self.from - origin) / step).floor() * step;
        let lines = std::iter::successors(Some(first), move |line| Some(line + step).filter(|next| next > line));
        let pieces = lines.take_while(move |&line| line < self.to).map(move |line| Extent { from: line.max(self.from), to: (line + step).min(self.to) });
        // The first one is empty if rounding puts a line right before `from` instead of on it.
        pieces.filter(|piece| piece.from < piece.to)
    }
}

impl Quad {
    fn across(&self) -> Extent { Extent::of(self.0.iter().map(|corner| corner.x)) }
    fn down(&self) -> Extent { Extent::of(self.0.iter().map(|corner| corner.y)) }
    pub fn bounds(&self) -> Rect<f64> {
        let (x, y) = (self.across(), self.down());
        Rect::new(x.from, y.from, x.to, y.to)
    }
    fn is_empty(&self) -> bool { self.across().is_empty() || self.down().is_empty() }

    /// The part of an upright quad that lies in there.
    fn part(&self, x: Extent, y: Extent) -> Quad {
        let (across, down) = (self.across(), self.down());
        let (per_x, per_y) = (1.0 / (across.to - across.from), 1.0 / (down.to - down.from));
        let corners = [(x.from, y.from), (x.to, y.from), (x.to, y.to), (x.from, y.to)];
        Quad(from_fn(|i| {
            let (x, y) = corners[i];
            let (right, low) = ((x - across.from) * per_x, (y - down.from) * per_y);
            let (left, high) = (1.0 - right, 1.0 - low);
            let mix = |part: fn(&Vertex) -> f64| {
                left * high * part(&self.0[0]) + right * high * part(&self.0[1]) + right * low * part(&self.0[2]) + left * low * part(&self.0[3])
            };
            Vertex { x, y, u: mix(|corner| corner.u), v: mix(|corner| corner.v) }
        }))
    }
}

/// The part of an upright quad between these sides.
pub fn part(quad: &Quad, left: f64, top: f64, right: f64, bottom: f64) -> Quad {
    quad.part(Extent { from: left, to: right }, Extent { from: top, to: bottom })
}

fn bounds(quads: &[Quad]) -> (Extent, Extent) {
    let corners = || quads.iter().flat_map(|quad| &quad.0);
    (Extent::of(corners().map(|corner| corner.x)), Extent::of(corners().map(|corner| corner.y)))
}

/// Cuts quads along a grid with cells of this size. The grid starts at the top left of all of them.
pub fn grid(quads: &[Quad], width: f64, height: f64, out: &mut Vec<Quad>) {
    let (x, y) = bounds(quads);
    for quad in quads {
        if quad.is_empty() || width.is_nan() || height.is_nan() || width <= 0.0 || height <= 0.0 {
            out.push(*quad);
            continue;
        }
        let columns = quad.across().pieces(x.from, width);
        for row in quad.down().pieces(y.from, height) {
            out.extend(columns.clone().map(|column| quad.part(column, row)));
        }
    }
}

/// Cuts quads along a grid with this many cells.
pub fn regular_grid(quads: &[Quad], columns: i32, rows: i32, out: &mut Vec<Quad>) {
    let (x, y) = bounds(quads);
    grid(quads, (x.to - x.from) / f64::from(columns), (y.to - y.from) / f64::from(rows), out);
}

/// Cuts quads in two at a line, which goes down at `at` if it is `vertical` and across otherwise.
pub fn split(quads: &[Quad], at: f64, vertical: bool, out: &mut Vec<Quad>) {
    for quad in quads {
        let (across, down) = (quad.across(), quad.down());
        let cut = if vertical { across } else { down };
        if quad.is_empty() || at <= cut.from || at >= cut.to {
            out.push(*quad);
            continue;
        }
        let (first, second) = (Extent { to: at, ..cut }, Extent { from: at, ..cut });
        out.extend([first, second].map(|half| if vertical { quad.part(half, down) } else { quad.part(across, half) }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(left: f64, top: f64, right: f64, bottom: f64) -> Quad {
        Quad([(left, top, 0.0, 0.0), (right, top, 1.0, 0.0), (right, bottom, 1.0, 1.0), (left, bottom, 0.0, 1.0)].map(|(x, y, u, v)| Vertex { x, y, u, v }))
    }
    fn area(quads: &[Quad]) -> f64 {
        quads.iter().map(|q| (q.across().to - q.across().from) * (q.down().to - q.down().from)).sum()
    }

    #[test]
    fn grids_cover_the_same_area() {
        let quads = [quad(0.0, 0.0, 100.0, 50.0), quad(100.0, 0.0, 130.0, 50.0)];
        let mut out = vec![];
        grid(&quads, 40.0, 40.0, &mut out);
        // Cells end at 40, 80 and 120, and the second quad starts at 100.
        assert_eq!(out.len(), 6 + 4);
        assert!((area(&out) - area(&quads)).abs() < 1e-9);
        assert_eq!(out[1].0[0], Vertex { x: 40.0, y: 0.0, u: 0.4, v: 0.0 });
        assert_eq!(out[5].0[2], Vertex { x: 100.0, y: 50.0, u: 1.0, v: 1.0 });
        out.clear();
        regular_grid(&quads, 13, 5, &mut out);
        assert_eq!(out.len(), 13 * 5);
        // Here, rounding matters. KWin makes additional parts without a size.
        for columns in 1..60 {
            out.clear();
            regular_grid(&[quad(0.1, 0.0, 0.7, 1.0), quad(0.7, 0.0, 1.3, 1.0)], columns, 1, &mut out);
            assert!(out.iter().all(|part| part.across().from < part.across().to));
            assert!((area(&out) - 1.2).abs() < 1e-9);
        }
    }

    #[test]
    fn splitting() {
        let quads = [quad(0.0, 0.0, 100.0, 50.0), quad(100.0, 0.0, 130.0, 50.0)];
        let mut out = vec![];
        split(&quads, 25.0, true, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!((out[0].0[1], out[1].0[0]), (Vertex { x: 25.0, y: 0.0, u: 0.25, v: 0.0 }, Vertex { x: 25.0, y: 0.0, u: 0.25, v: 0.0 }));
        out.clear();
        split(&quads, 50.0, false, &mut out);
        assert_eq!(out, quads);
    }

    #[test]
    fn nothing_to_cut() {
        let empty = quad(10.0, 0.0, 10.0, 50.0);
        let mut out = vec![];
        grid(&[empty], 5.0, 5.0, &mut out);
        // KWin never comes back from cells without a size.
        grid(&[quad(0.0, 0.0, 10.0, 10.0)], 0.0, 0.0, &mut out);
        grid(&[], 5.0, 5.0, &mut out);
        assert_eq!(out, [empty, quad(0.0, 0.0, 10.0, 10.0)]);
    }
}
