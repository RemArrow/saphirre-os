// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, slice};
use crate::text::Utf16;
use facet_devices::kind::{self, GROUPS, Kinds, Traits};
use facet_devices::screen::{self, Ground};
use facet_devices::setting::{self, Form, Matrix, Setting, Setup, Wish};
use facet_geometry::Point;
use std::ffi::c_char;

#[unsafe(no_mangle)]
extern "C" fn facet_device_kinds(traits: &Traits) -> Kinds { traits.kinds() }

/// The number of the group, or -1.
#[unsafe(no_mangle)]
extern "C" fn facet_device_group(kinds: &Kinds, there: &[bool; GROUPS]) -> i32 { kinds.group(*there).map_or(-1, |group| group as i32) }

#[unsafe(no_mangle)]
extern "C" fn facet_device_press_counts(pressed: bool, held: u32) -> bool { kind::press_counts(pressed, held) }

#[unsafe(no_mangle)]
extern "C" fn facet_device_tool(number: u32) -> u32 { kind::tool(number) }

#[repr(C)]
pub struct Entry {
    name: *const c_char,
    form: Form,
    shared: Form,
    is_told_first: bool,
}

#[unsafe(no_mangle)]
extern "C" fn facet_setting_entry(setting: Setting) -> Entry {
    let entry = setting.entry();
    Entry { name: entry.name.as_ptr(), form: entry.form, shared: entry.shared, is_told_first: setting.is_told_first() }
}

#[unsafe(no_mangle)]
extern "C" fn facet_setup_tidy(setup: &mut Setup) { setup.tidy(); }

#[unsafe(no_mangle)]
extern "C" fn facet_setup_wish(setup: &Setup, setting: Setting, value: f64, wanted: bool) -> Wish { setup.wish(setting, value, wanted) }

#[unsafe(no_mangle)]
extern "C" fn facet_setup_keep(setup: &mut Setup, setting: Setting, value: f64) -> bool { setup.keep(setting, value) }

#[unsafe(no_mangle)]
extern "C" fn facet_device_turned(matrix: &Matrix, orientation: i32, to: &mut Out<[f32; 6]>) { to.write(setting::turned(matrix, orientation)); }

#[repr(C)]
pub struct Surface {
    uuid: Utf16,
    name: Utf16,
    touch: bool,
    size: [f64; 2],
}

#[repr(C)]
pub struct Screen {
    uuid: Utf16,
    name: Utf16,
    internal: bool,
    used: bool,
    size: [f64; 2],
}

/// The number of the screen, or -1.
///
/// # Safety
/// `screens` must point to `len` of them, and all the texts must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_device_screen(device: &Surface, screens: *const Screen, len: usize) -> isize {
    let (device, screens) = unsafe {
        let surface = screen::Surface { uuid: device.uuid.letters(), name: device.name.letters(), touch: device.touch, size: device.size.into() };
        let screen = |screen: &Screen| screen::Screen { uuid: screen.uuid.letters(), name: screen.name.letters(), internal: screen.internal, used: screen.used, size: screen.size.into() };
        (surface, slice(screens, len).iter().map(screen).collect::<Vec<_>>())
    };
    screen::choose(&device, &screens).map_or(-1, |screen| screen as isize)
}

#[unsafe(no_mangle)]
extern "C" fn facet_device_place(ground: &Ground, at: Point) -> Point { ground.place(at) }
