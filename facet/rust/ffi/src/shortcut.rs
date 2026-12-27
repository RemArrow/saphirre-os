// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use std::ffi::c_void;

/// Calls `add` with `keys` and each shortcut that `text` offers.
///
/// # Safety
/// `text` must be there, and `add` must take `keys`.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_shortcuts(text: Utf16, keys: *mut c_void, add: extern "C" fn(*mut c_void, *const u16, usize)) {
    for one in facet_policy::shortcut::offered(unsafe { text.letters() }) {
        add(keys, one.as_ptr(), one.len());
    }
}
