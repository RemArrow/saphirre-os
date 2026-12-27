// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use crate::{room, slice};
use facet_displays::desk::{self, Name, Plugged};
use facet_geometry::Rect;

#[repr(C)]
pub struct RawPlugged {
    uuid: Utf16,
    source: Utf16,
    maker: Utf16,
    model: Utf16,
    serial: Utf16,
    enabled: bool,
    special: bool,
    internal: bool,
}

/// # Safety
/// `displays` must point to `len` displays, and their texts must be there.
unsafe fn plugged<'a>(displays: *const RawPlugged, len: usize) -> Vec<Plugged<'a>> {
    let text = |text: &Utf16| unsafe { text.letters() };
    let one = |d: &RawPlugged| Plugged {
        uuid: text(&d.uuid), source: text(&d.source), maker: text(&d.maker), model: text(&d.model), serial: text(&d.serial),
        enabled: d.enabled, special: d.special, internal: d.internal,
    };
    unsafe { slice(displays, len) }.iter().map(one).collect()
}

/// Writes the numbers of the displays with windows of their own to `found`, and returns how many there are.
///
/// # Safety
/// As for [`plugged`], and `found` needs room for `len` numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desk_with_windows(displays: *const RawPlugged, len: usize, found: *mut usize) -> usize {
    let (displays, found) = unsafe { (plugged(displays, len), room(found, len)) };
    desk::with_windows(&displays).zip(found).map(|(i, place)| place.write(i)).count()
}

/// # Safety
/// As for [`plugged`], and `names` needs room for `len` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desk_names(displays: *const RawPlugged, names: *mut Name, len: usize) {
    let displays = unsafe { plugged(displays, len) };
    for (i, name) in unsafe { room(names, len) }.iter_mut().enumerate() {
        name.write(desk::name(&displays, i));
    }
}

/// The number of the closest screen, or -1 if there is none.
///
/// # Safety
/// `screens` must point to `len` rectangles.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desk_screen_at(screens: *const Rect<i32>, len: usize, x: f64, y: f64) -> isize {
    desk::screen_at(unsafe { slice(screens, len) }, x, y).map_or(-1, |i| i as isize)
}
