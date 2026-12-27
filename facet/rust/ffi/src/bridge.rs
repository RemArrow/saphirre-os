// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, room, slice};
use facet_bridge::files::{self, Directory};
use facet_bridge::incoming::{Incoming, Next};
use facet_bridge::outgoing::{self, Outgoing};
use facet_bridge::proxy::{self, Answer, Close, Proxy};
use facet_bridge::selection::{self, News, Offer, Reply, Selection, Special};
use facet_bridge::steps::Steps;
use facet_bridge::visit::{self, Visit};
use facet_bridge::hearing;

type VisitSteps = Steps<visit::Step>;

#[unsafe(no_mangle)]
extern "C" fn facet_outgoing_read(it: &mut Outgoing, got: isize, filled: usize) -> Steps<outgoing::Step> { it.read(got, filled) }

#[unsafe(no_mangle)]
extern "C" fn facet_outgoing_taken(it: &mut Outgoing, reading: bool, waiting: bool) -> Steps<outgoing::Step> { it.taken(reading, waiting) }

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

#[unsafe(no_mangle)]
extern "C" fn facet_visit_moved(it: &mut Visit, x: i32, y: i32) -> bool { it.moved([x, y]) }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_answered(it: &mut Visit, accepts: bool, wish: u32) -> VisitSteps { it.answered(accepts, wish) }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_done(it: &mut Visit) -> VisitSteps { it.done() }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_leave(it: &mut Visit) -> VisitSteps { it.leave() }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_drop(it: &mut Visit) -> VisitSteps { it.drop() }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_greeting(version: u32, types: usize) -> u32 { visit::greeting(version, types) }

#[unsafe(no_mangle)]
extern "C" fn facet_visit_packed(x: i16, y: i16) -> u32 { visit::packed(x, y) }

#[unsafe(no_mangle)]
extern "C" fn facet_proxy_enter(it: &mut Proxy, source: u32, second: u32) -> bool { it.enter(source, second) }

#[unsafe(no_mangle)]
extern "C" fn facet_proxy_moved(it: &mut Proxy, source: u32, there: bool, wish: u32, atom: u32, copy: u32) -> bool {
    it.moved(source, there, wish, atom, copy)
}

#[unsafe(no_mangle)]
extern "C" fn facet_proxy_finish(it: &mut Proxy, source: u32, dropped: bool) { it.finish(source, dropped); }

#[unsafe(no_mangle)]
extern "C" fn facet_proxy_status(it: &Proxy, chosen: u32) -> Answer { it.status(chosen) }

#[unsafe(no_mangle)]
extern "C" fn facet_proxy_end(it: &Proxy, chosen: u32) -> Answer { it.end(chosen) }

#[unsafe(no_mangle)]
extern "C" fn facet_drag_close(visit: Option<&Proxy>, cancelled: bool, received: bool) -> Close { proxy::close(visit, cancelled, received) }

#[unsafe(no_mangle)]
extern "C" fn facet_selection_owned(it: &mut Selection, owner: u32, since: u32) -> News { it.owned(owner, since) }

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
extern "C" fn facet_xwayland_may_hear(mode: u32, key: u32, modifiers: u32) -> bool { hearing::may_hear(mode, key, modifiers) }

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
