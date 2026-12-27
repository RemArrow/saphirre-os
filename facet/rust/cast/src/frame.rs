// SPDX-FileCopyrightText: 2018-2020 Red Hat Inc
// SPDX-FileCopyrightText: 2020 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What goes into a frame.
use facet_geometry::{Point, Rect};

/// What can be new: one bit for each.
pub const PICTURE: u32 = 1;
pub const POINTER: u32 = 2;

/// The Wayland protocol's number for recordings with the mouse pointer in the picture. Others don't have it at all, or next to
/// the picture so that the other side can draw it.
pub const EMBEDDED: u32 = 2;

/// The mouse pointer next to the picture. All sizes are pixels of the picture.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    pub at: [i32; 2],
    /// The part of the pointer that points.
    pub tip: [i32; 2],
    /// The other side needs its picture, because there is a new one.
    pub is_new: bool,
    /// How big it is, and how much of that there is room for.
    pub whole: [i32; 2],
    pub size: [i32; 2],
}

/// A buffer and how many frames ago it was drawn, or 0 if it never was.
#[derive(Clone, Copy, Debug)]
struct Age {
    buffer: usize,
    frames: i32,
}

#[derive(Debug)]
pub struct Frames {
    /// The last frame had it next to the picture.
    pointer_is_there: bool,
    pointer_is_new: bool,
    /// What is new since the last frame.
    news: u32,
    ages: Vec<Age>,
}

impl Default for Frames {
    fn default() -> Self { Frames { pointer_is_there: false, pointer_is_new: true, news: 0, ages: vec![] } }
}

/// Like `QSizeF::toSize()`.
pub(crate) fn round(value: f64) -> i32 { (value + 0.5_f64.copysign(value)) as i32 }

impl Frames {
    /// Whether it matters where the pointer is before a frame for these news: if it only moved outside, nothing is new.
    pub fn depends_on_pointer(&self, news: u32) -> bool { news == POINTER && !self.pointer_is_there }

    pub fn add(&mut self, news: u32) { self.news |= news; }
    pub fn forget(&mut self) { self.news = 0; }

    /// Whether the next frame has a picture. If not, only the pointer has moved.
    pub fn has_picture(&self, pointer: u32) -> bool { self.news & PICTURE != 0 || pointer == EMBEDDED }

    pub fn pointer_changed(&mut self) { self.pointer_is_new = true; }

    /// The pointer goes next to the picture, or not if it's somewhere else.
    pub fn show_pointer(&mut self, there: bool) { self.pointer_is_there = there; }

    /// The pointer, for a picture with this scale. There is `room` for a picture of it.
    pub fn mark(&mut self, at: Point, tip: Point, size: Point, scale: f64, room: [i32; 2]) -> Mark {
        // Without fractions, not rounded
        let pixels = |at: Point| [(at.x * scale) as i32, (at.y * scale) as i32];
        let whole = [round(size.x * scale), round(size.y * scale)];
        let is_new = std::mem::take(&mut self.pointer_is_new);
        Mark { at: pixels(at), tip: pixels(tip), is_new, whole, size: [whole[0].min(room[0]), whole[1].min(room[1])] }
    }

    pub fn add_buffer(&mut self, buffer: usize) { self.ages.push(Age { buffer, frames: 0 }); }
    pub fn remove_buffer(&mut self, buffer: usize) {
        if let Some(at) = self.ages.iter().position(|age| age.buffer == buffer) {
            self.ages.remove(at);
        }
    }

    /// The buffer gets a new picture. Returns how many frames old the one in it is, or 0 if there is none.
    pub fn draw(&mut self, buffer: usize) -> i32 {
        let mut old = 0;
        for age in &mut self.ages {
            if age.buffer == buffer {
                old = std::mem::replace(&mut age.frames, 1);
            } else if age.frames > 0 {
                age.frames += 1;
            }
        }
        old
    }
}

