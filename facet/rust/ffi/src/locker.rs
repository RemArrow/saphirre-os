// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_locker::{Event, Locker, Plan, Settings};
use std::ffi::{CStr, c_char};

#[unsafe(no_mangle)]
extern "C" fn facet_locker_new(seed: u32) -> Box<Locker> { Box::new(Locker::new(seed)) }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_free(_: Box<Locker>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_locker_configure(l: &mut Locker, settings: Settings) { l.configure(settings); }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_event(l: &mut Locker, event: Event, now: u64, installed: bool) -> Plan { l.event(event, now, installed) }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_exit(code: i32, normal: bool) -> Event { facet_locker::exited(code, normal) }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_active(l: &Locker) -> bool { l.active() }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_time(l: &Locker, now: u64) -> u32 { l.active_time(now) }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_acquiring(l: &Locker) -> u64 { l.acquiring() }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_outputs(l: &mut Locker, now: u64, on: *const usize, count: usize) {
    // The list is borrowed from the caller until return.
    l.outputs(now, if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(on, count) } });
}

#[unsafe(no_mangle)]
extern "C" fn facet_locker_presented(l: &mut Locker, generation: u64, output: usize) { l.presented(generation, output); }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_delay(l: &Locker) -> bool { l.delay_sleep() }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_timer(l: &Locker, now: u64) -> i32 { l.timer(now) }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_idle(l: &Locker) -> i32 { l.idle() }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_power(l: &mut Locker, inhibited: bool) { l.power(inhibited); }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_inhibit(l: &mut Locker, client: *const c_char) -> u32 {
    l.inhibit(&unsafe { CStr::from_ptr(client) }.to_string_lossy())
}

#[unsafe(no_mangle)]
extern "C" fn facet_locker_release(l: &mut Locker, cookie: u32) -> bool { l.release(cookie) }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_vanished(l: &mut Locker, client: *const c_char, cookies: *mut u32, capacity: usize) -> usize {
    let removed = l.vanished(&unsafe { CStr::from_ptr(client) }.to_string_lossy());
    let count = removed.len().min(capacity);
    // At most one cookie per outstanding request.
    if count > 0 { unsafe { std::ptr::copy_nonoverlapping(removed.as_ptr(), cookies, count) }; }
    count
}

#[unsafe(no_mangle)]
extern "C" fn facet_locker_allowed(component: *const c_char, name: *const c_char) -> bool {
    let path = unsafe { CStr::from_ptr(component) }.to_string_lossy();
    let name = (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) }.to_string_lossy());
    facet_locker::allowed(&path, name.as_deref())
}

#[unsafe(no_mangle)]
extern "C" fn facet_locker_shortcut(key: i32, modifiers: i32, shift: i32, allow_shift: bool) -> i32 {
    facet_locker::shortcut(key, modifiers, shift, allow_shift)
}

#[unsafe(no_mangle)]
extern "C" fn facet_locker_count(l: &Locker) -> usize { l.count() }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_power_reply(l: &mut Locker, cookie: u32, power: u32) -> bool { l.power_reply(cookie, power) }

#[unsafe(no_mangle)]
extern "C" fn facet_locker_take_power(l: &mut Locker, cookie: u32) -> i64 { l.take_power(cookie).map_or(-1, i64::from) }
