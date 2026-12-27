// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Panels, wallpapers and other surfaces that stick to the edges of a screen.
use std::collections::VecDeque;

/// Edges, as Qt counts them.
pub const TOP: u32 = 1;
pub const LEFT: u32 = 2;
pub const RIGHT: u32 = 4;
pub const BOTTOM: u32 = 8;

/// The edges for the protocol's number, which counts them in another order, or nothing if it has others in it.
pub fn edges(anchor: u32) -> Option<u32> {
    let edge = |bit: u32, edge: u32| if anchor & bit != 0 { edge } else { 0 };
    (anchor <= 15).then(|| edge(1, TOP) | edge(2, BOTTOM) | edge(4, LEFT) | edge(8, RIGHT))
}

/// The single edge that windows keep away from, or 0 to let the anchor decide. Nothing if it's several or none we know.
pub fn single_edge(number: u32) -> Option<u32> { edges(number).filter(|edges| edges.count_ones() < 2) }

/// Below the windows, above them, and so on. There are four.
pub fn layer_exists(layer: u32) -> bool { layer < 4 }

/// What a commit says something about, and what is different after it.
pub const FOCUS: u32 = 1;
pub const LAYER: u32 = 1 << 1;
pub const ANCHOR: u32 = 1 << 2;
pub const SIZE: u32 = 1 << 3;
pub const ZONE: u32 = 1 << 4;
pub const MARGINS: u32 = 1 << 5;
pub const EDGE: u32 = 1 << 6;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Shape {
    pub focus: bool,
    pub layer: u32,
    pub anchor: u32,
    pub edge: u32,
    pub size: [f64; 2],
    pub zone: f64,
    /// Left, top, right, bottom
    pub margins: [f64; 4],
}

impl Shape {
    /// The edge that windows keep away from. Without one that the program names, it's the anchor's, if that has one in the
    /// middle: a panel in a corner or across the whole screen has none.
    pub fn exclusive_edge(&self) -> u32 {
        const ALL: u32 = TOP | LEFT | RIGHT | BOTTOM;
        if self.zone <= 0.0 {
            return 0;
        }
        if self.edge != 0 {
            return self.edge;
        }
        let across = |edge| ALL ^ opposite(edge);
        [TOP, RIGHT, BOTTOM, LEFT].into_iter().find(|&edge| self.anchor == edge || self.anchor == across(edge)).unwrap_or(0)
    }
}

fn opposite(edge: u32) -> u32 {
    match edge {
        TOP => BOTTOM,
        BOTTOM => TOP,
        LEFT => RIGHT,
        _ => LEFT,
    }
}

/// What becomes of a commit.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Apply,
    /// It took its picture away, and starts again from nothing.
    Reset,
    /// There is a picture before anybody said how big it should be.
    TooEarly,
    /// It wants to be as wide or high as the screen lets it, but doesn't hold on to both sides.
    Width,
    Height,
    /// Windows should keep away from an edge that it isn't at.
    Edge,
}

#[derive(Debug, Default)]
pub struct Layer {
    pub shape: Shape,
    /// Sizes that we sent and that nobody answered yet
    pub serials: VecDeque<u32>,
    pub configured: bool,
    pub closed: bool,
    pub committed: bool,
    had_picture: bool,
}

/// Qt takes sizes and margins for the same if they only differ by rounding.
fn same(a: &[f64], b: &[f64]) -> bool {
    a.iter().zip(b).all(|(a, b)| {
        let apart = (a - b).abs();
        if *a == 0.0 || *b == 0.0 { apart <= 1e-12 } else { apart * 1e12 <= a.abs().min(b.abs()) }
    })
}

impl Layer {
    pub fn new(layer: u32) -> Layer { Layer { shape: Shape { layer, ..Shape::default() }, ..Layer::default() } }

    /// The program knows its size. An answer counts for everything that was sent before, too. False if we never sent that.
    pub fn acknowledge(&mut self, serial: u32) -> bool {
        let Some(at) = self.serials.iter().position(|sent| *sent == serial) else { return false };
        self.serials.drain(..=at);
        true
    }

