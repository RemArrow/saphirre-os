// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Picks sensible settings for a display that nobody has set up yet, and `store` keeps those of all others. A port of
//! KWin's `outputconfigurationstore.cpp`. Also which screen is next to which, which ones there are and what people call
//! them, and what becomes of windows when one of them comes or goes.
#![forbid(unsafe_code)]
pub mod backlight;
pub mod comeback;
pub mod curve;
pub mod desk;
pub mod edid;
pub mod file;
pub mod held;
pub mod json;
pub mod modes;
pub mod neighbors;
pub mod quirks;
pub mod store;
#[cfg(test)]
mod tests;

use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scan {
    /// Not known, because there are no exact timings.
    Unknown,
    Progressive,
    Interlaced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub width: i32,
    pub height: i32,
    /// In thousandths of a Hertz.
    pub refresh: u32,
    pub scan: Scan,
    /// The display says that this is the best one.
    pub preferred: bool,
    /// Someone made this up, or it is about to go away. It may not work.
    pub doubtful: bool,
}

/// Anything slower is hard to work with.
const USABLE_REFRESH: u32 = 50_000;

impl Mode {
    fn size(&self) -> (i32, i32) { (self.width, self.height) }

    fn by_size_and_speed(&self, other: &Mode) -> Ordering {
        let pixels = |mode: &Mode| i64::from(mode.width) * i64::from(mode.height);
        pixels(self).cmp(&pixels(other)).then(self.refresh.cmp(&other.refresh))
    }

    fn is_super_wide(&self) -> bool {
        let ratio = f64::from(self.width) / f64::from(self.height);
        ratio > 31.0 / 9.0 && ratio < 33.0 / 9.0
    }
}

/// The first one of the best. `Iterator::max_by` would be the last one.
fn best<'a>(modes: impl Iterator<Item = &'a (usize, Mode)>, compare: impl Fn(&Mode, &Mode) -> Ordering) -> Option<&'a (usize, Mode)> {
    modes.reduce(|best, mode| if compare(&best.1, &mode.1) == Ordering::Less { mode } else { best })
}

/// The number of the mode to start with, or nothing if there are no modes at all.
///
/// `native` is the size that the display seems to have, for the case that no mode is preferred.
pub fn choose_mode(modes: &[Mode], native: Option<(i32, i32)>, is_vga: bool) -> Option<usize> {
    let all: Vec<(usize, Mode)> = modes.iter().copied().enumerate().collect();
    let sure: Vec<_> = all.iter().copied().filter(|(_, mode)| !mode.doubtful).collect();
    if sure.is_empty() {
        return best(all.iter(), Mode::by_size_and_speed).map(|mode| mode.0);
    }
    let preferred = best(sure.iter().filter(|(_, mode)| mode.preferred), Mode::by_size_and_speed).map(|mode| mode.1);

    // Interlaced modes might not work if the display prefers another one.
    let unwanted = if preferred.is_some_and(|mode| mode.scan == Scan::Interlaced) { Scan::Progressive } else { Scan::Interlaced };
    let mut candidates: Vec<_> = sure.iter().copied().filter(|(_, mode)| mode.scan != unwanted).collect();
    if candidates.is_empty() {
        candidates = sure;
    }

    // 32:9 displays often prefer a mode that is smaller than they are.
    if preferred.is_none_or(|mode| mode.is_super_wide())
        && let Some(mode) = best(candidates.iter().filter(|(_, mode)| mode.is_super_wide()), Mode::by_size_and_speed)
    {
        return Some(mode.0);
    }

    // Many fast displays prefer 60 Hz for the sake of older computers. Over VGA, only the preferred mode is safe.
    if let Some(size) = preferred.map(|mode| mode.size()).or(native).filter(|_| !is_vga) {
        let fastest = best(candidates.iter().filter(|(_, mode)| mode.size() == size), |a, b| a.refresh.cmp(&b.refresh));
        if let Some(mode) = fastest.filter(|(_, mode)| mode.refresh >= USABLE_REFRESH) {
            return Some(mode.0);
        }
    }

    // Better a smaller picture than one that crawls.
    let usable = candidates.iter().filter(|(_, mode)| mode.refresh >= USABLE_REFRESH);
    best(usable, Mode::by_size_and_speed).or_else(|| best(candidates.iter(), Mode::by_size_and_speed)).map(|mode| mode.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Built into a computer with a lid.
    Laptop,
    /// Built into something without one.
    Handheld,
    External,
}

/// How much to enlarge everything, for a picture of `pixels` on a display of `size` millimeters.
pub fn choose_scale(pixels: (i32, i32), size: (i32, i32), place: Place) -> f64 {
    if size.0 < 3 || size.1 < 3 {
        // No display is that small. They just don't know their size.
        return 1.0;
    }
    // The closer a display is to the eyes, the smaller things can be. After scaling, some room has to be left, too.
    let (dpi, room) = match place {
        Place::Laptop => (125.0, 800.0),
        // Tablets are held further away than phones.
        Place::Handheld if size.0.min(size.1) > 90 => (130.0, 720.0),
        Place::Handheld => (150.0, 360.0),
        // Most likely a TV on the other side of the room. This gives 200 % for 77 inches in 4K. Only the height counts,
        // because very wide displays for desks exist.
        Place::External if size.1 > 500 => (30.5, 800.0),
        Place::External => (96.0, 800.0),
    };
    let fitting = |pixels: i32, millimeters: i32| {
        let most = (f64::from(pixels) / room).clamp(1.0, 3.0);
        (f64::from(pixels) / (f64::from(millimeters) / 25.4) / dpi).clamp(1.0, most)
    };
    let scale = (20.0 * fitting(pixels.0, size.0).min(fitting(pixels.1, size.1))).round() / 20.0;
    // Slightly more than 1 is only blurry, and whole numbers look best.
    if scale < 1.2 {
        1.0
    } else if (scale.round() - scale).abs() < 0.06 {
        scale.round()
    } else {
        scale
    }
}

/// A display as a setup wants it. The texts are in UTF-16.
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a> {
    pub uuid: &'a [u16],
    /// The uuid of the display whose picture it should show, if any
    pub source: &'a [u16],
    /// The one that the user has set.
    pub scale: f64,
    /// In pixels, as people see it.
    pub size: (i32, i32),
    pub enabled: bool,
}

/// How large everything is on each display that is switched on, and how far to move the picture. Those that show the one of another
/// display fit it in, and the user's scale counts for the others.
pub fn mirrors(displays: &[Shown]) -> Vec<Option<(f64, (i32, i32))>> {
    let one = |(i, display): (usize, &Shown)| {
        let source = displays.iter().enumerate().find(|(other, source)| *other != i && source.enabled && source.uuid == display.source);
        display.enabled.then(|| match source {
            Some((_, source)) if !display.source.is_empty() => mirror(source.size, source.scale, display.size),
            _ => (display.scale, (0, 0)),
        })
    };
    displays.iter().enumerate().map(one).collect()
}

/// How to show one display's picture on another: the scale, and how far to move it so that it is in the middle.
fn mirror(source: (i32, i32), source_scale: f64, target: (i32, i32)) -> (f64, (i32, i32)) {
    let factor = (f64::from(target.0) / f64::from(source.0)).min(f64::from(target.1) / f64::from(source.1));
    let scale = factor * source_scale;
    let offset = |source: i32, target: i32| {
        let used = (f64::from(source) / source_scale * scale).round() as i32;
        (f64::from(target - used) / 2.0).round() as i32
    };
    (scale, (offset(source.0, target.0), offset(source.1, target.1)))
}
