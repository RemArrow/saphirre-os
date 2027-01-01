// SPDX-FileCopyrightText: 2007 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2018, 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Windows that step back: dimmed because somebody works with another one, faint while others are pointed out, black while the
//! screens turn off, or as small pictures in the corner. And the glow at an edge of the screen.
use crate::zoom::Place;
use facet_geometry::Rect;

/// What a window is. Several of these can be true.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Kind {
    pub is_active: bool,
    /// It belongs to the same program as the active one.
    pub is_related: bool,
    pub is_panel: bool,
    pub is_desktop: bool,
    pub is_above: bool,
    pub is_full_screen: bool,
    /// A menu, a tooltip or a keyboard on the screen
    pub is_extra: bool,
    /// An old program placed it by itself.
    pub is_unmanaged: bool,
    /// A normal window, a dialog or a toolbox
    pub is_usual: bool,
}

/// What else gets dimmed, and whether windows that belong together stay bright together
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Dimmed {
    pub panels: bool,
    pub desktop: bool,
    pub above: bool,
    pub full_screen: bool,
    pub by_group: bool,
}

pub fn is_dimmed(window: &Kind, dimmed: &Dimmed) -> bool {
    let is_spared = window.is_active || dimmed.by_group && window.is_related
        || window.is_panel && !dimmed.panels || window.is_desktop && !dimmed.desktop
        || window.is_above && !dimmed.above || window.is_full_screen && !dimmed.full_screen
        || window.is_extra || window.is_unmanaged;
    !is_spared && (window.is_usual || window.is_panel || window.is_desktop)
}

/// How dark a window stays while it disappears, so that it doesn't flicker, or less than 0 if nobody has to remember that.
/// `turning` is how far it is on its way to being dimmed, or less than 0 if it isn't on its way.
pub fn last_dim(window: &Kind, dimmed: &Dimmed, turning: f64, strength: f64) -> f64 {
    match () {
        () if turning >= 0.0 => strength * turning,
        () if window.is_active || dimmed.by_group && window.is_related => 0.0,
        () if is_dimmed(window, dimmed) => strength,
        () => -1.0,
    }
}

/// How bright a window is, and how colorful. Nothing is dimmed while an effect has the whole screen, and `turning` is how far
/// that has begun, or less than 0 if it's all there or not there at all.
pub fn brightness(strength: f64, turning: f64, has_whole_screen: bool) -> f64 {
    1.0 - strength * if turning >= 0.0 { 1.0 - turning } else if has_whole_screen { 0.0 } else { 1.0 }
}

/// What becomes of a window when others are pointed out, or it is
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Highlight { Shown, Faint, Back }

pub fn highlight(is_wanted: bool, is_visible: bool) -> Highlight {
    if is_wanted { Highlight::Shown } else if is_visible { Highlight::Faint } else { Highlight::Back }
}

/// How opaque it is before and after that. A hidden window comes out of nothing, and goes back there.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    pub from: f64,
    pub to: f64,
}

pub fn fade(highlight: Highlight, is_wanted: bool, is_hidden: bool, faint: f64) -> Fade {
    let usual = if is_hidden { 0.0 } else { 1.0 };
    match highlight {
        Highlight::Shown => Fade { from: usual, to: 1.0 },
        Highlight::Faint => Fade { from: usual, to: faint },
        Highlight::Back => Fade { from: if is_wanted { 1.0 } else { faint }, to: usual },
    }
}

/// Screens on the way to being off, and back
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Light { On, TurnsOff, Off, TurnsOn }

impl Light {
    pub fn next(self) -> Light {
        match self {
            Light::TurnsOff => Light::Off,
            Light::TurnsOn => Light::On,
            stays => stays,
        }
    }

