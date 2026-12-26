// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_geometry::{Margins, Point, Rect};
use facet_placement::drag::Size;
use facet_placement::limits::{self, Permission, Reasons, Wish};

#[unsafe(no_mangle)]
extern "C" fn facet_limits_allowed(wish: &Size, least: &Size, most: &Size) -> Size { limits::allowed(*wish, *least, *most) }

#[unsafe(no_mangle)]
extern "C" fn facet_limits_allowed_x11(wish: &Size, least: &Size, most: &Size, borders: Option<&Size>) -> Size {
    limits::allowed_x11(*wish, *least, *most, borders.copied())
}

#[unsafe(no_mangle)]
extern "C" fn facet_limits_fitting(wish: &Size, area: &Rect<f64>) -> Size { limits::fitting(*wish, area) }

#[unsafe(no_mangle)]
extern "C" fn facet_limits_resized(window: &Rect<f64>, to: &Size, gravity: u32) -> Rect<f64> { limits::resized(window, *to, gravity) }

#[unsafe(no_mangle)]
extern "C" fn facet_limits_shift(frame: &Margins<i32>, gravity: u32, scale: f64) -> Point { limits::shift(frame, gravity, scale) }

#[unsafe(no_mangle)]
extern "C" fn facet_wish_permit(reasons: &Reasons, about: u32) -> Permission { reasons.permit(about) }

#[unsafe(no_mangle)]
extern "C" fn facet_wish_place(wish: &Wish, now: &Point, shift: &Point) -> Point { wish.place(*now, *shift) }

#[unsafe(no_mangle)]
extern "C" fn facet_wish_size(wish: &Wish, now: &Size) -> Size { wish.size(*now) }
