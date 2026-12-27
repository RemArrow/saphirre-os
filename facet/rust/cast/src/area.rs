// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Recordings of a part of the desktop, which can be on several screens.
use facet_geometry::Rect;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub place: Rect<i32>,
    /// How often in 1000 seconds.
    pub refresh: u32,
    pub scale: f64,
}

/// The best of what the screens below the area have, so that nothing on them gets lost.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Best {
    pub refresh: u32,
    pub scale: f64,
}

pub fn best(area: &Rect<i32>, screens: &[Screen]) -> Best {
    let below = screens.iter().filter(|screen| screen.place.intersects(area));
    // Never smaller than the desktop. A scale that is not a number doesn't count.
    below.fold(Best { refresh: 0, scale: 1.0 }, |best, screen| Best { refresh: best.refresh.max(screen.refresh), scale: best.scale.max(screen.scale) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_screen_counts() {
        let screens = [
            Screen { place: Rect::new(0, 0, 100, 100), refresh: 60000, scale: 2.0 },
            Screen { place: Rect::new(100, 0, 200, 100), refresh: 144000, scale: 1.25 },
            Screen { place: Rect::new(200, 0, 300, 100), refresh: 30000, scale: 0.5 },
        ];
        assert_eq!(best(&Rect::new(50, 0, 150, 50), &screens), Best { refresh: 144000, scale: 2.0 });
        assert_eq!(best(&Rect::new(100, 0, 150, 50), &screens), Best { refresh: 144000, scale: 1.25 });
        assert_eq!(best(&Rect::new(200, 0, 250, 50), &screens), Best { refresh: 30000, scale: 1.0 });
        assert_eq!(best(&Rect::new(0, 100, 250, 150), &screens), Best { refresh: 0, scale: 1.0 });
        assert_eq!(best(&Rect::default(), &screens), Best { refresh: 0, scale: 1.0 });
    }
}
