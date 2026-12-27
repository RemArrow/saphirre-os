// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, slice, slice_mut};
use facet_gpu::format::{self, FORMATS, Format};
use facet_gpu::render::{self, Renderer};

/// Returns `len` if none is good enough.
///
/// # Safety
/// `all` must point to `len` renderers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_render_compatible(platform: bool, all: *const Renderer, len: usize) -> usize { render::compatible(platform, unsafe { slice(all, len) }).unwrap_or(len) }

/// Writes over the name, and returns how long it is now.
///
/// # Safety
/// `name` must point to `len` letters.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_render_pretty(name: *mut u8, len: usize) -> usize {
    let name = unsafe { slice_mut(name, len) };
    let pretty = render::pretty(&String::from_utf8_lossy(name));
    // It never gets longer, unless it wasn't UTF-8
    let len = pretty.len().min(name.len());
    name[..len].copy_from_slice(&pretty.as_bytes()[..len]);
    len
}

#[unsafe(no_mangle)]
extern "C" fn facet_known_formats(len: &mut Out<usize>) -> *const Format {
    len.write(FORMATS.len());
    FORMATS.as_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn facet_format_name(format: u32, out: &mut [Out<u8>; 40]) -> usize {
    let name = format::name(format);
    let len = name.len().min(out.len());
    out[..len].write_copy_of_slice(&name.as_bytes()[..len]);
    len
}
