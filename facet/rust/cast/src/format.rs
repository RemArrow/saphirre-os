// SPDX-FileCopyrightText: 2018-2020 Red Hat Inc
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The kernel and PipeWire have different names for the same formats: the kernel's read from the highest bit to the lowest,
//! PipeWire's go through the bytes in memory.
use facet_gpu::format::*;

/// PipeWire's numbers.
pub const UNKNOWN: u32 = 0;
pub const RGBX: u32 = 7;
pub const BGRX: u32 = 8;
pub const RGBA: u32 = 11;
pub const BGRA: u32 = 12;
pub const RGB: u32 = 15;
pub const BGR: u32 = 16;

const PAIRS: [(u32, u32); 11] = [
    (ARGB8888, BGRA),
    (XRGB8888, BGRX),
    (RGBA8888, 14),
    (RGBX8888, 10),
    (ABGR8888, RGBA),
    (XBGR8888, RGBX),
    (BGRA8888, 13),
    (BGRX8888, 9),
    (NV12, 23),
    (RGB888, BGR),
    (BGR888, RGB),
];

/// PipeWire's name for one of the kernel's formats.
pub fn for_pipewire(kernel: u32) -> u32 { PAIRS.iter().find(|pair| pair.0 == kernel).map_or(UNKNOWN, |pair| pair.1) }

/// The kernel's name for one of PipeWire's formats, or 0.
pub fn for_kernel(pipewire: u32) -> u32 { PAIRS.iter().find(|pair| pair.1 == pipewire).map_or(0, |pair| pair.0) }

/// The same without transparency, which is offered along with it.
pub fn opaque(pipewire: u32) -> u32 {
    match pipewire {
        BGRA => BGRX,
        RGBA => RGBX,
        _ => UNKNOWN,
    }
}

pub fn bytes_per_pixel(pipewire: u32) -> i32 { if matches!(pipewire, RGB | BGR) { 3 } else { 4 } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        for (kernel, pipewire) in PAIRS {
            assert_eq!((for_pipewire(kernel), for_kernel(pipewire)), (pipewire, kernel));
        }
        assert_eq!((for_pipewire(0), for_pipewire(NV12 + 1), for_kernel(UNKNOWN), for_kernel(2)), (UNKNOWN, UNKNOWN, 0, 0));
    }

    #[test]
    fn without_transparency() {
        assert_eq!([BGRA, RGBA, BGRX, 13, 14].map(opaque), [BGRX, RGBX, UNKNOWN, UNKNOWN, UNKNOWN]);
        assert_eq!([BGRA, RGB, BGR, 23].map(bytes_per_pixel), [4, 3, 3, 4]);
    }
}
