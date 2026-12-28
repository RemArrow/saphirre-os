// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the profile of a screen says. The library for profiles reads most of it, but not everything that a graphics card
//! needs: that is taken out of the raw tags here. Nobody has checked those, so any of them can end too early.
use crate::Matrix;
use std::array::from_fn;

/// 16 bits before the point and 16 after it.
fn fixed(number: u32) -> f32 { (f64::from(number as i32) / 65536.0) as f32 }

/// A raw tag. Its numbers begin with the highest byte.
#[derive(Clone, Copy)]
struct Tag<'a>(&'a [u8]);

impl Tag<'_> {
    fn has(self, at: u32, len: u64) -> bool { u64::from(at) + len <= self.0.len() as u64 }

    fn number(self, at: usize) -> Option<u32> { self.0.get(at..)?.first_chunk().map(|bytes| u32::from_be_bytes(*bytes)) }

    fn fixed(self, at: usize) -> Option<f32> { self.number(at).map(fixed) }

    /// Three rows, with `stride` numbers from one to the next.
    fn matrix(self, at: usize, stride: usize) -> Option<Matrix> {
        let mut matrix = Matrix::IDENTITY;
        for (i, value) in matrix.0.as_flattened_mut().iter_mut().enumerate() {
            *value = self.fixed(at + (i / 3 * stride + i % 3) * 4)?.into();
        }
        Some(matrix)
    }
}

/// How the white of the screen becomes that of the profile. There are 8 bytes before it.
pub fn adaptation(tag: &[u8]) -> Option<Matrix> { Tag(tag).matrix(8, 3) }

/// The parts of a table from colours to those of the screen that the library doesn't hand out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Table {
    pub matrix: Option<(Matrix, [f32; 3])>,
    /// How many colours it has in each direction.
    pub size: Option<[u8; 3]>,
}

/// None if the tag is too short or of a kind that nobody knows.
pub fn table(tag: &[u8]) -> Option<Table> {
    let all = Tag(tag);
    match tag.first_chunk()? {
        // Two old kinds, with the matrix always at the same place and only one size
        b"mft1" | b"mft2" if tag.len() >= 48 => Some(Table { matrix: all.matrix(12, 3).map(|matrix| (matrix, [0.0; 3])), size: Some([tag[10]; 3]) }),
        b"mBA " if tag.len() >= 32 => {
            let (matrix, colors) = (all.number(16)?, all.number(24)?);
            // Whatever isn't there is said to be at 0.
            let has = |at: u32, len| at != 0 && all.has(at, len);
            let offset = |i: usize| all.fixed(matrix as usize + 36 + i * 4).unwrap_or(0.0);
            Some(Table {
                matrix: has(matrix, 48).then(|| all.matrix(matrix as usize, 3)).flatten().map(|m| (m, from_fn(offset))),
                // There are 16 bytes for the sizes, and then 4 about the colours
                size: if has(colors, 19) { tag[colors as usize..].first_chunk().copied() } else { None },
            })
        }
        _ => None,
    }
}

/// What Windows needs to calibrate a screen, from a tag that Microsoft made up. See
/// <https://learn.microsoft.com/en-us/windows/win32/wcs/display-calibration-mhc>.
pub struct Calibration<'a> {
    /// In nits, or 0 if nobody knows.
    pub darkest: f32,
    pub brightest: f32,
    /// It has an offset too. Windows ignores that, so it's best to ignore it here as well.
    pub matrix: Option<Matrix>,
    /// Red, green and blue, all of the same length.
    curves: [&'a [u8]; 3],
}

impl Calibration<'_> {
    pub fn curve_len(&self) -> usize { self.curves[0].len() / 4 }

    pub fn curve(&self, channel: usize) -> impl Iterator<Item = f32> { self.curves[channel].as_chunks().0.iter().map(|value| fixed(u32::from_be_bytes(*value))) }
}

pub fn calibration(tag: &[u8]) -> Option<Calibration<'_>> {
    let all = Tag(tag);
    if tag.len() < 36 {
        return None;
    }
    let [len, matrix, red, green, blue] = [8, 20, 24, 28, 32].map(|at| all.number(at).unwrap_or(0));
    let matrix = match matrix {
        0 => None,
        at if all.has(at, 48) => Some(all.matrix(at as usize, 4)?),
        _ => return None,
    };
    let mut found: [&[u8]; 3] = [&[]; 3];
    if len > 0 {
        for (found, at) in found.iter_mut().zip([red, green, blue]) {
            // Each has 8 bytes before it. It has always been fine if those are in front of the tag, as a number below zero.
            *found = tag.get(at.wrapping_add(8) as usize..)?.get(..len as usize * 4)?;
        }
    }
    Some(Calibration { darkest: all.fixed(12)?, brightest: all.fixed(16)?, matrix, curves: found })
}

/// How many steps an inverted curve has.
pub const STEPS: usize = 4096;

/// Where on the way from 0 to 1 a step is, in 16 bits.
fn step(i: usize) -> u16 { (65535.0 * (i as f64 / (STEPS - 1) as f64)).round() as u16 }

/// Turns a brightness curve around that never falls: from what comes out to what has to go in. `curve` has a value for each
/// number of 16 bits. The library could do this too, but not for a curve that is at its highest for a while at the end: there,
/// this gives the beginning of that part.
pub fn invert(curve: &[u16; 65536]) -> Option<[u16; STEPS]> {
    let highest = curve[65535];
    if highest == 0 {
        return None;
    }
    let peak = (1..STEPS - 1).rev().map(step).take_while(|&input| curve[usize::from(input)] >= highest).last().unwrap_or(65535);
    Some(from_fn(|i| find(curve, step(i), peak)))
}

