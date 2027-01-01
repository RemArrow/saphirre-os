// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use crate::words::{Words, or_null};
use crate::{Out, room, slice};
use facet_pages::edges::{self, COUNT};
use std::ffi::c_char;

#[repr(C)]
pub struct Task {
    name: Words,
    of: *const c_char,
    setting: *const c_char,
    effect: *const c_char,
    click: bool,
}

/// Says if there is one with this number.
#[unsafe(no_mangle)]
extern "C" fn facet_edgespage_task(number: usize, to: &mut Out<Task>) -> bool {
    let Some(task) = edges::TASKS.get(number) else { return false };
    to.write(Task { name: task.name.into(), of: or_null(task.of), setting: or_null(task.setting), effect: or_null(task.effect), click: task.click });
    true
}

/// Null if there is no such edge.
#[unsafe(no_mangle)]
extern "C" fn facet_edgespage_name(edge: usize) -> *const c_char { or_null(edges::NAMES.get(edge).copied()) }

/// # Safety
/// `list` must point to `len` numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_edgespage_give(edges: &mut [i32; COUNT], to: i32, list: *const i32, len: usize) { edges::give(edges, to, unsafe { slice(list, len) }) }

/// Returns how many there are.
///
/// # Safety
/// `before` must point to `len` numbers, and `to` needs room for that many and all edges.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_edgespage_list(edges: &[i32; COUNT], had: &[i32; COUNT], of: i32, before: *const i32, len: usize, to: *mut i32) -> usize {
    let list = edges::list(edges, had, of, unsafe { slice(before, len) });
    unsafe { room(to, list.len()) }.write_copy_of_slice(&list);
    list.len()
}

/// # Safety
/// See [`Utf16::letters`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_edgespage_written(task: i32, had: i32, before: Utf16) -> *const c_char { or_null(edges::written(task, had, unsafe { before.letters() })) }
