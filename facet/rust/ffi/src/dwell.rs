// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_geometry::Point;
use facet_input::dark::{self, Taps};
use facet_input::dwell::{Dwell, Presses};
use facet_input::filter::Answer;

#[unsafe(no_mangle)]
extern "C" fn facet_dwell_moves(dwell: &mut Dwell, to: &Point, threshold: i32) -> bool { dwell.moves(*to, threshold) }

#[unsafe(no_mangle)]
extern "C" fn facet_dwell_presses(dwell: &Dwell) -> Presses { dwell.presses() }

#[unsafe(no_mangle)]
extern "C" fn facet_dwell_pressed(dwell: &mut Dwell, is_locked: bool) -> bool { dwell.pressed(is_locked) }

#[unsafe(no_mangle)]
extern "C" fn facet_dark_key(is_media: bool, is_wake_up: bool, is_down: bool, is_up: bool) -> Answer { dark::key(is_media, is_wake_up, is_down, is_up) }

#[unsafe(no_mangle)]
extern "C" fn facet_dark_types(keysym: u32, letter: u32) -> bool { dark::types(keysym, letter) }

#[unsafe(no_mangle)]
extern "C" fn facet_dark_down(is_alone: bool, since: i64, is_second: bool, limit: i32) -> Taps { dark::down(is_alone, since, is_second, limit) }

#[unsafe(no_mangle)]
extern "C" fn facet_dark_up(is_last: bool, since: i64, is_second: bool, limit: i32, is_covered: bool) -> Taps { dark::up(is_last, since, is_second, limit, is_covered) }
