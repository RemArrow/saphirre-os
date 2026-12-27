// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_placement::toward::{Direction, Middle, toward};

/// A size as in `QSize`.
#[repr(C)]
pub struct Size {
    width: i32,
    height: i32,
}

/// The number of the window to switch to, or -1 if there is none.
///
/// # Safety
/// `windows` must point to `len` places.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_window_toward(windows: *const Middle, len: usize, from: Middle, desk: Size, direction: Direction) -> isize {
    toward(unsafe { slice(windows, len) }, from, (desk.width, desk.height), direction).map_or(-1, |i| i as isize)
}
