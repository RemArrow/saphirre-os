// SPDX-FileCopyrightText: 2023-2026 Xaver Hugl <xaver.hugl@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Buffers that programs or other graphics cards made: what EGL can read, how to tell it about one, and what programs get to
//! know about it.
use crate::copy::{IMPLICIT, LINEAR};
use crate::format::FORMATS;
use std::collections::HashMap;

/// A part of a buffer. Some formats keep brightness and colour apart.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Plane {
    pub file: i32,
    pub offset: u32,
    pub pitch: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Buffer {
    pub modifier: u64,
    pub width: i32,
    pub height: i32,
    pub format: u32,
    /// Only the first few of them are there, but always one.
    pub plane_count: i32,
    pub planes: [Plane; 4],
}

// EGL's numbers
const NONE: i32 = 0x3038;
const HEIGHT: i32 = 0x3056;
const WIDTH: i32 = 0x3057;
const FORMAT: i32 = 0x3271;
/// Of the file. The offset and the pitch come after it.
const PLANES: [i32; 4] = [0x3272, 0x3275, 0x3278, 0x3440];
/// The lower half of it. The upper half comes after it.
const MODIFIERS: [i32; 4] = [0x3443, 0x3445, 0x3447, 0x3449];
const COLORS: i32 = 0x327b;
const RANGE: i32 = 0x327c;
const FULL_RANGE: i32 = 0x3282;
const NARROW_RANGE: i32 = 0x3283;

/// The most that [`attributes`] can return.
pub const MOST_ATTRIBUTES: usize = 6 + 4 * 10 + 4 + 1;

/// Tells EGL about a buffer: names, each with a value after it, and an end. `colors` is how brightness and colour become red,
/// green and blue, as KWin's YUVMatrixCoefficients: 0 if they already are, or BT.601, BT.709 and BT.2020.
pub fn attributes(buffer: &Buffer, colors: i32, is_narrow: bool) -> Vec<i32> {
    let mut all = Vec::with_capacity(MOST_ATTRIBUTES);
    all.extend([WIDTH, buffer.width, HEIGHT, buffer.height, FORMAT, buffer.format as i32]);
    let count = buffer.plane_count.clamp(1, 4) as usize;
    for ((plane, name), modifier) in buffer.planes[..count].iter().zip(PLANES).zip(MODIFIERS) {
        all.extend([name, plane.file, name + 1, plane.offset as i32, name + 2, plane.pitch as i32]);
        if buffer.modifier != IMPLICIT {
            all.extend([modifier, buffer.modifier as i32, modifier + 1, (buffer.modifier >> 32) as i32]);
        }
    }
    if (1..=3).contains(&colors) {
        all.extend([COLORS, 0x327e + colors]);
    }
    if is_narrow {
        // EGL can't do that with red, green and blue.
        all.extend([RANGE, NARROW_RANGE]);
    } else if colors != 0 {
        all.extend([RANGE, FULL_RANGE]);
    }
    all.push(NONE);
    all
}

/// How the pixels of one format can be arranged: all that EGL can read, and those that OpenGL can also draw to and read as
/// usual. `is_external` says for each one from the driver that OpenGL needs special programs to read it.
pub fn arrangements(modifiers: &[u64], is_external: &[u32]) -> (Vec<u64>, Vec<u64>) {
    let (mut all, mut usual) = (modifiers.to_vec(), modifiers.to_vec());
    for (modifier, _) in modifiers.iter().zip(is_external).rev().filter(|(_, is_external)| **is_external != 0) {
        remove(&mut usual, *modifier);
    }
    // A buffer whose arrangement is the driver's secret can always be read, but maybe only with special programs.
    if !all.contains(&IMPLICIT) {
        all.push(IMPLICIT);
        if !usual.is_empty() {
            usual.push(IMPLICIT);
        }
    }
    (all, usual)
}

fn remove(modifiers: &mut Vec<u64>, modifier: u64) {
    if let Some(at) = modifiers.iter().position(|other| *other == modifier) {
        modifiers.remove(at);
    }
}

/// For each format, how its pixels can be arranged.
pub type Offered = HashMap<u32, Vec<u64>>;

/// One format that a graphics card can read. No other one has the same number.
#[derive(Clone, Copy, Debug)]
pub struct Readable<'a> {
    pub format: u32,
    pub modifiers: &'a [u64],
    /// OpenGL needs special programs to read it if its pixels are row by row.
    pub is_linear_external: bool,
}

