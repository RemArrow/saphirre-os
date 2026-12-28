// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2022 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Walk the same tree in paint order for damage and in reverse for direct scanout.
use crate::round::Round;
use crate::tree::{Id, Space, Tree};
use crate::view::View;
use facet_geometry::{self as geometry, Answer, Margins, Number, Rect, View as Region};

type Pixels = Rect<i32>;

/// One rectangle (including the empty one) needs no allocation.
#[derive(Default, Clone, Debug)]
pub struct Area<T = i32> {
    bounds: Rect<T>,
    parts: Vec<Rect<T>>,
}

impl<T: Number> Area<T> {
    pub fn new(r: Region<T>) -> Self { Self { bounds: r.bounds, parts: r.rects.to_vec() } }

    pub fn region(&self) -> Region<'_, T> { Region { bounds: self.bounds, rects: &self.parts } }

    fn apply(&mut self, r: Region<T>, operation: impl FnOnce(&Region<T>, &Region<T>, &mut Vec<Rect<T>>) -> Answer<T>) {
        let mut parts = Vec::new();
        *self = match operation(&self.region(), &r, &mut parts) {
            Answer::Left => return,
            Answer::Right => Self::new(r),
            Answer::One(bounds) => Self { bounds, parts: Vec::new() },
            Answer::Empty => Self::default(),
            Answer::Many(bounds) => Self { bounds, parts },
        };
    }

    fn add(&mut self, r: Region<T>) {
        if !r.is_empty() {
            self.apply(r, geometry::united);
        }
    }

    fn include(&mut self, bounds: Rect<T>) { self.add(Region { bounds, rects: &[] }); }

    pub(crate) fn clip(&mut self, bounds: Rect<T>) { self.apply(Region { bounds, rects: &[] }, geometry::intersected); }

    pub(crate) fn remove(&mut self, r: Region<T>) { self.apply(r, geometry::subtracted); }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Surface {
    pub dma: bool,
    pub bits: u32,
    pub interval: i64,
}

impl Surface {
    pub fn candidate(self, opaque: bool, full: bool) -> bool {
        self.dma && ((0..50_000_000).contains(&self.interval) || (opaque && full && self.bits <= 32))
    }
}

/// Round corners of an item or of one around it, in the item's coordinates.
#[derive(Clone, Copy)]
struct Shape {
    round: Round,
    bounds: Rect<f64>,
}

pub trait Paint {
    fn draws(&self, item: Id, holes: bool) -> bool;
    fn round(&self, item: Id) -> Round;
    fn opaque(&mut self, item: Id) -> Region<'_, f64>;
    fn surface(&self, item: Id) -> Surface;
    fn black(&self, item: Id) -> bool;
    fn take(&mut self, item: Id) -> Region<'_, i32>;
    fn background(&self, item: Id) -> Option<u32>;
}

pub struct Scene<'a, T, P> {
    pub tree: &'a T,
    pub paint: &'a mut P,
    pub view: View,
}

impl<'a, T: Tree, P: Paint> Scene<'a, T, P> {
    fn shape(&self, id: Id, parent: Option<Shape>) -> Option<Shape> {
        let round = self.paint.round(id);
        if !round.is_square() {
            return Some(Shape { round, bounds: self.tree.node(id).rect() });
        }
        parent.map(|parent| {
            let p = self.tree.step(id).position;
            Shape { bounds: self.tree.map(id, Space::Local, parent.bounds.translated(-p.x, -p.y), 1.), ..parent }
        })
    }

    fn on_screen(&self, id: Id) -> bool {
        let n = self.tree.node(id);
        n.visible && self.view.rect.intersects(&self.tree.in_view(id, n.bounds, self.view.scale))
    }

    fn device(&self, id: Id, r: Rect<f64>) -> Pixels {
        self.view.device(self.tree.in_view(id, r, self.view.scale)).rounded()
    }

    fn order(&self, id: Id) -> (&'a [Id], &'a [Id]) {
        let children = self.tree.children(id, true);
        children.split_at(children.partition_point(|&child| self.tree.z(child) < 0))
    }

