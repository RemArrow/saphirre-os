// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use crate::words::Choice;
use crate::{Out, room, slice};
use facet_pages::decoration;
use std::ffi::c_char;

/// Says if there is one with this number.
#[unsafe(no_mangle)]
extern "C" fn facet_decorationpage_button(number: usize, to: &mut Out<Choice>) -> bool { Choice::give(&decoration::BUTTONS, number, to) }

#[unsafe(no_mangle)]
extern "C" fn facet_decorationpage_width(number: usize, to: &mut Out<Choice>) -> bool { Choice::give(&decoration::WIDTHS, number, to) }

#[unsafe(no_mangle)]
extern "C" fn facet_decorationpage_width_name(width: i32) -> *const c_char { decoration::width_name(width).as_ptr() }

/// Returns how many letters there are.
///
/// # Safety
/// `kinds` must point to `len` of them, and `to` needs room for that many and all of the letters.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_decorationpage_written(kinds: *const i32, len: usize, before: Utf16, to: *mut u16) -> usize {
    let text = decoration::written(unsafe { slice(kinds, len) }, unsafe { before.letters() });
    unsafe { room(to, text.len()) }.write_copy_of_slice(&text);
    text.len()
}
