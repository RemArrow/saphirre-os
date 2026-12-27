// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, room, slice};
use facet_card::modes::{self, Mode, Size};

#[unsafe(no_mangle)]
extern "C" fn facet_modes_same(one: &Mode, other: &Mode) -> bool { one.is_like(other) }

#[unsafe(no_mangle)]
extern "C" fn facet_modes_vblank(mode: &Mode) -> i64 { mode.vblank() }

/// Writes the numbers of the modes to offer and returns how many there are.
///
/// # Safety
/// `modes` must point to `len` modes, and `chosen` needs room for as many numbers, which only this function uses.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_modes_usable(modes: *const Mode, len: usize, chosen: *mut usize) -> usize {
    let (modes, chosen) = unsafe { (slice(modes, len), room(chosen, len)) };
    chosen.iter_mut().zip(modes::usable(modes)).map(|(place, number)| place.write(number)).count()
}

/// Writes what else to try and returns how many there are.
///
/// # Safety
/// `sizes` must point to `len` sizes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_modes_common(sizes: *const Size, len: usize, wanted: &mut [Out<Size>; 30]) -> usize {
    let common = modes::common(unsafe { slice(sizes, len) });
    wanted.iter_mut().zip(common).map(|(place, size)| place.write(size)).count()
}

/// # Safety
/// `sizes` must point to `len` sizes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_modes_has(sizes: *const Size, len: usize, size: &Size) -> bool { unsafe { slice(sizes, len) }.iter().any(|other| other.is_like(size)) }

#[unsafe(no_mangle)]
extern "C" fn facet_panel_subpixel(kernels: u32) -> u32 { modes::subpixel(kernels) }

#[unsafe(no_mangle)]
extern "C" fn facet_panel_orientation(panel: u32) -> u32 { modes::orientation(panel) }