    fn cover(&mut self, id: Id, parent: Option<Shape>, out: &mut Area) {
        let node = self.tree.node(id);
        if !node.visible || node.opacity < 1. {
            return;
        }
        let shape = self.shape(id, parent);
        if self.paint.draws(id, true) {
            let v = self.view;
            let mut device = None;
            let whole = self.paint.opaque(id);
            let inside = shape.map(|shape| shape.round.clip(&whole, &shape.bounds));
            for &r in inside.as_ref().map_or(whole, Area::region).rects() {
                let map = |r| v.device(self.tree.in_view(id, r, v.scale)).rounded();
                out.include(map(r).intersected(device.get_or_insert_with(|| map(node.rect()))));
            }
        }
        for &child in self.tree.children(id, false) {
            self.cover(child, shape, out);
        }
    }

    pub fn opaque(&mut self, id: Id, opacity: f64, translucent: bool) -> Area {
        let mut area = Area::default();
        if opacity == 1. && !translucent {
            self.cover(id, None, &mut area);
        }
        area
    }

    fn accumulate(&mut self, id: Id, window: &mut Area, all: &mut Area, through: &mut Area) {
        let (below, above) = self.order(id);
        for &child in below {
            self.accumulate(child, window, all, through);
        }
        if self.paint.draws(id, false) {
            let dirty = self.paint.take(id);
            window.add(dirty);
            all.add(dirty);
        }
        if let Some(expand) = self.paint.background(id) {
            let rect = self.device(id, self.tree.node(id).rect());
            if all.region().intersects_rect(&rect) {
                window.include(rect);
                all.include(rect);
                if expand != 0 {
                    let p = expand as i32;
                    let mut spread = all.clone();
                    spread.apply(Region { bounds: rect, rects: &[] }, |area, _, parts| {
                        geometry::grown(area, &Margins { left: p, top: p, right: p, bottom: p }, parts)
                    });
                    spread.clip(rect);
                    through.add(spread.region());
                }
            }
        }
        for &child in above {
            self.accumulate(child, window, all, through);
        }
    }

    pub fn damage(&mut self, overlay: Id, windows: &mut [Window], layer: Area, mut damage: Area) -> Area {
        // Work up from the bottom for background effects, then back down to discard hidden damage.
        let mut all = layer.clone();
        let mut through = layer.clone();
        for w in windows.iter_mut() {
            w.opaque.remove(through.region());
            self.accumulate(w.item, &mut w.dirty, &mut all, &mut through);
        }
        self.accumulate(overlay, &mut damage, &mut all, &mut through);
        damage.add(layer.region());
        let mut opaque = self.opaque(overlay, 1., false);
        for w in windows.iter().rev() {
            if !w.dirty.bounds.is_empty() {
                let mut part = w.dirty.clone();
                part.remove(opaque.region());
                damage.add(part.region());
            }
            if w.covers() {
                opaque.add(w.opaque.region());
            }
        }
        damage
    }

    pub fn layers(mut self, request: Request) -> Vec<Id> {
        let Request { root, overlay, cursor, limit, software_cursor, blocked } = request;
        if blocked {
            return vec![root];
        }
        // Layer coordinates do not include the render offset, but clipping still uses the whole device rectangle.
        let mut layers = Layers { screen: self.view.device_rect(), limit, ..Layers::default() };
        self.view.offset = [0; 2];
        let mut result = Search::More;
        for &item in self.tree.children(overlay, true).iter().rev() {
            if !self.on_screen(item) {
                continue;
            }
            result = if item != cursor {
                self.search(item, 1., None, &mut layers)
            } else if software_cursor {
                layers.composite = true;
                layers.occupied.include(self.device(item, self.tree.node(item).bounds).intersected(&layers.screen));
                Search::More
            } else {
                layers.push(item, false)
            };
            if result != Search::More {
                break;
            }
        }
        if result == Search::More {
            result = self.search(root, 1., None, &mut layers);
        }
        if result == Search::Failed {
            return if limit > 1 && !software_cursor && self.on_screen(cursor) { vec![cursor, root] } else { vec![root] };
        }
        if layers.composite || (layers.above.is_empty() && layers.below.is_empty()) {
            layers.above.push(root);
        }
        layers.above.extend(layers.below);
        layers.above
    }

