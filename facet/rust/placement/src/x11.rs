// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The frame and the pixels of an X11 window.
use crate::{Gravity, drag::Size};
use facet_geometry::{Margins, Point, Rect};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub margins: Margins<f64>,
    pub scale: f64,
    pub decorated: bool,
}

impl Frame {
    // Round each border separately or repeated trips between the two sizes can grow the window.
    fn border(&self, value: f64) -> f64 {
        if self.decorated { f64::from((self.scale * value).round() as i32) / self.scale } else { value }
    }

    pub fn position(&self, at: Point, to_client: bool) -> Point {
        let delta = Point { x: self.border(self.margins.left), y: self.border(self.margins.top) };
        if to_client == self.decorated { at + delta } else { at - delta }
    }

    pub fn size(&self, size: Size, to_client: bool) -> Size {
        let one = |length, a, b| {
            let both = self.border(a) + self.border(b);
            if to_client == self.decorated { length - both } else { length + both }
        };
        Size { width: one(size.width, self.margins.left, self.margins.right), height: one(size.height, self.margins.top, self.margins.bottom) }
    }
}

/// The first matching monitor. The property may end halfway through an entry.
pub fn emulated(mut window: Rect<i32>, x: i32, y: i32, values: &[u32]) -> Rect<i32> {
    if let Some(screen) = values.as_chunks::<4>().0.iter().find(|s| s[0] as i32 == x && s[1] as i32 == y) {
        window.right = window.left.wrapping_add(screen[2] as i32);
        window.bottom = window.top.wrapping_add(screen[3] as i32);
    }
    window
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Resize {
    pub net: bool,
    pub motif: bool,
    pub fullscreen: bool,
    pub special: bool,
    pub applet: bool,
    pub fixed_size: bool,
    pub fixed_position: bool,
    pub gravity: Gravity,
    pub least: Size,
    pub most: Size,
}

impl Resize {
    pub fn allowed(&self) -> bool {
        use Gravity::*;
        let moves = matches!(self.gravity, Top | TopLeft | TopRight | Left | BottomLeft);
        (self.net || self.motif) && !self.fullscreen && (!self.special || self.applet)
            && !self.fixed_size && !(moves && self.fixed_position)
            && (self.least.width < self.most.width || self.least.height < self.most.height)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    Ignore,
    Cancel,
    Move,
    Resize,
    KeyboardMove,
    KeyboardSize,
}

/// The eight edges are numbered clockwise from the top left. A touch counts as any button.
pub fn drag(direction: u32, button: u8, pressed: u32, touch: bool, active: bool) -> (Drag, Gravity) {
    use Gravity::*;
    let buttons = match button { 0 => u32::MAX, 1 => 1, 2 => 4, 3 => 2, 4 => 8, 5 => 16, _ => 0 };
    match direction {
        0..=8 if !touch && pressed & buttons == 0 => (Drag::Ignore, Center),
        0..=7 => (Drag::Resize, [TopLeft, Top, TopRight, Right, BottomRight, Bottom, BottomLeft, Left][direction as usize]),
        8 => (Drag::Move, Center),
        9 => (Drag::KeyboardSize, Center),
        10 => (Drag::KeyboardMove, Center),
        11 if active => (Drag::Cancel, Center),
        _ => (Drag::Ignore, Center),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borders_are_whole_pixels() {
        let frame = Frame { margins: Margins { left: 1.0, top: 3.0, right: 1.0, bottom: 2.0 }, scale: 1.5, decorated: true };
        let size = Size { width: 10.0, height: 20.0 };
        assert_eq!(frame.size(size, true).width, 10.0 - 4.0 / 1.5);
        let client = Frame { decorated: false, ..frame };
        assert_eq!(client.size(size, true).height, 25.0);
        assert_eq!(client.position(Point::default(), true).x, -1.0);
    }

    #[test]
    fn first_emulated_size_wins() {
        let window = Rect::new(-10, 5, 100, 200);
        let values = [u32::MAX, 0, 8, 9, u32::MAX, 0, 10, 11];
        assert_eq!(emulated(window, -1, 0, &values), Rect::new(-10, 5, -2, 14));
        assert_eq!(emulated(window, -1, 0, &values[..3]), window);
    }

    #[test]
    fn middle_button_and_touch() {
        assert_eq!(drag(0, 2, 2, false, false).0, Drag::Ignore);
        assert_eq!(drag(0, 2, 4, false, false), (Drag::Resize, Gravity::TopLeft));
        assert_eq!(drag(8, 99, 0, true, false).0, Drag::Move);
        assert_eq!(drag(11, 0, 0, false, true).0, Drag::Cancel);
    }
}
