// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{slice, slice_mut};
use facet_color::profile::{self, STEPS};
use facet_color::{Affine, Matrix};

type Columns = [f32; 16];

fn columns(matrix: Matrix) -> Columns { Affine::from(matrix).to_columns() }

/// # Safety
/// The tag must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_profile_adaptation(tag: *const u8, len: usize, out: &mut Columns) -> bool {
    profile::adaptation(unsafe { slice(tag, len) }).map(|matrix| *out = columns(matrix)).is_some()
}

#[repr(C)]
pub struct Table {
    matrix: Columns,
    size: [u8; 3],
    has_matrix: bool,
    has_size: bool,
}

/// # Safety
/// The tag must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_profile_table(tag: *const u8, len: usize, out: &mut Table) -> bool {
    let Some(table) = profile::table(unsafe { slice(tag, len) }) else { return false };
    let matrix = table.matrix.map(|(matrix, offset)| Affine { matrix, offset: offset.map(f64::from) }.to_columns());
    *out = Table { matrix: matrix.unwrap_or_default(), size: table.size.unwrap_or_default(), has_matrix: matrix.is_some(), has_size: table.size.is_some() };
    true
}

#[repr(C)]
pub struct Calibration {
    darkest: f64,
    brightest: f64,
    matrix: Columns,
    has_matrix: bool,
    curve_len: usize,
}

/// # Safety
/// The tag must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_profile_calibration(tag: *const u8, len: usize, out: &mut Calibration) -> bool {
    let Some(found) = profile::calibration(unsafe { slice(tag, len) }) else { return false };
    *out = Calibration {
        darkest: found.darkest.into(),
        brightest: found.brightest.into(),
        matrix: found.matrix.map(columns).unwrap_or_default(),
        has_matrix: found.matrix.is_some(),
        curve_len: found.curve_len(),
    };
    true
}

/// # Safety
/// The tag must be there, and `out` must have room for as many values as the curves have.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_profile_calibration_curve(tag: *const u8, len: usize, channel: u32, out: *mut f32) {
    let Some(found) = profile::calibration(unsafe { slice(tag, len) }) else { return };
    let out = unsafe { slice_mut(out, found.curve_len()) };
    for (out, value) in out.iter_mut().zip(found.curve(channel.min(2) as usize)) {
        *out = value;
    }
}

#[unsafe(no_mangle)]
extern "C" fn facet_profile_invert(curve: &[u16; 65536], out: &mut [u16; STEPS]) -> bool { profile::invert(curve).map(|inverted| *out = inverted).is_some() }