/// Halves the part between 0 and `end` until it finds the value, or the place where it would be.
fn find(curve: &[u16; 65536], wanted: u16, mut end: u16) -> u16 {
    let mut begin = 0;
    while end - begin > 1 {
        let middle = begin + (end - begin) / 2;
        match wanted.cmp(&curve[usize::from(middle)]) {
            std::cmp::Ordering::Equal => return middle,
            std::cmp::Ordering::Less => end = middle,
            std::cmp::Ordering::Greater => begin = middle,
        }
    }
    begin
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(numbers: &[u32]) -> Vec<u8> { numbers.iter().flat_map(|number| number.to_be_bytes()).collect() }

    const ONE: u32 = 0x10000;

    fn counting(from: u32, len: u32) -> Vec<u32> { (from..from + len).map(|i| i * ONE).collect() }

    #[test]
    fn white() {
        let mut tag = bytes(&[0, 0]);
        tag.extend(bytes(&counting(1, 9)));
        assert_eq!(adaptation(&tag), Some(Matrix([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]])));
        for len in 0..tag.len() {
            assert_eq!(adaptation(&tag[..len]), None);
        }
        assert_eq!(Tag(&bytes(&[!0])).fixed(0), Some(-1.0 / 65536.0));
    }

    #[test]
    fn old_tables() {
        let mut tag = b"mft2".to_vec();
        tag.extend([0, 0, 0, 0, 3, 3, 17, 0]);
        tag.extend(bytes(&counting(1, 9)));
        let expected = Table { matrix: Some((Matrix([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]]), [0.0; 3])), size: Some([17; 3]) };
        assert_eq!(table(&tag), Some(expected));
        assert_eq!(table(&tag[..47]), None);
        tag[3] = b'3';
        assert_eq!(table(&tag), None);
        assert_eq!(table(&[]), None);
    }

    #[test]
    fn new_tables() {
        let mut tag = b"mBA ".to_vec();
        tag.extend(bytes(&[0, 0, 0, 32, 0, 80, 0]));
        tag.extend(bytes(&counting(1, 12)));
        tag.extend([9, 17, 33]);
        tag.extend([0; 16]);
        let whole = table(&tag).unwrap();
        assert_eq!(whole.matrix, Some((Matrix([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]]), [10.0, 11.0, 12.0])));
        assert_eq!(whole.size, Some([9, 17, 33]));
        assert_eq!(table(&tag[..98]).unwrap().size, None);
        assert_eq!(table(&tag[..79]).unwrap().matrix, None);
        assert_eq!(table(&tag[..31]), None);
        // A table without them says 0, where the tag itself begins
        let mut without = tag.clone();
        without[16..20].fill(0);
        without[24..28].fill(0);
        assert_eq!(table(&without), Some(Table { matrix: None, size: None }));
        // So far away that it doesn't fit into 32 bits
        tag[24..28].copy_from_slice(&(!0u32 - 5).to_be_bytes());
        tag[16..20].copy_from_slice(&(!0u32 - 5).to_be_bytes());
        assert_eq!(table(&tag), Some(Table { matrix: None, size: None }));
    }

    #[test]
    fn calibrating() {
        let head = |len, matrix, curves: [u32; 3]| [&[0, 0, len, ONE / 2, 400 * ONE, matrix], &curves[..]].concat();
        let short = bytes(&head(0, 0, [0; 3]));
        let found = calibration(&short).unwrap();
        assert_eq!((found.darkest, found.brightest, found.matrix, found.curve_len()), (0.5, 400.0, None, 0));
        assert!(calibration(&short[..35]).is_none());

        let mut tag = bytes(&head(2, 36, [84, 100, 84]));
        tag.extend(bytes(&counting(1, 12)));
        tag.extend(bytes(&[7, 7, ONE, 2 * ONE, 7, 7, 3 * ONE, 4 * ONE]));
        let found = calibration(&tag).unwrap();
        assert_eq!(found.matrix, Some(Matrix([[1.0, 2.0, 3.0], [5.0, 6.0, 7.0], [9.0, 10.0, 11.0]])));
        assert_eq!([0, 1, 2].map(|channel| found.curve(channel).collect::<Vec<_>>()), [[1.0, 2.0], [3.0, 4.0], [1.0, 2.0]]);
        for len in 0..tag.len() {
            assert!(calibration(&tag[..len]).is_none());
        }
        assert!(calibration(&bytes(&head(1 << 30, 0, [0; 3]))).is_none());
        assert!(calibration(&bytes(&head(0, !0, [0; 3]))).is_none());
        // Below zero, but not where it matters
        let below = bytes(&head(2, 0, [-8_i32 as u32, 0, 4]));
        assert!(calibration(&below).unwrap().curve(2).eq([0.5, 400.0]));
        assert!(calibration(&bytes(&head(2, 0, [-9_i32 as u32, 0, 4]))).is_none());
    }

    #[test]
    fn turning_around() {
        let curve = |value: fn(usize) -> usize| -> Box<[u16; 65536]> { (0..65536).map(|i| value(i) as u16).collect::<Vec<_>>().try_into().unwrap() };
        assert!(invert(&curve(|_| 0)).is_none());
        let straight = invert(&curve(|i| i)).unwrap();
        assert_eq!((straight[0], straight[1], straight[4095]), (0, 16, 65534));
        // At its highest from the middle on
        let early = invert(&curve(|i| (i * 2).min(65535))).unwrap();
        assert!(early[4095].abs_diff(32768) <= 16 && early[2048].abs_diff(16384) <= 16);
        let flat = invert(&curve(|_| 65535)).unwrap();
        assert_eq!((flat[0], flat[4095]), (0, 8));
    }
}
