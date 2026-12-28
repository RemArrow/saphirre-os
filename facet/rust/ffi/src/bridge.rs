// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use crate::{Out, room, slice};
use facet_bridge::files::{self, Directory};
use facet_bridge::hearing::Hearing;
use facet_bridge::incoming::{Incoming, Next};
use facet_bridge::names::{DragNames, TypeNames};
use facet_bridge::outgoing::{self, Outgoing};
use facet_bridge::proxy::{self, Close, Heard, Proxy};
use facet_bridge::selection::{self, News, Offer, Reply, Selection, Special};
use facet_bridge::steps::Steps;
use facet_bridge::visit::{self, Visit};
use std::ffi::{CStr, c_char};
use std::ptr;

type VisitSteps = Steps<visit::Step>;

/// The names of an atom's types, or null.
#[repr(C)]
struct Types {
    all: [*const c_char; 2],
    /// The atom's own name is the type.
    own: bool,
}

#[unsafe(no_mangle)]
extern "C" fn facet_types_of(names: &TypeNames, atom: u32) -> Types {
    let types = names.types(atom);
    let name = |i| types.and_then(|types| types.get(i)).map_or(ptr::null(), |name: &&CStr| name.as_ptr());
    Types { all: [name(0), name(1)], own: types.is_none() }
}

/// Answers whether there is an atom. Otherwise, the one with the name of the type is wanted.
///
/// # Safety
/// `kind` must still be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_type_atom(names: &TypeNames, kind: Utf16, atom: &mut Out<u32>) -> bool {
    names.atom(unsafe { kind.letters() }).map(|known| atom.write(known)).is_some()
}

