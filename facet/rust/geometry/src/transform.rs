// SPDX-FileCopyrightText: 2023 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::number::Number;
use crate::rect::Rect;
use crate::region::{Answer, View, from_unsorted_rects};

/// How a display is turned, counterclockwise. The flipped ones are mirrored horizontally first.
/// The lower two bits are the quarter turns, the third one is the mirror.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
    Flip,
    Flip90,
    Flip180,
    Flip270,
}

impl Transform {
    pub const ALL: [Transform; 8] = {
        use Transform::*;
        [Normal, Rotate90, Rotate180, Rotate270, Flip, Flip90, Flip180, Flip270]
    };

    fn new(quarter_turns: u8, flipped: bool) -> Transform { Self::ALL[usize::from(quarter_turns & 3) + if flipped { 4 } else { 0 }] }
    fn quarter_turns(self) -> u8 { self as u8 & 3 }
    fn is_flipped(self) -> bool { self as u8 & 4 != 0 }

    /// Whether x becomes y.
    fn swaps(self) -> bool { self.quarter_turns() % 2 == 1 }
    /// Whether x and y are counted from the other side.
    fn mirrors(self) -> (bool, bool) { (matches!(self.quarter_turns(), 1 | 2) != self.is_flipped(), self.quarter_turns() >= 2) }

    pub fn inverted(self) -> Transform {
        // Mirroring twice is no change, no matter how it is turned in between.
        if self.is_flipped() { self } else { Transform::new(4 - self.quarter_turns(), false) }
    }

    /// First this one, then the other. A mirror turns around everything that was turned before it.
    pub fn then(self, other: Transform) -> Transform {
        let before = if other.is_flipped() { 4 - self.quarter_turns() } else { self.quarter_turns() };
        Transform::new(before + other.quarter_turns(), self.is_flipped() != other.is_flipped())
    }

    pub fn size<T: Number>(self, (width, height): (T, T)) -> (T, T) { if self.swaps() { (height, width) } else { (width, height) } }

    /// `size` is that of the display before it is turned.
    pub fn point<T: Number>(self, (x, y): (T, T), size: (T, T)) -> (T, T) {
        let (mirror_x, mirror_y) = self.mirrors();
        self.size((if mirror_x { size.0.minus(x) } else { x }, if mirror_y { size.1.minus(y) } else { y }))
    }

    pub fn rect<T: Number>(self, rect: &Rect<T>, size: (T, T)) -> Rect<T> {
        let (a, b) = (self.point((rect.left, rect.top), size), self.point((rect.right, rect.bottom), size));
        // Mirroring makes the right edge the left one.
        let (mirror_x, mirror_y) = self.mirrors();
        let (mirror_x, mirror_y) = if self.swaps() { (mirror_y, mirror_x) } else { (mirror_x, mirror_y) };
        let (left, right) = if mirror_x { (b.0, a.0) } else { (a.0, b.0) };
        let (top, bottom) = if mirror_y { (b.1, a.1) } else { (a.1, b.1) };
        Rect::new(left, top, right, bottom)
    }

    pub fn region<T: Number>(self, region: &View<T>, size: (T, T), out: &mut Vec<Rect<T>>) -> Answer<T> {
        if self == Transform::Normal || region.is_infinite() {
            return Answer::Left;
        }
        let rects: Vec<_> = region.rects().iter().map(|r| self.rect(r, size)).collect();
        from_unsorted_rects(&rects, out)
    }

    /// The same around the center, as a matrix with y pointing up: the images of the x and the y axis.
    pub fn axes(self) -> [[f32; 2]; 2] {
        let (cos, sin) = [(1.0, 0.0), (0.0, -1.0), (-1.0, 0.0), (0.0, 1.0)][usize::from(self.quarter_turns())];
        let x = if self.is_flipped() { -1.0 } else { 1.0 };
        [[cos * x, sin * x], [-sin, cos]]
    }
}
