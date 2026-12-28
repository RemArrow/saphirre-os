// SPDX-FileCopyrightText: 2023 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2025 Xaver Hugl <xaver.hugl@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a picture lies in memory: how long its rows are and how much it takes altogether. A picture that is so large that these
//! numbers don't fit has no place anywhere, because everybody behind this counts with 32 bits.
use crate::format::{ARGB8888, FORMATS, XRGB8888};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// From one row to the next, in bytes.
    pub stride: u32,
    /// How many rows there are in memory, which can be more than the picture has.
    pub rows: u32,
    /// All of it, in bytes.
    pub size: u32,
}

/// The kernel's names for how pixels are arranged: in rows, and whatever the driver likes.
pub const LINEAR: u64 = 0;
pub const ANY: u64 = 0x00ff_ffff_ffff_ffff;

fn new(stride: u64, rows: u64, alignment: u64, most: u64) -> Option<Layout> {
    let size = stride.checked_mul(rows)?.checked_next_multiple_of(alignment.max(1)).filter(|size| *size <= most)?;
    Some(Layout { stride: stride.try_into().ok()?, rows: rows.try_into().ok()?, size: size as u32 })
}

fn row(format: u32, width: u64) -> Option<u64> { FORMATS.iter().find(|f| f.code == format).map(|f| width * u64::from(f.pixel_bits) / 8) }

/// Both sides if there is something to see
fn sides(width: i32, height: i32) -> Option<(u64, u64)> { Some((u64::try_from(width).ok().filter(|w| *w > 0)?, u64::try_from(height).ok().filter(|h| *h > 0)?)) }

/// For other programs to read or write, which are only sure to know these two formats.
pub fn shared(format: u32, width: i32, height: i32) -> Option<Layout> {
    let (width, height) = sides(width, height)?;
    if format == ARGB8888 || format == XRGB8888 { new(width * 4, height, 1, i32::MAX as u64) } else { None }
}

/// For the processor to draw into and a graphics card to read. It needs whole pages. Mesa's drawing without a graphics card writes
/// behind the end if there isn't some room at the sides, see <https://gitlab.freedesktop.org/mesa/mesa/-/work_items/16447>.
pub fn lent(format: u32, width: i32, height: i32, page: u32) -> Option<Layout> {
    let (width, height) = sides(width, height)?;
    new(row(format, width.next_multiple_of(64))?.next_multiple_of(256), height.next_multiple_of(64), page.into(), i32::MAX as u64)
}

/// In plain memory, where a graphics card wants the end at a certain place. A picture without any pixels is fine here.
pub fn plain(format: u32, width: i32, height: i32, alignment: u64) -> Option<Layout> {
    new(row(format, width.try_into().ok()?)?, height.try_into().ok()?, alignment, u32::MAX.into())
}

/// What to ask a driver for that shares its memory, after it was given the arrangements that everybody understands.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wish {
    /// First, one from the list
    pub listed: bool,
    /// Then the old way, where it takes one that it likes.
    pub any: bool,
    /// Also the old way, but in rows.
    pub rows: bool,
}

pub fn wish(modifiers: &[u64]) -> Wish {
    let rows = modifiers == [LINEAR];
    Wish { listed: !modifiers.is_empty() && modifiers != [ANY], any: !rows && (modifiers.is_empty() || modifiers.contains(&ANY)), rows }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUGE: i32 = i32::MAX;

    #[test]
    fn for_other_programs() {
        assert_eq!(shared(ARGB8888, 10, 3), Some(Layout { stride: 40, rows: 3, size: 120 }));
        assert_eq!([shared(XRGB8888, 0, 3), shared(XRGB8888, 3, -1), shared(crate::format::NV12, 3, 3)], [None; 3]);
        assert!(shared(XRGB8888, 1 << 14, (1 << 15) - 1).is_some());
        // With 32 bits, these would come out as nothing or less.
        assert_eq!([shared(XRGB8888, 1 << 14, 1 << 15), shared(XRGB8888, 1 << 15, 1 << 15), shared(XRGB8888, HUGE, HUGE)], [None; 3]);
    }

    #[test]
    fn for_a_graphics_card() {
        assert_eq!(lent(ARGB8888, 1, 1, 4096), Some(Layout { stride: 256, rows: 64, size: 4 * 4096 }));
        assert_eq!(lent(ARGB8888, 65, 65, 4096), Some(Layout { stride: 512, rows: 128, size: 16 * 4096 }));
        assert_eq!(lent(crate::format::BGR888, 64, 64, 4096), None, "not a format that anybody draws into");
        assert_eq!(lent(crate::format::NV12, 64, 64, 4096), Some(Layout { stride: 256, rows: 64, size: 4 * 4096 }));
        assert_eq!([lent(ARGB8888, -70, -70, 4096), lent(ARGB8888, HUGE, HUGE, 4096), lent(ARGB8888, HUGE, 1, 4096)], [None; 3]);
    }

    #[test]
    fn for_the_processor() {
        assert_eq!(plain(ARGB8888, 3, 5, 64), Some(Layout { stride: 12, rows: 5, size: 64 }));
        assert_eq!(plain(ARGB8888, 3, 5, 0), Some(Layout { stride: 12, rows: 5, size: 60 }));
        assert_eq!(plain(ARGB8888, 0, 5, 64), Some(Layout { stride: 0, rows: 5, size: 0 }));
        assert_eq!([plain(ARGB8888, -1, 5, 64), plain(ARGB8888, 1 << 15, 1 << 15, 64), plain(ARGB8888, HUGE, HUGE, u64::MAX), plain(0, 1, 1, 1)], [None; 4]);
        assert!(plain(ARGB8888, 1 << 15, (1 << 15) - 1, 64).is_some());
    }

    #[test]
    fn what_to_ask_for() {
        let is = |modifiers: &[u64], expected| {
            let Wish { listed, any, rows } = wish(modifiers);
            assert_eq!([listed, any, rows], expected, "{modifiers:x?}");
        };
        is(&[], [false, true, false]);
        is(&[ANY], [false, true, false]);
        is(&[LINEAR], [true, false, true]);
        is(&[LINEAR, ANY], [true, true, false]);
        is(&[7], [true, false, false]);
        is(&[7, LINEAR], [true, false, false]);
    }
}
