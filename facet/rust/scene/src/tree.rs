// SPDX-FileCopyrightText: 2021, 2022 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Items can live without a scene, change scenes and be inspected from a signal in the middle of a change.
//! Borrow their links for one walk at a time. Zero means no parent.
use crate::Size;
use crate::view::View;
use facet_geometry::{Point, Rect};

pub type Id = usize;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Step {
    pub parent: Id,
    pub position: Point,
    pub transformed: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Node {
    pub bounds: Rect<f64>,
    pub size: Size,
    pub opacity: f64,
    pub visible: bool,
    pub explicit: bool,
    pub effects: bool,
}

impl Node {
    pub fn rect(self) -> Rect<f64> { Rect::new(0.0, 0.0, self.size.width, self.size.height) }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix(pub [[f64; 3]; 3]);

impl Matrix {
    pub const IDENTITY: Self = Self([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]);

    /// Points multiply from the left. Almost all items only move.
    pub fn then(self, other: Self) -> Self {
        let [x, y, p] = self.0;
        let [u, v, q] = other.0;
        if u == Self::IDENTITY.0[0] && v == Self::IDENTITY.0[1] && q[2] == 1.0 && x[2] == 0.0 && y[2] == 0.0 && p[2] == 1.0 {
            return Self([x, y, [p[0] + q[0], p[1] + q[1], 1.]]);
        }
        Self(self.0.map(|r| std::array::from_fn(|i| r[0] * u[i] + r[1] * v[i] + r[2] * q[i])))
    }

    fn translated(self, p: Point) -> Self {
        let mut shift = Self::IDENTITY;
        shift.0[2] = [p.x, p.y, 1.];
        self.then(shift)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub enum Space {
    Parent,
    Local,
    Pixels,
    Scene,
    FromScene,
}

/// The list and transform caches belong to the owner of the items. Mapping a rectangle with a projective
/// transform, including near-plane clipping, stays with the matrix library used by the renderer.
pub trait Tree {
    fn step(&self, id: Id) -> Step;
    fn node(&self, id: Id) -> Node;
    fn children(&self, id: Id, sorted: bool) -> &[Id];
    fn z(&self, id: Id) -> i32;
    fn matrix(&self, id: Id, scene: bool) -> Matrix;
    fn cache(&self, id: Id, matrix: &Matrix);
    fn map(&self, id: Id, space: Space, r: Rect<f64>, scale: f64) -> Rect<f64>;

    fn to_parent(&self, id: Id) -> Rect<f64> {
        let p = self.step(id).position;
        self.map(id, Space::Parent, self.node(id).bounds, 1.).translated(p.x, p.y)
    }

    fn bounds(&self, id: Id) -> Rect<f64> {
        // Even hidden children count. An empty rectangle still has a position.
        self.children(id, false).iter().fold(self.node(id).rect(), |r, &child| r.united(&self.to_parent(child)))
    }

    fn update(&self, id: Id) {
        let parent = self.step(id).parent;
        self.update_below(id, if parent == 0 { Matrix::IDENTITY } else { self.matrix(parent, true) });
    }

    fn update_below(&self, id: Id, parent: Matrix) {
        let step = self.step(id);
        let local = if step.transformed { self.matrix(id, false) } else { Matrix::IDENTITY };
        let scene = local.translated(step.position).then(parent);
        self.cache(id, &scene);
        for &child in self.children(id, false) {
            self.update_below(child, scene);
        }
    }

    fn scene(&self, id: Id, r: Rect<f64>, inverse: bool) -> Rect<f64> {
        if r.is_empty() { Rect::default() } else { self.map(id, if inverse { Space::FromScene } else { Space::Scene }, r, 1.) }
    }

    /// This is the renderer's translation grid. Each ancestor snaps independently, without the effect transforms.
    fn in_view(&self, mut id: Id, mut r: Rect<f64>, scale: f64) -> Rect<f64> {
        while id != 0 {
            let step = self.step(id);
            let p = step.position * scale;
            r = r.translated(p.x.round() / scale, p.y.round() / scale);
            id = step.parent;
        }
        r
    }

    /// Damage includes the transforms. Round the local edges first, then walk in device pixels.
    fn painted(&self, mut id: Id, r: Rect<f64>, view: View) -> Rect<i32> {
        let scale = view.scale;
        let mut pixels = Rect::from(r.scaled(scale, scale).rounded());
        while id != 0 {
            let step = self.step(id);
            if step.transformed {
                pixels = self.map(id, Space::Pixels, pixels, scale);
            }
            let p = step.position * scale;
            pixels = pixels.translated(p.x.round(), p.y.round());
            id = step.parent;
        }
        view.device(pixels.scaled(1.0 / scale, 1.0 / scale)).rounded_out().intersected(&view.device_rect())
    }

    fn visible(&self, id: Id) -> bool {
        let parent = self.step(id).parent;
        self.node(id).explicit && (parent == 0 || self.node(parent).visible)
    }

    fn contents(&self, id: Id) -> bool {
        let n = self.node(id);
        n.visible && (!n.rect().is_empty() || self.children(id, false).iter().any(|&c| self.contents(c)))
    }

    fn ancestor(&self, id: Id, item: Id) -> bool {
        // A childRemoved handler can still see the old parent pointer. Follow the lists.
        self.children(id, false).iter().any(|&c| c == item || self.ancestor(c, item))
    }

    fn sort(&self, siblings: &mut [Id]) { siblings.sort_by_key(|&id| self.z(id)); }

    fn scanout(&self, id: Id) -> bool { !self.children(id, false).iter().any(|&child| self.node(child).visible) }
}

/// Insertion is relative to the list after removing the moving item.
pub fn restack(siblings: &mut [Id], item: Id, sibling: Id, after: bool) -> bool {
    let index = |needle| siblings.iter().position(|&id| id == needle);
    let (Some(from), Some(other)) = (index(item), index(sibling)) else { return false };
    if from == other {
        return false;
    }
    let to = other - usize::from(from < other) + usize::from(after);
    if from < to {
        siblings[from..=to].rotate_left(1);
    } else if from > to {
        siblings[to..=from].rotate_right(1);
    }
    from != to
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Position,
    Size,
    Transform,
    Opacity,
    Order,
    Visibility,
    Border,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    None,
    Move,
    Rect,
    Bounds,
    Scene,
    Frame,
}

#[repr(C)]
pub struct Update {
    pub before: Damage,
    pub after: Damage,
    pub transform: bool,
    pub parent_bounds: bool,
    pub bounds: bool,
}

/// A change may expose the old location as well as dirty the new one. Hiding bypasses the normal visibility check.
pub fn update(change: Change, visible: bool) -> Update {
    use Change::*;
    use Damage::*;
    let (before, after) = match change {
        Visibility if !visible => (None, Scene),
        _ if !visible => (None, None),
        Position => (Move, Move),
        Size => (Rect, Rect),
        Transform => (Bounds, Bounds),
        Visibility | Opacity => (None, Bounds),
        Order => (None, Scene),
        Border => (None, Rect),
    };
    let transform = matches!(change, Position | Transform);
    Update { before, after, transform, parent_bounds: transform, bounds: change == Size }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Skip,
    Schedule,
    Item,
    Scene,
}

pub fn destination(damage: Damage, draws: bool, hole: bool, moves_with_layer: bool) -> Destination {
    match damage {
        Damage::Scene if draws || hole => Destination::Scene,
        Damage::None => Destination::Skip,
        _ if !draws => Destination::Skip,
        Damage::Move if moves_with_layer => Destination::Schedule,
        Damage::Frame => Destination::Schedule,
        _ => Destination::Item,
    }
}