#[unsafe(no_mangle)]
extern "C" fn facet_outgoing_new() -> Box<Outgoing> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_outgoing_free(_it: Option<Box<Outgoing>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_outgoing_space(it: &mut Outgoing, size: &mut Out<usize>) -> *mut u8 {
    let space = it.space();
    size.write(space.len());
    space.as_mut_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn facet_outgoing_read(it: &mut Outgoing, got: isize) -> Steps<outgoing::Step> { it.read(got) }

#[unsafe(no_mangle)]
extern "C" fn facet_outgoing_taken(it: &mut Outgoing) -> Steps<outgoing::Step> { it.taken() }

#[unsafe(no_mangle)]
extern "C" fn facet_outgoing_oldest(it: &mut Outgoing, size: &mut Out<u32>) -> *const u8 {
    let chunk = it.oldest();
    size.write(chunk.len() as u32);
    chunk.as_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn facet_incoming_answer(it: &mut Incoming, has: bool, targets: bool) -> Next { it.answer(has, targets) }

#[unsafe(no_mangle)]
extern "C" fn facet_incoming_changed(it: &Incoming) -> Next { it.changed() }

#[unsafe(no_mangle)]
extern "C" fn facet_incoming_arrived(it: &mut Incoming, length: usize, parts: bool, first: bool) -> Next { it.arrived(length, parts, first) }

#[unsafe(no_mangle)]
extern "C" fn facet_incoming_wrote(it: &mut Incoming, length: isize) -> Next { it.wrote(length) }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_meet(it: &mut Visit, has: bool, version: u32) -> bool { it.meet(has.then_some(version)) }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_offer(it: &mut Visit, supported: u32) -> VisitSteps { it.offer(supported) }

/// # Safety
/// `types` must point to `count` atoms.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_visit_enter(it: &mut Visit, names: &DragNames, types: *const u32, count: usize) -> VisitSteps {
    [it.enter(unsafe { slice(types, count) }, names)].into()
}

#[unsafe(no_mangle)]
extern "C" fn facet_visit_moved(it: &mut Visit, names: &DragNames, x: i16, y: i16) -> VisitSteps { it.moved([x, y], names) }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_answered(it: &mut Visit, names: &DragNames, accepts: bool, wish: u32) -> VisitSteps { it.answered(accepts, wish, names) }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_done(it: &mut Visit) -> VisitSteps { it.done() }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_gone(it: &mut Visit) -> VisitSteps { it.gone() }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_leave(it: &mut Visit, names: &DragNames) -> VisitSteps { it.leave(names) }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_drop(it: &mut Visit, names: &DragNames) -> VisitSteps { it.drop(names) }

#[unsafe(no_mangle)]
extern "C" fn facet_proxy_hear(it: &mut Proxy, names: &DragNames, kind: u32, numbers: &[u32; 5], there: bool) -> Heard { it.hear(kind, numbers, there, names) }

#[unsafe(no_mangle)]
extern "C" fn facet_proxy_status(it: &Proxy, chosen: u32, to: &mut Out<[u32; 4]>) { to.write(it.status(chosen)); }

#[unsafe(no_mangle)]
extern "C" fn facet_proxy_end(it: &Proxy, chosen: u32, to: &mut Out<[u32; 4]>) { to.write(it.end(chosen)); }

#[unsafe(no_mangle)]
extern "C" fn facet_drag_close(visit: Option<&Proxy>, cancelled: bool, received: bool, gone: bool) -> Close { proxy::close(visit, cancelled, received, gone) }

#[unsafe(no_mangle)]
extern "C" fn facet_selection_owned(it: &mut Selection, owner: u32, since: u32) -> News { it.owned(owner, since) }

/// Answers whether somebody else has to own it, and writes who, and from when on.
#[unsafe(no_mangle)]
extern "C" fn facet_selection_give(it: &mut Selection, any: bool, owner: &mut Out<u32>, time: &mut Out<u32>) -> bool {
    it.give(any).map(|(to, when)| (owner.write(to), time.write(when))).is_some()
}

#[unsafe(no_mangle)]
extern "C" fn facet_selection_ask(it: &mut Selection) { it.ask(); }

#[unsafe(no_mangle)]
extern "C" fn facet_selection_is_answer(it: &Selection, time: u32) -> bool { it.is_answer(time) }

#[unsafe(no_mangle)]
extern "C" fn facet_selection_is_no_type(special: &Special, atom: u32) -> bool { special.is_no_type(atom) }

#[unsafe(no_mangle)]
extern "C" fn facet_selection_reply(target: u32, special: &Special, x_active: bool, has_source: bool) -> Reply {
    selection::reply(target, special, x_active, has_source)
}

#[unsafe(no_mangle)]
extern "C" fn facet_selection_offer(any: bool, ours: bool, x_active: bool, new: bool) -> Offer { selection::offer(any, ours, x_active, new) }

#[unsafe(no_mangle)]
extern "C" fn facet_hearing_new() -> Box<Hearing> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_hearing_free(_it: Option<Box<Hearing>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_hearing_choose(it: &mut Hearing, mode: u32, mouse: bool) { it.choose(mode, mouse); }

#[unsafe(no_mangle)]
extern "C" fn facet_hearing_key(it: &mut Hearing, down: bool, code: u32, key: u32, modifiers: u32, anyway: bool) -> bool {
    it.key(down, code, key, modifiers, anyway)
}

#[unsafe(no_mangle)]
extern "C" fn facet_hearing_modifiers(it: &mut Hearing, now: &[u32; 4]) -> bool { it.modifiers(*now) }

#[unsafe(no_mangle)]
extern "C" fn facet_hearing_button(it: &Hearing, button: u32) -> bool { it.button(button) }

/// Says the keys that have to go up, one after the other.
#[unsafe(no_mangle)]
extern "C" fn facet_hearing_stop(it: &mut Hearing, up: extern "C" fn(u32)) { it.stop().into_iter().for_each(|code| up(code)); }

#[unsafe(no_mangle)]
extern "C" fn facet_xwayland_starts_again(restart: bool, crashes: &mut i32, most: i32) -> bool { files::starts_again(restart, crashes, most) }

#[unsafe(no_mangle)]
extern "C" fn facet_xwayland_lock_text(process: i64, to: &mut Out<[u8; 11]>) { to.write(files::lock_text(process)); }

#[unsafe(no_mangle)]
extern "C" fn facet_xwayland_directory(mode: u32, owner: u32, us: u32) -> Directory { files::directory(mode, owner, us) }

/// Answers how many bytes there are, and writes them if there is space for them.
///
/// # Safety
/// `displays` and `host` must point to as many values as said, and `to` to `space` bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_xwayland_authority(displays: *const i32, count: usize, host: *const u8, length: usize, secret: &[u8; 16], to: *mut u8, space: usize) -> usize {
    let bytes = unsafe { files::authority(slice(displays, count), slice(host, length), secret) };
    if bytes.len() <= space {
        unsafe { room(to, bytes.len()) }.write_copy_of_slice(&bytes);
    }
    bytes.len()
}
