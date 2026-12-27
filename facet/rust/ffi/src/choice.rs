// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_gpu::choice::{self, Card};
use std::ffi::c_void;

/// # Safety
/// `cards` must point to `count` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_cards_best(cards: *const Card, count: usize) -> usize { choice::best(unsafe { slice(cards, count) }) }

/// # Safety
/// `text` must point to `len` letters, and `found` has to take `context`.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_paths_split(text: *const u8, len: usize, context: *mut c_void, found: unsafe extern "C" fn(*mut c_void, *const u8, usize)) {
    choice::paths(unsafe { slice(text, len) }, |path| unsafe { found(context, path.as_ptr(), path.len()) });
}
