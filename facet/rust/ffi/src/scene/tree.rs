// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{slice, slice_mut};
use facet_geometry::Rect;
use facet_scene::tree::{self, Change, Damage, Destination, Id, Matrix, Node, Space, Step, Tree, Update};
use facet_scene::view::{self, Display, View};

#[repr(C)]
struct List {
    data: *const Id,
    len: usize,
}

/// The items stay alive and linked throughout a walk. Only caches change, never a borrowed list.
/// The owner emits signals between walks, when there are no outstanding borrows.
#[repr(C)]
pub(super) struct Links {
    step: extern "C" fn(Id) -> Step,
    node: extern "C" fn(Id) -> Node,
    children: extern "C" fn(Id, bool) -> List,
    z: extern "C" fn(Id) -> i32,
    matrix: extern "C" fn(Id, bool) -> Matrix,
    cache: extern "C" fn(Id, &Matrix),
    map: extern "C" fn(Id, Space, &Rect<f64>, f64) -> Rect<f64>,
}

impl Tree for Links {
    fn step(&self, id: Id) -> Step { (self.step)(id) }
    fn node(&self, id: Id) -> Node { (self.node)(id) }
    fn children(&self, id: Id, sorted: bool) -> &[Id] {
        let list = (self.children)(id, sorted);
        unsafe { slice(list.data, list.len) }
    }
    fn z(&self, id: Id) -> i32 { (self.z)(id) }
    fn matrix(&self, id: Id, scene: bool) -> Matrix { (self.matrix)(id, scene) }
    fn cache(&self, id: Id, m: &Matrix) { (self.cache)(id, m) }
    fn map(&self, id: Id, space: Space, r: Rect<f64>, scale: f64) -> Rect<f64> { (self.map)(id, space, &r, scale) }
}

#[unsafe(no_mangle)]
extern "C" fn facet_item_bounds(tree: &Links, item: Id) -> Rect<f64> { tree.bounds(item) }

#[unsafe(no_mangle)]
extern "C" fn facet_item_parent_bounds(tree: &Links, item: Id) -> Rect<f64> { tree.to_parent(item) }

#[unsafe(no_mangle)]
extern "C" fn facet_item_transforms(tree: &Links, item: Id) { tree.update(item); }

#[unsafe(no_mangle)]
extern "C" fn facet_item_scene(tree: &Links, item: Id, rect: &Rect<f64>, inverse: bool) -> Rect<f64> { tree.scene(item, *rect, inverse) }

#[unsafe(no_mangle)]
extern "C" fn facet_item_view(tree: &Links, item: Id, rect: &Rect<f64>, scale: f64) -> Rect<f64> { tree.in_view(item, *rect, scale) }

#[unsafe(no_mangle)]
extern "C" fn facet_item_painted(tree: &Links, item: Id, rect: &Rect<f64>, view: &View) -> Rect<i32> { tree.painted(item, *rect, *view) }

#[unsafe(no_mangle)]
extern "C" fn facet_item_visible(tree: &Links, item: Id) -> bool { tree.visible(item) }

#[unsafe(no_mangle)]
extern "C" fn facet_item_contents(tree: &Links, item: Id) -> bool { tree.contents(item) }

#[unsafe(no_mangle)]
extern "C" fn facet_item_ancestor(tree: &Links, item: Id, other: Id) -> bool { tree.ancestor(item, other) }

#[unsafe(no_mangle)]
extern "C" fn facet_item_scanout(tree: &Links, item: Id) -> bool { tree.scanout(item) }

/// # Safety
/// Both operations take an exclusive list of `len` item pointers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_item_sort(tree: &Links, items: *mut Id, len: usize) { tree.sort(unsafe { slice_mut(items, len) }); }

#[unsafe(no_mangle)]
unsafe extern "C" fn facet_item_stack(items: *mut Id, len: usize, item: Id, sibling: Id, after: bool) -> bool {
    tree::restack(unsafe { slice_mut(items, len) }, item, sibling, after)
}

#[unsafe(no_mangle)]
extern "C" fn facet_item_update(change: Change, visible: bool) -> Update { tree::update(change, visible) }

#[unsafe(no_mangle)]
extern "C" fn facet_item_destination(damage: Damage, draws: bool, hole: bool, moves: bool) -> Destination {
    tree::destination(damage, draws, hole, moves)
}

/// # Safety
/// There are `len` displays and the tree is stable during the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_item_primary(tree: &Links, item: Id, rect: &Rect<f64>, displays: *const Display, len: usize) -> usize {
    view::primary(unsafe { slice(displays, len) }, |scale| tree.in_view(item, *rect, scale))
}
