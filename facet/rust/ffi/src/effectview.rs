// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_effects::toggle::{self, Status, Toggled};
use facet_effects::view::{self, Clicks, Fit, Wake};
use facet_effects::zoom::Place;
use facet_geometry::Rect;

#[unsafe(no_mangle)]
extern "C" fn facet_toggle_let_go(status: Status, opened: bool, part: f64, threshold: f64) -> Toggled { toggle::let_go(status, opened, part, threshold) }

#[unsafe(no_mangle)]
extern "C" fn facet_toggle_follows(status: Status, opens: bool) -> bool { toggle::follows(status, opens) }

#[unsafe(no_mangle)]
extern "C" fn facet_swipe_back(way: u32) -> u32 { toggle::swipe_back(way) }

#[unsafe(no_mangle)]
extern "C" fn facet_pinch_back(way: u32) -> u32 { toggle::pinch_back(way) }

#[unsafe(no_mangle)]
extern "C" fn facet_effect_wake(is_visible: bool, draws_itself: bool, asks: bool, is_new_picture: bool) -> Wake { view::wake(is_visible, draws_itself, asks, is_new_picture) }

#[unsafe(no_mangle)]
extern "C" fn facet_clicks_press(clicks: &mut Clicks, time: u64, button: u32, interval: u64) -> bool { clicks.press(time, button, interval) }

#[unsafe(no_mangle)]
extern "C" fn facet_effect_beside(at: &Place, size: &Place, alignment: u32) -> Place { view::beside(*at, *size, alignment) }

#[unsafe(no_mangle)]
extern "C" fn facet_effect_old_picture(expanded: &Rect<f64>, frame: &Rect<f64>, old: &Rect<f64>) -> Rect<f64> { view::old_picture(expanded, frame, old) }

#[unsafe(no_mangle)]
extern "C" fn facet_effect_fit(window: &Rect<f64>, place: &Rect<i32>, aspect: u32) -> Fit { view::fit(window, place, aspect) }