    fn search(&mut self, id: Id, opacity: f64, parent: Option<Shape>, layers: &mut Layers) -> Search {
        let screen = layers.screen;
        if layers.opaque.region().contains(&screen) {
            return Search::Done;
        }
        let node = self.tree.node(id);
        if node.opacity == 0. || node.bounds.is_empty() || !self.on_screen(id) {
            return Search::More;
        }
        if node.effects {
            layers.effected.include(self.device(id, node.bounds));
            layers.composite = true;
            return Search::More;
        }
        let opacity = opacity * node.opacity;
        if opacity < 1. {
            return Search::More;
        }
        let shape = self.shape(id, parent);
        let (below, above) = self.order(id);
        for &child in above.iter().rev() {
            let result = self.search(child, opacity, shape, layers);
            if result != Search::More {
                return result;
            }
        }
        let rect = self.device(id, node.rect()).intersected(&screen);
        if !rect.is_empty() && !layers.opaque.region().contains(&rect) {
            let mut area = Area::default();
            let v = self.view;
            for &r in self.paint.opaque(id).rects() {
                area.include(v.device(self.tree.in_view(id, r, v.scale)).rounded());
            }
            let opaque = area.region().contains(&rect);
            if !layers.effected.region().intersects_rect(&rect) && self.paint.surface(id).candidate(opaque, rect.contains(&screen)) {
                let under = layers.occupied.region().intersects_rect(&rect) || shape.is_some_and(|shape| shape.round.clips(&node.rect(), &shape.bounds));
                if (under && !opaque) || layers.push(id, under) == Search::Failed {
                    return Search::Failed;
                }
            } else {
                layers.occupied.include(rect);
                if !layers.composite && area.region().contains(&screen) && self.paint.black(id) {
                    return Search::Done;
                }
                layers.composite = true;
            }
            layers.opaque.add(area.region());
            if layers.opaque.region().contains(&screen) {
                return Search::Done;
            }
        }
        for &child in below.iter().rev() {
            let result = self.search(child, opacity, shape, layers);
            if result != Search::More {
                return result;
            }
        }
        Search::More
    }
}

#[derive(Default)]
pub struct Window {
    pub item: Id,
    pub dirty: Area,
    pub opaque: Area,
    pub bounds: Pixels,
    pub transformed: bool,
    pub translucent: bool,
    pub draws: bool,
}

impl Window {
    fn covers(&self) -> bool { !self.transformed && !self.translucent && self.draws }
}

/// What remains after the visible part of each window is the background.
pub fn cull(windows: &mut [Window], mut visible: Area, screen: Pixels) -> Area {
    for w in windows.iter_mut().rev() {
        w.dirty = visible.clone();
        w.dirty.clip(screen);
        if !w.transformed {
            w.dirty.clip(w.bounds);
        }
        if w.covers() {
            visible.remove(w.opaque.region());
        }
    }
    visible
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Request {
    pub root: Id,
    pub overlay: Id,
    pub cursor: Id,
    pub limit: isize,
    pub software_cursor: bool,
    pub blocked: bool,
}

#[derive(PartialEq, Eq)]
enum Search {
    More,
    Done,
    Failed,
}

#[derive(Default)]
struct Layers {
    screen: Pixels,
    limit: isize,
    occupied: Area,
    opaque: Area,
    effected: Area,
    above: Vec<Id>,
    below: Vec<Id>,
    composite: bool,
}

impl Layers {
    fn push(&mut self, item: Id, under: bool) -> Search {
        if under { &mut self.below } else { &mut self.above }.push(item);
        let used = self.above.len() + self.below.len() + usize::from(self.composite);
        if used > self.limit.max(0) as usize { Search::Failed } else { Search::More }
    }
}
