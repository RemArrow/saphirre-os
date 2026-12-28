// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{slice, slice_mut};
use facet_geometry::{Point, Rect};
use facet_placement::{Gravity, drag::Size, x11::{self as geometry, Drag, Frame, Resize}};
use facet_policy::x11::{
    self, Decoration,
    event::{self, Change, Mapping},
    group::{self, Application, Link, Match, Node, Transient},
    manage::{self, Focus, Home, Icon, Parent, Show, Start, Visibility},
    request::{self, Changes, Configure, Stack, Sync},
    time::{self, FocusEvent, Missing},
};

#[unsafe(no_mangle)]
extern "C" fn facet_x11_position(frame: &Frame, at: &Point, to_client: bool) -> Point { frame.position(*at, to_client) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_size(frame: &Frame, size: &Size, to_client: bool) -> Size { frame.size(*size, to_client) }

/// # Safety
/// values holds count entries.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_x11_emulated(window: &Rect<i32>, x: i32, y: i32, values: *const u32, count: usize) -> Rect<i32> {
    geometry::emulated(*window, x, y, unsafe { slice(values, count) })
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_resizable(resize: &Resize) -> bool { resize.allowed() }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_drag(direction: u32, button: u8, pressed: u32, touch: bool, active: bool, gravity: &mut Gravity) -> Drag {
    let (action, edge) = geometry::drag(direction, button, pressed, touch, active);
    *gravity = edge;
    action
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_frameless(kind: i32, override_hint: bool) -> bool { x11::frameless(kind, override_hint) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_decoration(policy: i32, plugin: bool, fullscreen: bool, bare: bool, extents: bool, shadows: bool) -> Decoration {
    x11::decoration(policy, plugin, fullscreen, bare, extents, shadows)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_movable(kind: i32, special: bool, net: bool, motif: bool, fixed: bool, enabled: bool) -> bool {
    x11::movable(kind, special, net, motif, fixed, enabled)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_minimizable(kind: i32, special: bool, transient: bool, allowed: bool, shown_parent: bool, tab: bool) -> bool {
    x11::minimizable(kind, special, transient, allowed, shown_parent, tab)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_maximizable(kind: i32, resizable: bool, restore: i32, full: i32) -> bool { x11::maximizable(kind, resizable, restore, full) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_fullscreen(kind: i32, allowed: bool) -> bool { x11::fullscreen(kind, allowed) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_actions(movable: bool, resize: bool, minimize: bool, maximize: bool, full: bool, close: bool) -> u32 {
    x11::actions(movable, resize, minimize, maximize, full, close)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_start(mapped: bool, session: bool, minimized: bool, iconic: bool, kind: i32, transient: bool, net: bool) -> Start {
    manage::start(mapped, session, minimized, iconic, kind, transient, net)
}

/// # Safety
/// parents holds count entries.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_x11_home(parents: *const Parent, count: usize, modal: bool, desktop: bool, session: bool, all: bool, saved: bool) -> Home {
    manage::home(unsafe { slice(parents, count) }, modal, desktop, session, all, saved)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_icon(minimized: bool, parents: bool, shown: bool, saving: bool, visible_ancestor: bool) -> Icon {
    manage::icon(minimized, parents, shown, saving, visible_ancestor)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_show(mapped: bool, session: bool, active: bool, occupied: bool, stacked: bool, allowed: bool, saving: bool) -> Show {
    manage::show(mapped, session, active, occupied, stacked, allowed, saving)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_focus(mapped: bool, session: bool, special: bool, allow: bool, current: bool, wants: bool) -> Focus {
    manage::focus(mapped, session, special, allow, current, wants)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_visibility(minimized: bool, powered: bool, desktop: bool, locked: bool, activity: bool) -> Visibility {
    manage::visibility(minimized, powered, desktop, locked, activity)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_mapping(from: Mapping, to: Mapping) -> Change { event::change(from, to) }

/// Or -1.
#[unsafe(no_mangle)]
extern "C" fn facet_x11_window_place(kind: u8, shape: u8) -> i32 { event::window_place(kind, shape).map_or(-1, |place| place as i32) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_update(old: u32, time: u32, now: u32) -> u32 { time::update(old, time, now) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_startup(old: u32, time: u32, group: bool) -> u32 { time::startup(old, time, group) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_used(time: u32, group: u32) -> u32 { time::used(time, group) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_fallback(time: u32, now: u32) -> u32 { time::fallback(time, now) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_main_window(kind: i32) -> bool { time::main_window(kind) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_missing(session: bool, prevent: bool, other: bool, transient: bool, child: bool, group: bool, running: bool) -> Missing {
    time::missing(session, prevent, other, transient, child, group, running)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_requestor(time: u32, used: u32) -> u32 { time::requestor(time, used) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_focus_event(mode: u8, detail: u8, shown: bool, current: bool, serial: u32, last: u32, active: bool) -> FocusEvent {
    time::focus(mode, detail, shown, current, serial, last, active)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_compare(a: Application, b: Application, related: bool, across: bool, machine: bool, same_class: bool) -> Match {
    group::compare(a, b, related, across, machine, same_class)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_roles(group_dialog: bool, same_group: bool, same: bool, numbered: bool, relaxed: bool, active: bool) -> bool {
    group::roles(group_dialog, same_group, same, numbered, relaxed, active)
}

/// # Safety
/// chain holds count entries.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_x11_verify(window: u32, root: u32, hint: u32, set: bool, splash: bool, chain: *const u32, count: usize) -> Transient {
    group::verify(window, root, hint, set, splash, unsafe { slice(chain, count) })
}

/// # Safety
/// nodes holds count entries, links holds length entries.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_x11_has(nodes: *const Node, count: usize, links: *const Link, length: usize, parent: usize, child: usize) -> bool {
    group::has(unsafe { slice(nodes, count) }, unsafe { slice(links, length) }, parent, child)
}

/// # Safety
/// nodes holds count entries, links holds length entries for exclusive use.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_x11_prune(nodes: *const Node, count: usize, links: *mut Link, length: usize, members: usize) {
    group::prune(unsafe { slice(nodes, count) }, unsafe { slice_mut(links, length) }, members)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_changes(state: u32, mask: u32) -> Changes { request::changes(state, mask) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_maximize(state: u32) -> i32 { request::maximize(state) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_configure(mask: u32, interactive: bool, fullscreen: bool, splash: bool) -> Configure {
    request::configure(mask, interactive, fullscreen, splash)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_unmanaged(mask: u32, values: &mut [u32; 5]) -> u32 { request::unmanaged(mask, values) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_stack(detail: i32, sibling: bool, intersects: bool, window: isize, other: isize) -> Stack {
    request::stack(detail, sibling, intersects, window, other)
}

#[unsafe(no_mangle)]
extern "C" fn facet_x11_send(sync: &mut Sync, interactive: bool) -> i32 { sync.send(interactive) }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_ack(sync: &mut Sync) -> bool { sync.acknowledge() }

#[unsafe(no_mangle)]
extern "C" fn facet_x11_waiting(sync: &Sync) -> bool { sync.waiting() }
