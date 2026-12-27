// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The displays that make up the desk: which ones have a part of their own, what people call them, and where a place is.
use facet_geometry::{Rect, max, min};

/// A display that is plugged in. Its texts are in UTF-16, as Qt has them.
#[derive(Clone, Copy, Default)]
pub struct Plugged<'a> {
    pub uuid: &'a [u16],
    /// The uuid of the display whose picture it shows, too.
    pub source: &'a [u16],
    pub maker: &'a [u16],
    pub model: &'a [u16],
    pub serial: &'a [u16],
    pub enabled: bool,
    /// Not for windows, such as a headset
    pub special: bool,
    pub internal: bool,
}

impl Plugged<'_> {
    fn is_same_model(&self, other: &Self) -> bool { self.maker == other.maker && self.model == other.model }
}

/// The numbers of the displays that have windows of their own. One that only repeats another one's picture has none.
pub fn with_windows(displays: &[Plugged]) -> impl Iterator<Item = usize> {
    let repeats = |display: &Plugged| displays.iter().find(|other| other.uuid == display.source).is_some_and(|other| other.enabled);
    (0..displays.len()).filter(move |&i| displays[i].enabled && !displays[i].special && !repeats(&displays[i]))
}

/// What it takes to tell a display from the others.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name {
    BuiltIn,
    Connector,
    Model,
    ModelAndConnector,
    ModelAndSerial,
}

pub fn name(displays: &[Plugged], which: usize) -> Name {
    let Some(display) = displays.get(which) else { return Name::Connector };
    let mut same = displays.iter().enumerate().filter(|(i, other)| *i != which && other.is_same_model(display)).map(|(_, other)| other);
    if display.internal && displays.iter().filter(|other| other.internal).count() == 1 {
        Name::BuiltIn
    } else if display.maker.is_empty() || display.model.is_empty() {
        Name::Connector
    } else if same.clone().any(|other| other.serial == display.serial) {
        // Cheap displays all have the same serial number.
        Name::ModelAndConnector
    } else if !display.serial.is_empty() && same.next().is_some() {
        Name::ModelAndSerial
    } else {
        Name::Model
    }
}

/// The number of the screen at a place, or of the one that is closest to it.
pub fn screen_at(screens: &[Rect<i32>], x: f64, y: f64) -> Option<usize> {
    // The last pixel of a screen is as close as it gets from the right or from below.
    let away = |at: f64, start: i32, end: i32| min(max(at, start.into()), f64::from(end) - 1.0) - at;
    let distance = |screen: &Rect<i32>| {
        let (x, y) = (away(x, screen.left, screen.right), away(y, screen.top, screen.bottom));
        x * x + y * y
    };
    let mut screens = screens.iter().map(distance).enumerate();
    let first = screens.next()?;
    Some(screens.fold(first, |best, screen| if screen.1 < best.1 { screen } else { best }).0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: Plugged = Plugged { uuid: &[1], source: &[], maker: &[7], model: &[8], serial: &[9], enabled: true, special: false, internal: false };

    #[test]
    fn a_repeated_picture_has_no_windows() {
        let copy = Plugged { uuid: &[2], source: &[1], ..DISPLAY };
        let own = |displays: &[Plugged]| with_windows(displays).collect::<Vec<_>>();
        assert_eq!(own(&[copy, DISPLAY, Plugged { special: true, ..DISPLAY }]), [1]);
        // The one that it repeats is off, or not there at all.
        assert_eq!(own(&[Plugged { enabled: false, ..DISPLAY }, copy]), [1]);
        assert_eq!(own(&[copy]), [0]);
        // It repeats itself.
        assert_eq!(own(&[Plugged { source: &[1], ..DISPLAY }]), []);
    }

    #[test]
    fn names_only_say_what_is_needed() {
        let names = |displays: &[Plugged]| (0..displays.len()).map(|i| name(displays, i)).collect::<Vec<_>>();
        let (laptop, unknown) = (Plugged { internal: true, ..DISPLAY }, Plugged { model: &[], ..DISPLAY });
        assert_eq!(names(&[laptop, unknown, Plugged { model: &[5], ..DISPLAY }]), [Name::BuiltIn, Name::Connector, Name::Model]);
        assert_eq!(names(&[laptop, laptop]), [Name::ModelAndConnector; 2]);
        let (other, none) = (Plugged { serial: &[10], ..DISPLAY }, Plugged { serial: &[], ..DISPLAY });
        assert_eq!(names(&[DISPLAY, other, none]), [Name::ModelAndSerial, Name::ModelAndSerial, Name::Model]);
        assert_eq!(names(&[DISPLAY, other, other]), [Name::ModelAndSerial, Name::ModelAndConnector, Name::ModelAndConnector]);
        assert_eq!(name(&[], 0), Name::Connector);
    }

    #[test]
    fn the_closest_screen() {
        let screens = [Rect::new(0, 0, 100, 100), Rect::new(100, 0, 200, 50)];
        assert_eq!(screen_at(&screens, 99.0, 20.0), Some(0));
        assert_eq!(screen_at(&screens, 100.0, 20.0), Some(1));
        // Between the last pixel of the one and the first of the other
        assert_eq!(screen_at(&screens, 99.6, 20.0), Some(1));
        assert_eq!(screen_at(&screens, 99.5, 20.0), Some(0));
        assert_eq!(screen_at(&screens, 150.0, 90.0), Some(1));
        assert_eq!(screen_at(&screens, 1e9, 1e9), Some(1));
        assert_eq!(screen_at(&screens, f64::NAN, 0.0), Some(0));
        assert_eq!(screen_at(&[], 0.0, 0.0), None);
        assert_eq!(screen_at(&[Rect::default()], 5.0, 5.0), Some(0));
    }
}
