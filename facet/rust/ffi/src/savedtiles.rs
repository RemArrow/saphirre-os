// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_tiles::Rect;
use facet_tiles::saved::{self, Saved};
use std::ffi::c_void;

/// Hands over all tiles in the text at once, unless it's broken.
///
/// # Safety
/// `text` must point to `len` bytes, and `take` must take `context`.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_saved_read(text: *const u8, len: usize, context: *mut c_void, take: extern "C" fn(*mut c_void, *const Saved, usize)) -> bool {
    saved::read(unsafe { slice(text, len) }).map(|list| take(context, list.as_ptr(), list.len())).is_some()
}

/// # Safety
/// `list` must point to `len` tiles, and `take` must take `context`.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_saved_write(list: *const Saved, len: usize, context: *mut c_void, take: extern "C" fn(*mut c_void, *const u8, usize)) {
    let text = saved::write(unsafe { slice(list, len) });
    take(context, text.as_ptr(), text.len());
}

#[unsafe(no_mangle)]
extern "C" fn facet_saved_place(tile: &Saved, direction: i32, free: &Rect, place: &mut Rect) -> bool {
    tile.place(direction, *free).map(|found| *place = found).is_some()
}

#[unsafe(no_mangle)]
extern "C" fn facet_saved_left_over(free: &Rect, direction: i32, tile: &Rect) -> Rect { saved::left_over(*free, direction, *tile) }
