// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{room, slice};
use facet_effects::aside::{self, Dimmed, Fade, Glow, Highlight, Kind, Light, Look, Size};
use facet_effects::zoom::Place;
use facet_geometry::Rect;

#[unsafe(no_mangle)]
extern "C" fn facet_dim(window: &Kind, dimmed: &Dimmed) -> bool { aside::is_dimmed(window, dimmed) }

#[unsafe(no_mangle)]
extern "C" fn facet_dim_last(window: &Kind, dimmed: &Dimmed, turning: f64, strength: f64) -> f64 { aside::last_dim(window, dimmed, turning, strength) }

#[unsafe(no_mangle)]
extern "C" fn facet_dim_brightness(strength: f64, turning: f64, has_whole_screen: bool) -> f64 { aside::brightness(strength, turning, has_whole_screen) }

#[unsafe(no_mangle)]
extern "C" fn facet_highlight(is_wanted: bool, is_visible: bool) -> Highlight { aside::highlight(is_wanted, is_visible) }

#[unsafe(no_mangle)]
extern "C" fn facet_highlight_fade(highlight: Highlight, is_wanted: bool, is_hidden: bool, faint: f64) -> Fade { aside::fade(highlight, is_wanted, is_hidden, faint) }

#[unsafe(no_mangle)]
extern "C" fn facet_screen_light_next(light: Light) -> Light { light.next() }

#[unsafe(no_mangle)]
extern "C" fn facet_screen_light_look(light: Light, progress: f64, opacity: f64) -> Look { light.look(progress, opacity) }

#[unsafe(no_mangle)]
extern "C" fn facet_glow(size: &Place, is_upright: bool, is_far: bool, first: &Place, last: &Place, between: &Place) -> Glow {
    aside::glow(*size, is_upright, is_far, [*first, *last], *between)
}

/// # Safety
/// There must be `len` windows, and room for as many places.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_thumbnails(windows: *const Size, len: usize, area: &Rect<f64>, max_width: i32, spacing: i32, places: *mut Rect<i32>) {
    let (windows, places) = unsafe { (slice(windows, len), room(places, len)) };
    for (place, thumbnail) in places.iter_mut().zip(aside::thumbnails(windows, area, max_width, spacing)) {
        place.write(thumbnail);
    }
}
