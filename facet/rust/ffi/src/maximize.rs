// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_geometry::Rect;
use facet_placement::drag::Size;
use facet_placement::maximize::{self, Oversize, Step};

#[unsafe(no_mangle)]
extern "C" fn facet_maximize_mix(free: &Rect<f64>, held: &Rect<f64>, directions: u8) -> Rect<f64> { maximize::mix(free, held, directions) }

#[unsafe(no_mangle)]
extern "C" fn facet_maximize_wayland(window: &Rect<f64>, area: &Rect<f64>, saved: &Rect<f64>, least: &Size, old: u8, new: u8) -> Rect<f64> {
    maximize::wayland(window, area, saved, *least, old, new)
}

#[unsafe(no_mangle)]
extern "C" fn facet_maximize_x11(window: &Rect<f64>, wanted: &Rect<f64>, area: &Rect<f64>, saved: &Rect<f64>, old: u8, new: u8) -> Step {
    maximize::x11(window, wanted, area, saved, old, new)
}

#[unsafe(no_mangle)]
extern "C" fn facet_maximize_oversize(window: &Size, inside: &Size, area: &Size, screen: &Size, all: &Size, asked: u8) -> Oversize {
    maximize::oversize(*window, *inside, *area, *screen, *all, asked)
}