    /// `given`: which parts of the shape the commit says something about. Also tells what is different now.
    pub fn apply(&mut self, given: u32, wish: &Shape, picture: bool) -> (Step, u32) {
        if picture && !self.configured {
            return (Step::TooEarly, 0);
        }
        let has = |part| given & part != 0;
        let anchor = if has(ANCHOR) { wish.anchor } else { self.shape.anchor };
        let holds = |edges| anchor & edges == edges;
        if has(SIZE) && wish.size[0] == 0.0 && !holds(LEFT | RIGHT) {
            return (Step::Width, 0);
        }
        if has(SIZE) && wish.size[1] == 0.0 && !holds(TOP | BOTTOM) {
            return (Step::Height, 0);
        }
        let edge = if has(EDGE) { wish.edge } else { self.shape.edge };
        if has(EDGE | ANCHOR) && edge != 0 && edge & anchor == 0 {
            return (Step::Edge, 0);
        }
        if !picture && self.had_picture {
            *self = Layer::new(1);
            return (Step::Reset, 0);
        }

        let old = self.shape;
        self.committed = true;
        self.had_picture |= picture;
        self.shape = Shape {
            focus: if has(FOCUS) { wish.focus } else { old.focus },
            layer: if has(LAYER) { wish.layer } else { old.layer },
            anchor,
            edge,
            size: if has(SIZE) { wish.size } else { old.size },
            zone: if has(ZONE) { wish.zone } else { old.zone },
            margins: if has(MARGINS) { wish.margins } else { old.margins },
        };
        let new = &self.shape;
        let part = |part, changed| if changed { part } else { 0 };
        let changed = part(FOCUS, old.focus != new.focus)
            | part(LAYER, old.layer != new.layer)
            | part(ANCHOR, old.anchor != new.anchor)
            | part(SIZE, !same(&old.size, &new.size))
            | part(ZONE, old.zone != new.zone)
            | part(MARGINS, !same(&old.margins, &new.margins));
        (Step::Apply, changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> (u32, Shape) { (ANCHOR | SIZE | ZONE, Shape { anchor: LEFT | TOP | RIGHT, size: [0.0, 30.0], zone: 30.0, ..Shape::default() }) }

    #[test]
    fn numbers() {
        assert_eq!([0, 1, 2, 4, 8, 15].map(edges), [0, TOP, BOTTOM, LEFT, RIGHT, 15].map(Some));
        assert_eq!((edges(16), edges(u32::MAX)), (None, None));
        assert_eq!([0, 1, 2, 4, 8].map(single_edge), [0, TOP, BOTTOM, LEFT, RIGHT].map(Some));
        assert_eq!([3, 15, 16, 32].map(single_edge), [None; 4]);
        assert!(layer_exists(3) && !layer_exists(4) && !layer_exists(u32::MAX));
    }

    #[test]
    fn a_panel_appears() {
        let mut layer = Layer::new(2);
        let (given, wish) = panel();
        assert_eq!(layer.apply(given, &wish, false), (Step::Apply, ANCHOR | SIZE | ZONE));
        assert!(layer.committed && layer.shape.layer == 2 && layer.shape.exclusive_edge() == TOP);
        assert_eq!(layer.apply(0, &Shape::default(), true), (Step::TooEarly, 0));
        layer.configured = true;
        assert_eq!(layer.apply(0, &Shape::default(), true), (Step::Apply, 0));
        assert_eq!(layer.apply(FOCUS, &Shape { focus: true, ..wish }, true), (Step::Apply, FOCUS));
        // Without its picture it starts again, on the layer below the windows.
        assert_eq!(layer.apply(0, &Shape::default(), false), (Step::Reset, 0));
        assert!(!layer.committed && !layer.configured && layer.shape == Shape { layer: 1, ..Shape::default() });
        assert_eq!(layer.apply(0, &Shape::default(), false), (Step::Apply, 0));
    }

    #[test]
    fn refused() {
        let (given, wish) = panel();
        let try_it = |change: fn(&mut Shape)| {
            let mut wish = wish;
            change(&mut wish);
            Layer::new(0).apply(given | EDGE, &wish, false).0
        };
        assert_eq!(try_it(|_| ()), Step::Apply);
        assert_eq!(try_it(|wish| wish.anchor = LEFT | TOP), Step::Width);
        assert_eq!(try_it(|wish| wish.size = [5.0, 0.0]), Step::Height);
        assert_eq!(try_it(|wish| wish.size = [0.0, 0.0]), Step::Height);
        assert_eq!(try_it(|wish| wish.edge = BOTTOM), Step::Edge);
        // The edge from before must fit to a new anchor, too.
        let mut layer = Layer::new(0);
        layer.apply(given | EDGE, &Shape { edge: TOP, ..wish }, false);
        assert_eq!(layer.apply(ANCHOR, &Shape { anchor: BOTTOM, ..Shape::default() }, false).0, Step::Edge);
        assert_eq!(layer.shape.anchor, wish.anchor);
    }

    #[test]
    fn answers() {
        let mut layer = Layer { serials: [1, 2, 3, 2].into(), ..Layer::default() };
        assert!(layer.acknowledge(2) && layer.serials == [3, 2]);
        assert!(!layer.acknowledge(1) && layer.serials == [3, 2]);
        assert!(layer.acknowledge(2) && layer.serials.is_empty());
    }

    #[test]
    fn edge_to_keep_away_from() {
        let edge = |anchor, edge, zone| Shape { anchor, edge, zone, ..Shape::default() }.exclusive_edge();
        assert_eq!(edge(TOP, 0, 0.0), 0);
        assert_eq!(edge(TOP, 0, -1.0), 0);
        assert_eq!(edge(TOP | LEFT, LEFT, 5.0), LEFT);
        assert_eq!([TOP, RIGHT, BOTTOM, LEFT].map(|side| edge(side, 0, 5.0)), [TOP, RIGHT, BOTTOM, LEFT]);
        assert_eq!([LEFT | TOP | RIGHT, TOP | RIGHT | BOTTOM, RIGHT | BOTTOM | LEFT, BOTTOM | LEFT | TOP].map(|side| edge(side, 0, 5.0)), [TOP, RIGHT, BOTTOM, LEFT]);
        assert_eq!([0, TOP | LEFT, TOP | BOTTOM, 15].map(|side| edge(side, 0, 5.0)), [0; 4]);
    }

    #[test]
    fn rounding_is_no_change() {
        let mut layer = Layer::new(0);
        layer.apply(SIZE | MARGINS, &Shape { size: [0.1 + 0.2, 1.0], margins: [0.1 + 0.2, 0.0, 0.0, 0.0], ..Shape::default() }, false);
        assert_eq!(layer.apply(SIZE | MARGINS, &Shape { size: [0.3, 1.0], margins: [0.3, 0.0, 0.0, 0.0], ..Shape::default() }, false), (Step::Apply, 0));
        assert_eq!(layer.apply(MARGINS, &Shape { margins: [0.3, 0.0, 1.0, 0.0], ..Shape::default() }, false), (Step::Apply, MARGINS));
    }
}