/// Which formats programs should use, for one graphics card. The first ones are best: those with 10 bits for each colour, then
/// those with 8, then all others. Calls `offer` with the number of the group.
///
/// `offered` is what programs already know about this card. Nothing has to be said twice.
pub fn offers(all: &[Readable], offered: &mut Offered, mut offer: impl FnMut(usize, u32, &[u64])) {
    let formats: Vec<_> = all.iter().map(|readable| FORMATS.iter().find(|format| format.code == readable.format)).collect();
    for (group, bits) in [Some(10), Some(8), None].into_iter().enumerate() {
        for (readable, format) in all.iter().zip(&formats) {
            if bits.is_some() && format.map(|format| format.color_bits) != bits {
                continue;
            }
            let mut modifiers = readable.modifiers.to_vec();
            // Xwayland draws to everything that we can read, and that goes wrong with Nvidia's driver.
            if readable.is_linear_external && format.is_some_and(|format| !format.yuv) {
                remove(&mut modifiers, LINEAR);
            }
            let known = offered.entry(readable.format).or_default();
            known.iter().for_each(|modifier| remove(&mut modifiers, *modifier));
            if !modifiers.is_empty() {
                offer(group, readable.format, &modifiers);
                known.extend(modifiers);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{ARGB8888, NV12};

    const DEEP: u32 = u32::from_le_bytes(*b"AR30");

    #[test]
    fn telling_egl() {
        let plane = |file| Plane { file, offset: 5, pitch: 6 };
        let buffer = Buffer { modifier: IMPLICIT, width: 1, height: 2, format: ARGB8888, plane_count: 0, planes: [plane(3), plane(4), plane(5), plane(6)] };
        let start = [WIDTH, 1, HEIGHT, 2, FORMAT, ARGB8888 as i32, 0x3272, 3, 0x3273, 5, 0x3274, 6];
        assert_eq!(attributes(&buffer, 0, false), [&start[..], &[NONE]].concat());
        assert_eq!(attributes(&buffer, 1, true), [&start[..], &[COLORS, 0x327f, RANGE, NARROW_RANGE, NONE]].concat());
        assert_eq!(attributes(&buffer, 9, false), [&start[..], &[RANGE, FULL_RANGE, NONE]].concat());
        let buffer = Buffer { modifier: 0xffff_fff0_0000_0001, plane_count: 9, ..buffer };
        let all = attributes(&buffer, 3, false);
        assert_eq!(all.len(), MOST_ATTRIBUTES);
        assert_eq!(all[36..], [0x3440, 6, 0x3441, 5, 0x3442, 6, 0x3449, 1, 0x344a, -16, COLORS, 0x3281, RANGE, FULL_RANGE, NONE]);
    }

    #[test]
    fn what_opengl_can_read() {
        assert_eq!(arrangements(&[1, 2, 3], &[0, 1, 0]), (vec![1, 2, 3, IMPLICIT], vec![1, 3, IMPLICIT]));
        assert_eq!(arrangements(&[1, 2], &[1, 1]), (vec![1, 2, IMPLICIT], vec![]));
        assert_eq!(arrangements(&[IMPLICIT, 2], &[1, 0]), (vec![IMPLICIT, 2], vec![2]));
        assert_eq!(arrangements(&[2, 2, 4], &[1, 0]), (vec![2, 2, 4, IMPLICIT], vec![2, 4, IMPLICIT]));
    }

    #[test]
    fn what_programs_should_use() {
        let readable = |format, modifiers, is_linear_external| Readable { format, modifiers, is_linear_external };
        let all = [
            readable(ARGB8888, &[LINEAR, 7], true),
            readable(DEEP, &[LINEAR, 8], false),
            readable(NV12, &[LINEAR], true),
            readable(1, &[LINEAR], true),
            readable(2, &[LINEAR], true),
        ];
        let (mut offered, mut found) = (Offered::from([(DEEP, vec![8])]), Vec::new());
        offers(&all, &mut offered, |group, format, modifiers| found.push((group, format, modifiers.to_vec())));
        assert_eq!(found, [(0, DEEP, vec![LINEAR]), (1, ARGB8888, vec![7]), (1, NV12, vec![LINEAR]), (2, 1, vec![LINEAR]), (2, 2, vec![LINEAR])]);
        found.clear();
        offers(&all[..1], &mut offered, |group, format, modifiers| found.push((group, format, modifiers.to_vec())));
        assert_eq!(found, []);
    }
}
