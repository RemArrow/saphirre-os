// SPDX-FileCopyrightText: 2006-2007 Rivo Laks <rivolaks@hot.ee>
// SPDX-FileCopyrightText: 2010, 2011 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2012 Philipp Knechtges <philipp-dev@knechtges.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pictures of Qt's as textures, how textures get smaller, and copies from one picture to another.

/// How OpenGL calls the pixels of a picture.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pixels {
    /// What it should keep.
    pub inside: u32,
    /// The channels that it gets.
    pub channels: u32,
    /// How big they are, and how they are packed.
    pub kind: u32,
    /// The format that the picture has to be turned into first, as Qt numbers them.
    pub image: i32,
}

// OpenGL's numbers
const RGB: u32 = 0x1907;
const RGBA: u32 = 0x1908;
const RED: u32 = 0x1903;
const BGRA: u32 = 0x80e1;
const BYTES: u32 = 0x1401;
const WORDS: u32 = 0x1403;
const FLOATS: u32 = 0x1406;
const HALF_FLOATS: u32 = 0x140b;
const PACKED_565: u32 = 0x8363;
const PACKED_2_10_10_10: u32 = 0x8368;

// Qt's numbers
const ARGB32_PREMULTIPLIED: i32 = 6;
const RGBA8888_PREMULTIPLIED: i32 = 18;

/// All formats of Qt's that can be taken as they are. Those with transparency that isn't multiplied with the colours yet can't,
/// because everything that draws expects that it is.
const fn known(image: i32) -> Option<Pixels> {
    let (inside, channels, kind) = match image {
        4 | ARGB32_PREMULTIPLIED => (BGRA, BGRA, BYTES), // with or without transparency
        7 => (0x8d62, RGB, PACKED_565),
        13 => (0x8051, RGB, BYTES),
        16 | RGBA8888_PREMULTIPLIED => (0x8058, RGBA, BYTES),
        19 | 20 => (0x8059, RGBA, PACKED_2_10_10_10),
        23 | 24 => (0x8229, RED, BYTES), // only transparency, or only brightness
        25 | 27 => (0x805b, RGBA, WORDS),
        28 => (0x822a, RED, WORDS),
        30 => (0x881b, RGBA, HALF_FLOATS),
        32 => (0x881a, RGBA, HALF_FLOATS),
        33 => (0x8815, RGBA, FLOATS),
        35 => (0x8814, RGBA, FLOATS),
        _ => return None,
    };
    Some(Pixels { inside, channels, kind, image })
}

/// For a picture in this format of Qt's. `has_bgra` is whether OpenGL knows the order of the channels that Qt likes best.
pub fn pixels(image: i32, has_bgra: bool) -> Pixels {
    known(image).filter(|pixels| pixels.channels != BGRA || has_bgra).unwrap_or(if has_bgra {
        Pixels { inside: BGRA, channels: BGRA, kind: BYTES, image: ARGB32_PREMULTIPLIED }
    } else {
        Pixels { inside: RGBA, channels: RGBA, kind: BYTES, image: RGBA8888_PREMULTIPLIED }
    })
}

const NEAREST: u32 = 0x2600;
const LINEAR: u32 = 0x2601;

/// The filters for a texture that is drawn smaller, and for one that is drawn bigger. Only the first one can use the smaller
/// copies of the texture, if it has any.
pub fn filters(wanted: u32, has_smaller_copies: bool) -> (u32, u32) {
    let plain = match wanted {
        LINEAR | 0x2701 | 0x2703 => LINEAR,
        _ => NEAREST,
    };
    (if (0x2700..=0x2703).contains(&wanted) && has_smaller_copies { wanted } else { plain }, plain)
}

/// A part of a picture, counted from its top left corner.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Part {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Part {
    /// The left, top, right and bottom edge, as OpenGL counts them: from the bottom of a picture that is this high.
    pub fn edges(&self, height: i32) -> [i32; 4] {
        [self.x, height.wrapping_sub(self.y.wrapping_add(self.height)), self.x.wrapping_add(self.width), height.wrapping_sub(self.y)]
    }

    /// The same, from the other sides. OpenGL turns the picture around then.
    pub fn mirrored_edges(&self, height: i32, x: bool, y: bool) -> [i32; 4] {
        let [mut left, mut bottom, mut right, mut top] = self.edges(height);
        if x {
            (left, right) = (right, left);
        }
        if y {
            (bottom, top) = (top, bottom);
        }
        [left, bottom, right, top]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        for (image, has_bgra, expected) in [
            (6, true, (BGRA, BGRA, BYTES, 6)),
            (4, false, (RGBA, RGBA, BYTES, 18)),
            (5, true, (BGRA, BGRA, BYTES, 6)),
            (5, false, (RGBA, RGBA, BYTES, 18)),
            (18, false, (0x8058, RGBA, BYTES, 18)),
            (30, true, (0x881b, RGBA, HALF_FLOATS, 30)),
            (-1, true, (BGRA, BGRA, BYTES, 6)),
            (1000, false, (RGBA, RGBA, BYTES, 18)),
        ] {
            let found = pixels(image, has_bgra);
            assert_eq!((found.inside, found.channels, found.kind, found.image), expected, "{image}");
        }
    }

    #[test]
    fn smaller_and_bigger() {
        assert_eq!([filters(NEAREST, true), filters(LINEAR, true), filters(7, true)], [(NEAREST, NEAREST), (LINEAR, LINEAR), (NEAREST, NEAREST)]);
        assert_eq!([0x2700, 0x2701, 0x2702, 0x2703].map(|wanted| filters(wanted, true)), [(0x2700, NEAREST), (0x2701, LINEAR), (0x2702, NEAREST), (0x2703, LINEAR)]);
        assert_eq!([filters(0x2702, false), filters(0x2703, false)], [(NEAREST, NEAREST), (LINEAR, LINEAR)]);
    }

    #[test]
    fn edges_from_the_bottom() {
        let part = Part { x: 10, y: 20, width: 30, height: 40 };
        assert_eq!(part.edges(100), [10, 40, 40, 80]);
        assert_eq!([part.mirrored_edges(100, true, false), part.mirrored_edges(100, false, true)], [[40, 40, 10, 80], [10, 80, 40, 40]]);
        assert_eq!(Part { x: i32::MAX, width: 1, ..part }.edges(0)[2], i32::MIN);
    }
}
