// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Rect;

/// Where the picture of a window goes in an item. The frame is as large as it can be, in the middle, and `visible`, the
/// frame with its shadow, reaches out of it.
pub fn thumbnail(frame: &Rect<f64>, visible: &Rect<f64>, item: &Rect<f64>) -> Rect<f64> {
    let size = |r: &Rect<f64>| (r.right - r.left, r.bottom - r.top);
    let ((frame_width, frame_height), (item_width, item_height)) = (size(frame), size(item));
    // A frame without a width or a height has no picture, and nothing to divide by.
    if frame_width == 0.0 || frame_height == 0.0 {
        return Rect::default();
    }
    // As QSizeF::scaled does it.
    let width = item_height * frame_width / frame_height;
    let (width, height) = if width <= item_width {
        (width, item_height)
    } else {
        (item_width, item_width * frame_height / frame_width)
    };
    let (across, down) = (width / frame_width, height / frame_height);
    let (left, top) = (item.left + (item_width - width) / 2.0, item.top + (item_height - height) / 2.0);
    let (right, bottom) = (left + size(visible).0 * across, top + size(visible).1 * down);
    // First in the middle, and then to the side: the order counts for the last digit.
    let (x, y) = (left + (visible.left - frame.left) * across, top + (visible.top - frame.top) * down);
    Rect::new(x, y, right + (x - left), bottom + (y - top))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_keep_their_shape() {
        let frame = Rect::new(100.0, 100.0, 300.0, 200.0);
        let item = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(thumbnail(&frame, &frame, &item), Rect::new(0.0, 25.0, 100.0, 75.0));
        let shadow = Rect::new(80.0, 90.0, 320.0, 230.0);
        assert_eq!(thumbnail(&frame, &shadow, &item), Rect::new(-10.0, 20.0, 110.0, 90.0));
        let high = Rect::new(0.0, 0.0, 50.0, 100.0);
        assert_eq!(thumbnail(&high, &high, &item), Rect::new(25.0, 0.0, 75.0, 100.0));
        for nothing in [Rect::new(5.0, 5.0, 5.0, 9.0), Rect::new(5.0, 5.0, 9.0, 5.0), Rect::default()] {
            assert_eq!(thumbnail(&nothing, &shadow, &item), Rect::default());
        }
    }
}
