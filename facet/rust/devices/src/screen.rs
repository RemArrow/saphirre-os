// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen that a touch screen or a tablet belongs to, and where on it something happens.

use facet_geometry::{Point, Rect, Transform};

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
    /// The desktop is on it. A screen can also be there and off.
    pub used: bool,
    pub size: (f64, f64),
}

/// Which screen the device belongs to. A tablet may have none: then it's for the one in use. Whoever chose a screen that is off
/// gets it anyway, because the device is still that one's when it goes on again.
pub fn choose(device: &Surface, screens: &[Screen]) -> Option<usize> {
    let find = |fits: &dyn Fn(&Screen) -> bool| screens.iter().position(fits);
    // The name depends on where the screen is plugged in, the other one stays
    let chosen = || (!device.uuid.is_empty()).then(|| find(&|screen| screen.uuid == device.uuid)).flatten();
    let named = || (!device.name.is_empty()).then(|| find(&|screen| screen.name == device.name)).flatten();
    chosen().or_else(named).or_else(|| if device.touch { guess(device.size, screens) } else { None })
}

/// The screen that most likely lies below fingers: one of the same size, or the one inside the computer.
fn guess(size: (f64, f64), screens: &[Screen]) -> Option<usize> {
    // Nobody touches a screen that is off. At first, the desktop is on none of them.
    let is_desktop_there = screens.iter().any(|screen| screen.used);
    let find = |fits: &dyn Fn(&Screen) -> bool| screens.iter().position(|screen| (screen.used || !is_desktop_there) && fits(screen));
    let rounded = |size: (f64, f64)| (size.0.round(), size.1.round());
    let same_size = |screen: &Screen| rounded(screen.size) == rounded(size);
    let internal = find(&|screen| screen.internal);
    internal.filter(|&at| same_size(&screens[at])).or_else(|| find(&same_size)).or(internal).or_else(|| find(&|_| true))
}

/// A screen, to find places on it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    /// How it is turned, and whether the picture is mirrored, as in `OutputTransform::Kind`.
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
        // The transform leads from the desktop to the pixels
        let (x, y) = Transform::ALL[(self.turned % 8) as usize].inverted().point((at.x, at.y), (width, height));
        let place = |at: f64, offset: i32, from: f64, to: f64| {
            let at = (at - f64::from(offset)) / self.scale + from;
            within(at, from, from + (to - from) - 1.0)
        };
        Point {
            x: place(x, self.offset[0], self.area.left, self.area.right),
            y: place(y, self.offset[1], self.area.top, self.area.bottom),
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
    const PLAIN: Screen = Screen { uuid: A, name: A, internal: false, used: true, size: (600.0, 340.0) };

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
        assert_eq!(choose(&FINGER, &[same, Screen { internal: true, ..same }]), Some(1));
        assert_eq!(choose(&FINGER, &[PLAIN, same, same]), Some(1));
        assert_eq!(choose(&Surface { touch: false, ..FINGER }, &[same]), None);
    }

    #[test]
    fn screens_that_are_off() {
        let off = |screen: Screen<'static>| Screen { used: false, ..screen };
        let same = Screen { size: (300.0, 200.0), ..PLAIN };
        let internal = Screen { internal: true, ..PLAIN };
        assert_eq!(choose(&FINGER, &[off(same), off(internal), PLAIN]), Some(2));
        assert_eq!(choose(&FINGER, &[off(same), PLAIN, internal]), Some(2));
        // Before the desktop is there, it's the same as with all of them
        assert_eq!(choose(&FINGER, &[off(PLAIN), off(internal), off(same)]), Some(2));
        // Somebody chose it
        for touch in [true, false] {
            assert_eq!(choose(&Surface { uuid: B, touch, ..FINGER }, &[PLAIN, off(Screen { uuid: B, ..PLAIN })]), Some(1));
            assert_eq!(choose(&Surface { name: B, touch, ..FINGER }, &[PLAIN, off(Screen { name: B, ..PLAIN })]), Some(1));
        }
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
        assert_eq!(at(Ground { turned: 2, offset: [10, 20], ..GROUND }, 1900.0, 1000.0), (105.0, 80.0));
        let upright = Ground { area: Rect { left: 0.0, top: 0.0, right: 540.0, bottom: 960.0 }, ..GROUND };
        assert_eq!(at(Ground { turned: 1, ..upright }, 200.0, 80.0), (500.0, 100.0));
        assert_eq!(at(Ground { turned: 3, ..upright }, 1900.0, 80.0), (40.0, 10.0));
    }

    #[test]
    fn mirrored_and_back() {
        for (turned, transform) in Transform::ALL.into_iter().enumerate() {
            let mode = (1920.0, 1080.0);
            let (right, bottom) = transform.size(mode);
            let ground = Ground { turned: turned as u32, scale: 1.0, area: Rect { left: 0.0, top: 0.0, right, bottom }, ..GROUND };
            for spot in [(200.0, 80.0), (1000.0, 700.0), (13.0, 900.0)] {
                // Where the picture has this spot is where the finger is
                let (x, y) = transform.point(spot, (right, bottom));
                assert_eq!(at(ground, x, y), spot, "{transform:?}");
            }
        }
        assert_eq!(at(Ground { turned: 4, ..GROUND }, 200.0, 100.0), (960.0, 100.0));
    }

    #[test]
    fn odd_places() {
        let tiny = Ground { area: Rect { left: 5.0, top: 5.0, right: 5.0, bottom: 5.0 }, ..GROUND };
        assert_eq!(at(tiny, 0.0, 0.0), (4.0, 4.0));
        assert_eq!(at(tiny, -10.0, -10.0), (5.0, 5.0));
        assert!(at(GROUND, f64::NAN, 0.0).0.is_nan());
    }
}
