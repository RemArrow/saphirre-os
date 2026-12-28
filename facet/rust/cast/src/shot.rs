// SPDX-FileCopyrightText: 2010 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A single picture of a window, a screen or a part of the desktop.
use crate::frame::round;
use facet_geometry::Rect;

/// What the other program wants. The pointer doesn't matter here.
pub const DECORATION: u32 = 1;
/// All pixels that the screen has
pub const NATIVE: u32 = 4;
pub const SHADOW: u32 = 8;

/// Which part of the desktop is in the picture, and how large the picture is.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shot {
    pub area: Rect<f64>,
    pub scale: f64,
    pub size: [i32; 2],
}

impl Shot {
    fn new(area: Rect<f64>, scale: f64) -> Self {
        Shot { area, scale, size: [round((area.right - area.left) * scale), round((area.bottom - area.top) * scale)] }
    }

    /// Whether there can be such a picture. OpenGL counts its bytes, four for each pixel, with an i32.
    pub fn fits(&self) -> bool {
        let [width, height] = self.size.map(i64::from);
        self.scale.is_finite() && self.scale > 0.0 && width > 0 && height > 0 && width * height <= i64::from(i32::MAX / 4)
    }
}

/// The part of the desktop that another program asks for, if there is one. It can send any numbers.
pub fn asked(x: i32, y: i32, width: i32, height: i32) -> Option<Rect<i32>> {
    if width <= 0 || height <= 0 { return None; }
    Some(Rect::new(x, y, x.checked_add(width)?, y.checked_add(height)?))
}

pub fn screen(area: Rect<f64>, scale: f64, wishes: u32) -> Shot { Shot::new(area, if wishes & NATIVE != 0 { scale } else { 1.0 }) }

/// The best of all screens counts, wherever the part is, and it's never smaller than the desktop.
pub fn part(area: Rect<i32>, scales: impl Iterator<Item = f64>, wishes: u32) -> Shot {
    Shot::new(area.into(), if wishes & NATIVE != 0 { scales.fold(1.0, f64::max) } else { 1.0 })
}

/// The edges of a window: with its shadow, with its decoration, and only what the program draws itself.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Edges {
    pub all: Rect<f64>,
    pub frame: Rect<f64>,
    pub inside: Rect<f64>,
}

/// Without a decoration around it, programs draw their own, which stays.
pub fn window(edges: &Edges, decorated: bool, scale: f64, wishes: u32) -> Shot {
    let area = match (decorated && wishes & DECORATION == 0, wishes & SHADOW != 0) {
        (true, _) => edges.inside,
        (false, false) => edges.frame,
        (false, true) => edges.all,
    };
    Shot::new(area, scale)
}

/// Whether the shadow is in the picture of a window. Without the decoration, there's nothing it could belong to.
pub fn has_shadow(wishes: u32) -> bool { wishes & DECORATION != 0 && wishes & SHADOW != 0 }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        let area = Rect::new(10.5, 0.0, 1290.5, 720.0);
        assert_eq!(screen(area, 1.5, NATIVE), Shot { area, scale: 1.5, size: [1920, 1080] });
        assert_eq!(screen(area, 1.5, SHADOW).size, [1280, 720]);
        // A screen can be smaller than the desktop, but a part of it is not.
        assert_eq!(screen(area, 0.5, NATIVE).size, [640, 360]);
        let part = |scales: &[f64], wishes| part(Rect::new(-3, 0, 0, 5), scales.iter().copied(), wishes);
        assert_eq!(part(&[0.5], NATIVE).size, [3, 5]);
        assert_eq!(part(&[1.25, 1.5, 1.0], NATIVE).size, [5, 8]);
        assert_eq!(part(&[2.0], 0).scale, 1.0);
        assert_eq!(part(&[f64::NAN], NATIVE).scale, 1.0);
    }

    #[test]
    fn too_large_or_nothing() {
        let shot = |width, height, scale| Shot { area: Rect::default(), scale, size: [width, height] };
        assert!(shot(1, 1, 1.0).fits() && shot(23170, 23170, 2.0).fits() && shot(i32::MAX / 4, 1, 1.0).fits());
        // Its bytes would be 0 again in 32 bits.
        assert!(!shot(32768, 32768, 1.0).fits() && !shot(23171, 23171, 1.0).fits() && !shot(i32::MAX, i32::MAX, 1.0).fits());
        assert!(!shot(0, 5, 1.0).fits() && !shot(5, -1, 1.0).fits() && !shot(-5, -5, 1.0).fits());
        assert!([0.0, -1.0, f64::NAN, f64::INFINITY].iter().all(|scale| !shot(5, 5, *scale).fits()));

        assert_eq!(asked(-3, 4, 10, 1), Some(Rect::new(-3, 4, 7, 5)));
        assert_eq!(asked(i32::MAX - 5, i32::MIN, 5, i32::MAX), Some(Rect::new(i32::MAX - 5, i32::MIN, i32::MAX, -1)));
        for (x, y, width, height) in [(0, 0, 0, 5), (0, 0, 5, -5), (i32::MAX, 0, 1, 1), (0, 1, 1, i32::MAX), (i32::MIN, 0, i32::MIN, 1), (0, 0, i32::MIN, i32::MIN)] {
            assert_eq!(asked(x, y, width, height), None);
        }
    }

    #[test]
    fn windows() {
        let edges = Edges { all: Rect::new(0.0, 0.0, 30.0, 30.0), frame: Rect::new(5.0, 5.0, 25.0, 25.0), inside: Rect::new(6.0, 9.0, 24.0, 24.0) };
        let area = |decorated, wishes| window(&edges, decorated, 2.0, wishes).area;
        assert_eq!(area(true, 0), edges.inside);
        assert_eq!(area(true, SHADOW), edges.inside);
        assert_eq!(area(true, DECORATION), edges.frame);
        assert_eq!(area(true, DECORATION | SHADOW), edges.all);
        assert_eq!(area(false, 0), edges.frame);
        assert_eq!(area(false, SHADOW), edges.all);
        assert_eq!(window(&edges, true, 2.0, 0).size, [36, 30]);
        assert!(has_shadow(DECORATION | SHADOW) && !has_shadow(SHADOW) && !has_shadow(DECORATION));
    }
}
