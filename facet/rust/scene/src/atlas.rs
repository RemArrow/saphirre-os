// SPDX-FileCopyrightText: 2026 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Several pictures in one, so that the graphics card doesn't have to change between them. Around each is a border that
//! repeats its outermost pixels, because the card mixes neighbours.
use facet_geometry::Rect;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pixels {
    pub width: i32,
    pub height: i32,
}

/// Where a picture is in the atlas, without its border.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sprite {
    pub place: Rect<i32>,
    /// High pictures lie on their right side.
    pub turned: bool,
}

/// Stacks the pictures and returns the size of the atlas. That suits decorations: the parts at the sides are high and
/// narrow, the others wide and low.
pub fn layout(pictures: &[Pixels], sprites: &mut [Sprite]) -> Pixels {
    let mut size = Pixels::default();
    for (picture, sprite) in pictures.iter().zip(sprites) {
        let Pixels { width, height } = *picture;
        if width <= 0 || height <= 0 {
            *sprite = Sprite::default();
            continue;
        }
        let (long, short) = (width.max(height), width.min(height));
        *sprite = Sprite { place: Rect::new(1, size.height + 1, long + 1, size.height + 1 + short), turned: width < height };
        size = Pixels { width: size.width.max(long + 2), height: size.height + short + 2 };
    }
    let round_up = |length: i32| (length + 127) & !127;
    Pixels { width: round_up(size.width), height: round_up(size.height) }
}

/// A changed part of a picture on its way into the atlas.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Upload {
    /// In the picture. Where the part touches an edge, this reaches one pixel over it, into the border.
    pub source: Rect<i32>,
    /// In the atlas.
    pub target: Rect<i32>,
    pub turned: bool,
}

pub fn upload(sprite: &Sprite, picture: Pixels, part: Rect<i32>) -> Upload {
    let Pixels { width, height } = picture;
    let over = |at_edge: bool| i32::from(at_edge);
    let source = Rect {
        left: part.left - over(part.left == 0),
        top: part.top - over(part.top == 0),
        right: part.right + over(part.right == width),
        bottom: part.bottom + over(part.bottom == height),
    };
    // Turned with its border, so that a part lands where it was when the whole picture was sent.
    let turned = Rect { left: source.top, top: width - source.right, right: source.bottom, bottom: width - source.left };
    let target = if sprite.turned { turned } else { source }.translated(sprite.place.left, sprite.place.top);
    Upload { source, target, turned: sprite.turned }
}

impl Upload {
    /// Writes the pixels of the target, row by row. `stride` is the length of a row in `pixels`.
    pub fn copy(&self, picture: Pixels, pixels: &[u32], stride: usize, out: &mut [u32]) {
        let Rect { left, top, right, bottom } = self.source;
        let inside = |at: i32, end: i32| at.clamp(0, end - 1) as usize;
        let row = |y: i32| &pixels[inside(y, picture.height) * stride..][..picture.width as usize];
        if self.turned {
            for (out, x) in out.chunks_exact_mut((bottom - top) as usize).zip((left..right).rev()) {
                let x = inside(x, picture.width);
                for (pixel, y) in out.iter_mut().zip(top..bottom) {
                    *pixel = row(y)[x];
                }
            }
        } else {
            for (out, y) in out.chunks_exact_mut((right - left) as usize).zip(top..bottom) {
                let row = &row(y)[inside(left, picture.width)..=inside(right - 1, picture.width)];
                let before = usize::from(left < 0);
                out[0] = row[0];
                out[before..before + row.len()].copy_from_slice(row);
                if let Some(rest) = out.get_mut(before + row.len()) {
                    *rest = row[row.len() - 1];
                }
            }
        }
    }
}
