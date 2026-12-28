// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, slice};
use facet_gpu::import::{self, Buffer, MOST_ATTRIBUTES, Offered, Readable};
use std::ffi::c_void;

#[unsafe(no_mangle)]
extern "C" fn facet_import_attributes(buffer: &Buffer, colors: i32, is_narrow: bool, all: &mut [Out<i32>; MOST_ATTRIBUTES]) {
    for (place, number) in all.iter_mut().zip(import::attributes(buffer, colors, is_narrow)) {
        place.write(number);
    }
}

type TakeModifiers = extern "C" fn(*mut c_void, *const u64, usize);

/// Gives both lists to `take`, first the one with everything.
///
/// # Safety
/// There must be `len` modifiers and `len` answers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_import_arrangements(modifiers: *const u64, is_external: *const u32, len: usize, context: *mut c_void, take: TakeModifiers) {
    let (all, usual) = import::arrangements(unsafe { slice(modifiers, len) }, unsafe { slice(is_external, len) });
    take(context, all.as_ptr(), all.len());
    take(context, usual.as_ptr(), usual.len());
}

#[repr(C)]
pub struct RawReadable {
    modifiers: *const u64,
    count: usize,
    format: u32,
    is_linear_external: bool,
}

#[unsafe(no_mangle)]
extern "C" fn facet_import_offered_new() -> Box<Offered> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_import_offered_free(_: Option<Box<Offered>>) {}

/// # Safety
/// There must be `len` formats, each with its modifiers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_import_offers(all: *const RawReadable, len: usize, offered: &mut Offered, context: *mut c_void,
                                         offer: extern "C" fn(*mut c_void, usize, u32, *const u64, usize)) {
    let readable = |raw: &RawReadable| Readable { format: raw.format, modifiers: unsafe { slice(raw.modifiers, raw.count) }, is_linear_external: raw.is_linear_external };
    let all: Vec<_> = unsafe { slice(all, len) }.iter().map(readable).collect();
    import::offers(&all, offered, |group, format, modifiers| offer(context, group, format, modifiers.as_ptr(), modifiers.len()));
}
