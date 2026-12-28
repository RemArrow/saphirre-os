// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{Out, slice};
use facet_gpu::memory::{self, Layout, Wish};

fn answer(layout: Option<Layout>, out: &mut Out<Layout>) -> bool { layout.map(|layout| out.write(layout)).is_some() }

#[unsafe(no_mangle)]
extern "C" fn facet_buffer_shared(format: u32, width: i32, height: i32, layout: &mut Out<Layout>) -> bool { answer(memory::shared(format, width, height), layout) }

#[unsafe(no_mangle)]
extern "C" fn facet_buffer_lent(format: u32, width: i32, height: i32, page: u32, layout: &mut Out<Layout>) -> bool {
    answer(memory::lent(format, width, height, page), layout)
}

#[unsafe(no_mangle)]
extern "C" fn facet_buffer_plain(format: u32, width: i32, height: i32, alignment: u64, layout: &mut Out<Layout>) -> bool {
    answer(memory::plain(format, width, height, alignment), layout)
}

/// # Safety
/// `modifiers` must point to `len` numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_buffer_wish(modifiers: *const u64, len: usize) -> Wish { memory::wish(unsafe { slice(modifiers, len) }) }
