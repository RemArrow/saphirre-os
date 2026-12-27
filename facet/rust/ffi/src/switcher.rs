// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{slice, slice_mut};
use facet_policy::switcher::{self, Answer, Press, Rules, Turn, Window};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Keys {
    data: *const u32,
    len: usize,
}

/// Writes the windows to list to `found`, and returns how many there are.
///
/// # Safety
/// `windows` must point to `len` windows, and `found` needs room for one more. `same` must take their numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_switcher_list(windows: *const Window, len: usize, rules: &Rules, same: extern "C" fn(usize, usize) -> bool, found: *mut usize) -> usize {
    let list = switcher::list(unsafe { slice(windows, len) }, rules, |a, b| same(a, b));
    unsafe { slice_mut(found, list.len()) }.copy_from_slice(&list);
    list.len()
}

#[unsafe(no_mangle)]
extern "C" fn facet_switcher_step(row: i32, count: i32, forward: bool) -> i32 { switcher::step(row, count, forward) }

/// The number of the next window that is ready, or -1.
///
/// # Safety
/// `windows` must point to `len` windows, and `from` must be one of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_switcher_beside(windows: *const Turn, len: usize, from: usize, forward: bool) -> isize {
    switcher::beside(unsafe { slice(windows, len) }, from, forward).map_or(-1, |i| i as isize)
}

/// # Safety
/// `shortcuts` must point to `len` lists of keys.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_switcher_press(press: &Press, shortcuts: *const Keys, len: usize) -> Answer {
    let shortcuts: Vec<_> = unsafe { slice(shortcuts, len) }.iter().map(|keys| unsafe { slice(keys.data, keys.len) }).collect();
    switcher::press(press, &shortcuts)
}

#[unsafe(no_mangle)]
extern "C" fn facet_switcher_wheel(rest: &mut i32, x: i32, y: i32) -> i32 { switcher::wheel(rest, x, y) }
