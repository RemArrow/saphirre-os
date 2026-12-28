// SPDX-FileCopyrightText: 2019 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pictures that effects draw themselves: where they go, and when they are drawn again.

use crate::zoom::Place;
use facet_geometry::{Point, Rect};

/// What a view does when something in it is new.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wake { Sleeps, Soon, NextFrame }

/// A view may draw by itself, or with the next frame of the screen, if it is allowed to ask for one.
pub fn wake(is_visible: bool, draws_itself: bool, asks: bool, is_new_picture: bool) -> Wake {
    match () {
        () if !is_visible || is_new_picture && !asks => Wake::Sleeps,
        () if draws_itself => Wake::Soon,
        () if asks => Wake::NextFrame,
        () => Wake::Sleeps,
    }
}

/// Finds double clicks. The numbers are those of the button that was pressed last, and 0 if it can't be the first of two.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clicks {
    pub time: u64,
    pub button: u32,
}

impl Clicks {
    /// Returns whether this is the second one. The times are in milliseconds.
    pub fn press(&mut self, time: u64, button: u32, interval: u64) -> bool {
        let is_double = time.wrapping_sub(self.time) < interval && button == self.button;
        *self = Clicks { time, button: if is_double { 0 } else { button } };
        is_double
    }
}

/// Where a frame of this size begins. The alignment is a `Qt::Alignment`, and says which side of the frame is at that place.
pub fn beside(at: Place, size: Place, alignment: u32) -> Place {
    let begin = |at: i32, size, first, last| {
        at.wrapping_sub(if alignment & first != 0 { 0 } else if alignment & last != 0 { size } else { size / 2 })
    };
    Place { x: begin(at.x, size.x, 0x1, 0x2), y: begin(at.y, size.y, 0x20, 0x40) }
}

/// Where the old picture of a window goes that has another size now, as seen from the window. The frame in the picture has
/// to end up on the window's frame, so the shadow around it gets as much smaller or bigger as the rest.
pub fn old_picture(expanded: &Rect<f64>, frame: &Rect<f64>, old: &Rect<f64>) -> Rect<f64> {
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    let (x, y) = ((old.right - old.left) / width, (old.bottom - old.top) / height);
    let (left, top) = ((expanded.left - frame.left) / x, (expanded.top - frame.top) / y);
    // Qt keeps the size of a rectangle and not its right end, so this has to be rounded in the same way.
    let right = 0.0 + left + (width - left - (frame.right - expanded.right) / x);
    let bottom = 0.0 + top + (height - top - (frame.bottom - expanded.bottom) / y);
    Rect::new(0.0 + left, 0.0 + top, right, bottom)
}

/// How a window gets into a place. It can only be made bigger or smaller by a number with a single precision.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub scale: [f32; 2],
    pub by: Point,
    pub area: Rect<i32>,
}

/// The aspect is a `Qt::AspectRatioMode`: 0 for any, 1 to stay inside of the place, and 2 to fill it.
pub fn fit(window: &Rect<f64>, place: &Rect<i32>, aspect: u32) -> Fit {
    let (width, height) = (window.right - window.left, window.bottom - window.top);
    let room = [place.right.wrapping_sub(place.left), place.bottom.wrapping_sub(place.top)];
    let (most_width, most_height) = (f64::from(room[0]), f64::from(room[1]));
    let is_null = |size: f64| size.abs() <= 0.000_000_000_001;
    let wanted = most_height * width / height;
    let size = match aspect {
        0 => [most_width, most_height],
        _ if is_null(width) || is_null(height) => [most_width, most_height],
        1 if wanted <= most_width => [wanted, most_height],
        2 if wanted >= most_width => [wanted, most_height],
        _ => [most_width, most_width * height / width],
    };
    let scale = [(size[0] / width) as f32, (size[1] / height) as f32];
    let size = [(width * f64::from(scale[0])) as i32, (height * f64::from(scale[1])) as i32];
    let x = place.left.wrapping_add(room[0].wrapping_sub(size[0]) / 2);
    let y = place.top.wrapping_add(room[1].wrapping_sub(size[1]) / 2);
    Fit {
        scale,
        by: Point { x: f64::from(x) - window.left, y: f64::from(y) - window.top },
        area: Rect::new(x, y, x.wrapping_add(size[0]), y.wrapping_add(size[1])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_views_draw() {
        for new_picture in [false, true] {
            assert_eq!(wake(true, true, true, new_picture), Wake::Soon);
            assert_eq!(wake(true, false, true, new_picture), Wake::NextFrame);
            assert_eq!(wake(false, true, true, new_picture), Wake::Sleeps);
            assert_eq!(wake(true, false, false, new_picture), Wake::Sleeps);
        }
        assert_eq!([false, true].map(|new| wake(true, true, false, new)), [Wake::Soon, Wake::Sleeps]);
    }

    #[test]
    fn three_clicks_are_one_double_click() {
        let mut clicks = Clicks::default();
        assert_eq!([1000, 1200, 1400, 1600].map(|time| clicks.press(time, 1, 400)), [false, true, false, true]);
        assert!(!clicks.press(1700, 2, 400) && !clicks.press(1800, 1, 400) && !clicks.press(2200, 1, 400));
        // A clock that goes back isn't quick.
        assert!(!clicks.press(2100, 1, 400));
    }

    #[test]
    fn frames_beside_a_place() {
        let begins = |alignment| beside(Place { x: 100, y: 100 }, Place { x: 31, y: 21 }, alignment);
        assert_eq!(begins(0x1 | 0x20), Place { x: 100, y: 100 });
        assert_eq!(begins(0x2 | 0x40), Place { x: 69, y: 79 });
        assert_eq!(begins(0x4 | 0x80), Place { x: 85, y: 90 });
    }

    #[test]
    fn old_pictures_have_smaller_shadows() {
        let frame = Rect::new(100.0, 100.0, 200.0, 200.0);
        let picture = old_picture(&Rect::new(90.0, 80.0, 210.0, 230.0), &frame, &Rect::new(0.0, 0.0, 200.0, 100.0));
        assert_eq!(picture, Rect::new(-5.0, -20.0, 105.0, 130.0));
    }

    #[test]
    fn windows_get_into_places() {
        let window = Rect::new(10.0, 20.0, 210.0, 120.0);
        let place = Rect::new(0, 0, 100, 100);
        assert_eq!(fit(&window, &place, 1), Fit { scale: [0.5; 2], by: Point { x: -10.0, y: 5.0 }, area: Rect::new(0, 25, 100, 75) });
        assert_eq!(fit(&window, &place, 2).area, Rect::new(-50, 0, 150, 100));
        assert_eq!(fit(&window, &place, 0).scale, [0.5, 1.0]);
    }
}
