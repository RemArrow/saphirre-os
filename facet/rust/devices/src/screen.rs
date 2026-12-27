// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen that a touch screen or a tablet belongs to, and where on it something happens.

use facet_geometry::{Point, Rect};

/// A device that is about places on a screen. The texts are empty if nobody chose one.
#[derive(Clone, Copy, Debug)]
pub struct Surface<'a> {
    pub uuid: &'a [u16],
    pub name: &'a [u16],
    /// Fingers touch it, so there has to be a screen below.
    pub touch: bool,
    /// In millimetres.
    pub size: (f64, f64),
}

#[derive(Clone, Copy, Debug)]
pub struct Screen<'a> {
    pub uuid: &'a [u16],
    pub name: &'a [u16],
    /// Built into the computer.
    pub internal: bool,
    pub size: (f64, f64),
}

/// Which screen the device belongs to. A tablet may have none: then it's for the one in use.
pub fn choose(device: &Surface, screens: &[Screen]) -> Option<usize> {
    let find = |fits: &dyn Fn(&Screen) -> bool| screens.iter().position(fits);
    let rounded = |size: (f64, f64)| (size.0.round(), size.1.round());
    // The name depends on where the screen is plugged in, the other one stays
    let chosen = || (!device.uuid.is_empty()).then(|| find(&|screen| screen.uuid == device.uuid)).flatten();
    let named = || (!device.name.is_empty()).then(|| find(&|screen| screen.name == device.name)).flatten();
    let guessed = || {
        let same_size = || find(&|screen| rounded(screen.size) == rounded(device.size));
        same_size().or_else(|| find(&|screen| screen.internal)).or((!screens.is_empty()).then_some(0))
    };
    chosen().or_else(named).or_else(|| if device.touch { guessed() } else { None })
}

/// A screen, to find places on it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    /// How it is turned, as in `OutputTransform::Kind`. Whether the picture is mirrored doesn't matter to devices.
    pub turned: u32,
    /// Width and height before it is turned, in pixels.
    pub mode: [i32; 2],
    /// Where the picture begins, in pixels.
    pub offset: [i32; 2],
    pub scale: f64,
    /// Where it is on the desktop.
    pub area: Rect<f64>,
}

impl Ground {
    /// Where on the desktop something is that a device reports for this pixel. Always on the screen.
    pub fn place(&self, at: Point) -> Point {
        let (width, height) = (f64::from(self.mode[0]), f64::from(self.mode[1]));
        let turned = match self.turned % 4 {
            0 => at,
            1 => Point { x: height - at.y, y: at.x },
            2 => Point { x: width - at.x, y: height - at.y },
            _ => Point { x: at.y, y: width - at.x },
        };
        let place = |at: f64, offset: i32, from: f64, to: f64| {
            let at = (at - f64::from(offset)) / self.scale + from;
            within(at, from, from + (to - from) - 1.0)
        };
        Point {
            x: place(turned.x, self.offset[0], self.area.left, self.area.right),
            y: place(turned.y, self.offset[1], self.area.top, self.area.bottom),
        }
    }
}

/// Unlike `f64::clamp`, this also has an answer for screens that are smaller than a pixel.
fn within(value: f64, least: f64, most: f64) -> f64 {
    if value < least {
        least
    } else if most < value {
        most
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &[u16] = &[1];
    const B: &[u16] = &[2];
    const C: &[u16] = &[3];
    const NONE: &[u16] = &[];
    const FINGER: Surface = Surface { uuid: NONE, name: NONE, touch: true, size: (300.4, 199.6) };
    const PLAIN: Screen = Screen { uuid: A, name: A, internal: false, size: (600.0, 340.0) };

    #[test]
    fn chosen() {
        let screens = [PLAIN, Screen { uuid: B, name: C, ..PLAIN }, Screen { uuid: C, name: B, ..PLAIN }];
        assert_eq!(choose(&Surface { uuid: B, name: A, ..FINGER }, &screens), Some(1));
        assert_eq!(choose(&Surface { uuid: &[9], name: B, ..FINGER }, &screens), Some(2));
        assert_eq!(choose(&Surface { name: C, touch: false, ..FINGER }, &screens), Some(1));
        assert_eq!(choose(&Surface { name: &[9], touch: false, ..FINGER }, &screens), None);
        // Nobody chose a screen without a name
        assert_eq!(choose(&Surface { touch: false, ..FINGER }, &[Screen { uuid: NONE, name: NONE, ..PLAIN }]), None);
    }

    #[test]
    fn guessed() {
        let same = Screen { size: (300.0, 200.0), ..PLAIN };
        let internal = Screen { internal: true, ..PLAIN };
        assert_eq!(choose(&FINGER, &[PLAIN, internal, same]), Some(2));
        assert_eq!(choose(&FINGER, &[PLAIN, internal, internal]), Some(1));
        assert_eq!(choose(&FINGER, &[PLAIN, PLAIN]), Some(0));
        assert_eq!(choose(&FINGER, &[]), None);
        // The first one of that size, even if the one inside the computer has it too
        assert_eq!(choose(&FINGER, &[same, Screen { internal: true, ..same }]), Some(0));
        assert_eq!(choose(&Surface { touch: false, ..FINGER }, &[same]), None);
    }

    const GROUND: Ground = Ground { turned: 0, mode: [1920, 1080], offset: [0, 0], scale: 2.0, area: Rect { left: 100.0, top: 50.0, right: 1060.0, bottom: 590.0 } };
    fn at(ground: Ground, x: f64, y: f64) -> (f64, f64) {
        let place = ground.place(Point { x, y });
        (place.x, place.y)
    }

    #[test]
    fn places() {
        assert_eq!(at(GROUND, 200.0, 100.0), (200.0, 100.0));
        assert_eq!(at(GROUND, -5.0, 5000.0), (100.0, 589.0));
        assert_eq!(at(Ground { turned: 2, ..GROUND }, 1900.0, 1000.0), (110.0, 90.0));
        assert_eq!(at(Ground { turned: 6, offset: [10, 20], ..GROUND }, 1900.0, 1000.0), (105.0, 80.0));
        let upright = Ground { area: Rect { left: 0.0, top: 0.0, right: 540.0, bottom: 960.0 }, ..GROUND };
        assert_eq!(at(Ground { turned: 1, ..upright }, 200.0, 80.0), (500.0, 100.0));
        assert_eq!(at(Ground { turned: 7, ..upright }, 1900.0, 80.0), (40.0, 10.0));
    }

    #[test]
    fn odd_places() {
        let tiny = Ground { area: Rect { left: 5.0, top: 5.0, right: 5.0, bottom: 5.0 }, ..GROUND };
        assert_eq!(at(tiny, 0.0, 0.0), (4.0, 4.0));
        assert_eq!(at(tiny, -10.0, -10.0), (5.0, 5.0));
        assert!(at(GROUND, f64::NAN, 0.0).0.is_nan());
    }
}