    /// How opaque a window is then, and how bright. It gets opaque so that nothing shines through while it turns black.
    pub fn look(self, progress: f64, opacity: f64) -> Look {
        let black = |part: f64, brightness| Look { opacity: opacity + (1.0 - opacity) * part, brightness };
        match self {
            Light::On => Look { opacity, brightness: 1.0 },
            Light::TurnsOff => black(progress, 1.0 - progress),
            Light::Off => Look { opacity: opacity * 0.0, brightness: 0.0 },
            Light::TurnsOn => black(1.0 - progress, progress),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub opacity: f64,
    pub brightness: f64,
}

/// The glow at an edge: two ends and what is stretched between them. `along` and `across` belong to the edge.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub first: Place,
    pub between: Rect<i32>,
    pub last: Place,
}

/// `is_far` for the right and the lower edge, where the glow begins at the other side of the picture
pub fn glow(size: Place, is_upright: bool, is_far: bool, ends: [Place; 2], between: Place) -> Glow {
    let turn = |place: Place| if is_upright { Place { x: place.y, y: place.x } } else { place };
    let (size, [first, last], between) = (turn(size), ends.map(turn), turn(between));
    let y = if is_far { size.y - between.y } else { 0 };
    let start_of_last = size.x - last.x;
    let (start, end) = (turn(Place { x: first.x, y }), turn(Place { x: start_of_last, y: y + between.y }));
    Glow { first: turn(Place { x: 0, y }), between: Rect::new(start.x, start.y, end.x, end.y), last: turn(Place { x: start_of_last, y }) }
}

/// A window on the way into the corner
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// Small pictures of windows, one above the other in the corner on the lower right. All of them are made smaller by as much,
/// so that they fit in there and none is wider than allowed.
pub fn thumbnails<'a>(windows: &'a [Size], area: &Rect<f64>, max_width: i32, spacing: i32) -> impl Iterator<Item = Rect<i32>> + use<'a> {
    let height = windows.iter().fold(0, |sum, window| (f64::from(sum) + window.height) as i32);
    let width = windows.iter().fold(0.0, |most: f64, window| if most < window.width { window.width } else { most });
    // The space between them doesn't shrink with them.
    let free = (area.bottom - area.top - f64::from(spacing) * windows.len() as f64).max(0.0);
    let (tall, wide) = (free / f64::from(height), f64::from(max_width) / width);
    let scale = if wide < tall { wide } else { tall };
    let (right, bottom) = (area.right, area.bottom);
    windows.iter().scan(0i32, move |above, window| {
        *above = above.wrapping_add((f64::from(window.height as i32) * scale) as i32).wrapping_add(spacing);
        let (width, height) = ((window.width * scale) as i32, (window.height * scale) as i32);
        let (x, y) = ((right - f64::from(width)) as i32, (bottom - f64::from(*above)) as i32);
        Some(Rect::new(x, y, x.wrapping_add(width), y.wrapping_add(height)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_gets_dark() {
        let (nothing_else, everything) = (Dimmed::default(), Dimmed { panels: true, desktop: true, above: true, full_screen: true, by_group: true });
        let usual = Kind { is_usual: true, ..Default::default() };
        assert!(is_dimmed(&usual, &nothing_else) && !is_dimmed(&Kind { is_active: true, ..usual }, &everything));
        let related = Kind { is_related: true, ..usual };
        assert!(is_dimmed(&related, &nothing_else) && !is_dimmed(&related, &everything));
        for special in [
            Kind { is_panel: true, ..Default::default() }, Kind { is_desktop: true, ..Default::default() },
            Kind { is_above: true, ..usual }, Kind { is_full_screen: true, ..usual },
        ] {
            assert!(!is_dimmed(&special, &nothing_else) && is_dimmed(&special, &everything));
        }
        for never in [Kind { is_extra: true, ..usual }, Kind { is_unmanaged: true, ..usual }, Kind::default()] {
            assert!(!is_dimmed(&never, &everything));
        }
    }

    #[test]
    fn dark_until_the_end() {
        let (usual, dimmed) = (Kind { is_usual: true, ..Default::default() }, Dimmed { by_group: true, ..Default::default() });
        assert_eq!(last_dim(&usual, &dimmed, 0.5, 0.4), 0.2);
        assert_eq!(last_dim(&usual, &dimmed, -1.0, 0.4), 0.4);
        assert_eq!(last_dim(&Kind { is_active: true, ..usual }, &dimmed, -1.0, 0.4), 0.0);
        assert_eq!(last_dim(&Kind { is_related: true, ..usual }, &dimmed, -1.0, 0.4), 0.0);
        assert!(last_dim(&Kind::default(), &dimmed, -1.0, 0.4) < 0.0);
        assert_eq!([(-1.0, false), (-1.0, true), (0.5, true)].map(|(turning, whole)| brightness(0.5, turning, whole)), [0.5, 1.0, 0.75]);
    }

    #[test]
    fn windows_that_are_pointed_out() {
        assert_eq!([(true, true), (true, false), (false, true), (false, false)].map(|(wanted, visible)| highlight(wanted, visible)),
            [Highlight::Shown, Highlight::Shown, Highlight::Faint, Highlight::Back]);
        assert_eq!(fade(Highlight::Shown, true, true, 0.15), Fade { from: 0.0, to: 1.0 });
        assert_eq!(fade(Highlight::Faint, false, false, 0.15), Fade { from: 1.0, to: 0.15 });
        assert_eq!(fade(Highlight::Back, false, false, 0.15), Fade { from: 0.15, to: 1.0 });
        assert_eq!(fade(Highlight::Back, true, true, 0.15), Fade { from: 1.0, to: 0.0 });
    }

    #[test]
    fn screens_turn_off() {
        assert_eq!([Light::On, Light::TurnsOff, Light::Off, Light::TurnsOn].map(Light::next), [Light::On, Light::Off, Light::Off, Light::On]);
        let look = |light: Light, progress| { let Look { opacity, brightness } = light.look(progress, 0.5); (opacity, brightness) };
        assert_eq!([look(Light::On, 0.25), look(Light::Off, 0.25)], [(0.5, 1.0), (0.0, 0.0)]);
        assert_eq!([look(Light::TurnsOff, 0.25), look(Light::TurnsOn, 0.25)], [(0.625, 0.75), (0.875, 0.25)]);
    }

    #[test]
    fn glow_at_every_edge() {
        let at = |x, y| Place { x, y };
        let (ends, between) = ([at(5, 8), at(7, 8)], at(1, 8));
        assert_eq!(glow(at(100, 20), false, false, ends, between), Glow { first: at(0, 0), between: Rect::new(5, 0, 93, 8), last: at(93, 0) });
        assert_eq!(glow(at(100, 20), false, true, ends, between), Glow { first: at(0, 12), between: Rect::new(5, 12, 93, 20), last: at(93, 12) });
        let (ends, between) = ([at(8, 5), at(8, 7)], at(8, 1));
        assert_eq!(glow(at(20, 100), true, true, ends, between), Glow { first: at(12, 0), between: Rect::new(12, 5, 20, 93), last: at(12, 93) });
    }

    #[test]
    fn pictures_in_the_corner() {
        let area = Rect::new(0.0, 0.0, 1000.0, 600.0);
        let windows = [Size { width: 400.0, height: 300.0 }, Size { width: 200.0, height: 200.0 }];
        let places: Vec<_> = thumbnails(&windows, &area, 200, 10).collect();
        assert_eq!(places, [Rect::new(800, 440, 1000, 590), Rect::new(900, 330, 1000, 430)]);
        // Many windows get even smaller.
        let many: Vec<_> = thumbnails(&[windows[0]; 4], &area, 200, 0).collect();
        assert_eq!((many[0], many[3]), (Rect::new(800, 450, 1000, 600), Rect::new(800, 0, 1000, 150)));
        assert_eq!(thumbnails(&[], &area, 200, 10).count(), 0);
        // With space between them they still stay on the screen.
        let tall = [Size { width: 200.0, height: 768.0 }; 2];
        let places: Vec<_> = thumbnails(&tall, &Rect::new(0.0, 0.0, 1024.0, 768.0), 200, 10).collect();
        assert!(places[1].top >= 0 && places[1].bottom < places[0].top, "{places:?}");
    }
}