/// Which parts of the picture are new, for a list with room for `into.len()`. It ends with an empty one if there is room for
/// that. More than `most` become a single one around all of them. Returns how many there are now.
pub fn news(parts: &[Rect<i32>], around: &Rect<i32>, most: usize, into: &mut [Rect<i32>]) -> usize {
    let parts = if parts.len() > most { std::slice::from_ref(around) } else { parts };
    // By their size instead of the edges
    let sized = |part: &Rect<i32>| Rect { right: part.right.wrapping_sub(part.left), bottom: part.bottom.wrapping_sub(part.top), ..*part };
    into.iter_mut().zip(parts.iter().map(sized).chain([Rect::default()])).map(|(place, part)| *place = part).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_new() {
        let mut frames = Frames::default();
        assert!(!frames.has_picture(1));
        frames.add(POINTER);
        assert!(!frames.has_picture(1) && !frames.has_picture(4) && frames.has_picture(EMBEDDED));
        frames.add(PICTURE);
        assert!(frames.has_picture(1) && frames.has_picture(4));
        frames.forget();
        assert!(!frames.has_picture(1));
    }

    #[test]
    fn a_pointer_outside() {
        let mut frames = Frames::default();
        assert!(frames.depends_on_pointer(POINTER) && !frames.depends_on_pointer(PICTURE) && !frames.depends_on_pointer(PICTURE | POINTER));
        // It has to leave the picture once
        frames.show_pointer(true);
        assert!(!frames.depends_on_pointer(POINTER));
        frames.show_pointer(false);
        assert!(frames.depends_on_pointer(POINTER));
    }

    #[test]
    fn the_pointer_beside() {
        let mut frames = Frames::default();
        let point = |x, y| Point { x, y };
        let mark = frames.mark(point(10.9, -0.9), point(3.0, 2.5), point(24.0, 200.3), 1.5, [256, 256]);
        assert_eq!(mark, Mark { at: [16, -1], tip: [4, 3], is_new: true, whole: [36, 300], size: [36, 256] });
        assert!(!frames.mark(point(0.0, 0.0), point(0.0, 0.0), point(1.0, 1.0), 1.0, [256, 256]).is_new);
        frames.pointer_changed();
        assert!(frames.mark(point(0.0, 0.0), point(0.0, 0.0), point(1.0, 1.0), 1.0, [256, 256]).is_new);
    }

    #[test]
    fn ages() {
        let mut frames = Frames::default();
        for buffer in [1, 2, 3] {
            frames.add_buffer(buffer);
        }
        assert_eq!([1, 2, 1, 2, 2, 3, 1].map(|buffer| frames.draw(buffer)), [0, 0, 2, 2, 1, 0, 4]);
        frames.remove_buffer(2);
        frames.remove_buffer(2);
        assert_eq!(frames.draw(2), 0);
        frames.add_buffer(2);
        assert_eq!([2, 3].map(|buffer| frames.draw(buffer)), [0, 4]);
    }

    #[test]
    fn parts() {
        let part = |i: i32| Rect::new(i, 10, i + 2, 13);
        let parts: Vec<_> = (0..4).map(part).collect();
        let around = Rect::new(0, 10, 6, 13);
        let listed = |parts: &[Rect<i32>], room| {
            let mut into = vec![Rect::new(9, 9, 9, 9); room];
            let count = news(parts, &around, 3, &mut into);
            into[..count].to_vec()
        };
        let sized = |i: i32| Rect::new(i, 10, 2, 3);
        assert_eq!(listed(&parts[..3], 16), [sized(0), sized(1), sized(2), Rect::default()]);
        assert_eq!(listed(&parts[..3], 3), [sized(0), sized(1), sized(2)]);
        assert_eq!(listed(&parts[..3], 2), [sized(0), sized(1)]);
        assert_eq!(listed(&parts, 16), [Rect::new(0, 10, 6, 3), Rect::default()]);
        assert_eq!(listed(&parts, 1), [Rect::new(0, 10, 6, 3)]);
        assert_eq!(listed(&[], 16), [Rect::default()]);
        assert_eq!(listed(&parts, 0), []);
    }
}
