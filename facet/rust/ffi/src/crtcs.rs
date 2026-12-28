// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{slice, slice_mut};
use facet_card::crtcs::{self, Answer, Connector, Crtc, Driver, Rules};
use facet_card::planes::{self, Plane, Role, Screen};
use std::ffi::c_void;

#[repr(C)]
pub struct RawDriver {
    context: *mut c_void,
    now: extern "C" fn() -> i64,
    test: extern "C" fn(*mut c_void, *const i32, bool) -> i32,
}

struct Shell<'a>(&'a RawDriver);

impl Driver for Shell<'_> {
    fn now(&mut self) -> i64 { (self.0.now)() }
    fn test(&mut self, chosen: &[i32], saving: bool) -> i32 { (self.0.test)(self.0.context, chosen.as_ptr(), saving) }
}

/// # Safety
/// `connectors` and `crtcs` must point to that many of them, and `chosen` needs room for one number for each connector.
/// Only this function may use it until it is done.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_crtcs_assign(
    connectors: *const Connector, connectors_len: usize, crtcs: *const Crtc, crtcs_len: usize, rules: &Rules, driver: &RawDriver, chosen: *mut i32,
) -> Answer {
    let (connectors, crtcs) = unsafe { (slice(connectors, connectors_len), slice(crtcs, crtcs_len)) };
    crtcs::assign(connectors, crtcs, rules, unsafe { slice_mut(chosen, connectors_len) }, &mut Shell(driver))
}

#[unsafe(no_mangle)]
extern "C" fn facet_plane_role(kind: u32, only_pointer: bool) -> Role { planes::role(kind, only_pointer) }

#[unsafe(no_mangle)]
extern "C" fn facet_plane_usual_height(kind: u32) -> i32 { planes::usual_height(kind) }

/// The number of the primary plane for a CRTC, or -1.
///
/// # Safety
/// `planes` must point to `len` planes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_planes_primary(planes: *const Plane, len: usize, id: u32, index: u32) -> isize {
    planes::primary(unsafe { slice(planes, len) }, id, index).map_or(-1, |number| number as isize)
}

/// Calls `add` with the numbers of a screen and of a plane for it. A screen is the index of its CRTC, -1 if it has none, or
/// anything below that if it is off.
///
/// # Safety
/// `planes` and `screens` must point to that many of them, and `add` must take the context.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_planes_share(
    planes: *const Plane, planes_len: usize, screens: *const i32, screens_len: usize, context: *mut c_void, add: extern "C" fn(*mut c_void, usize, usize),
) {
    let screens: Vec<_> = unsafe { slice(screens, screens_len) }.iter().map(|index| if *index < -1 { Screen::Off } else { u32::try_from(*index).map_or(Screen::Waiting, Screen::On) }).collect();
    for (screen, planes) in planes::share(unsafe { slice(planes, planes_len) }, &screens).iter().enumerate() {
        planes.iter().for_each(|plane| add(context, screen, *plane));
    }
}
