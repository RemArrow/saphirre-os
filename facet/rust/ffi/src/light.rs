// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_timing::Mode;
use facet_timing::light::{self, Headroom, Light, Policy, Shine};

#[unsafe(no_mangle)]
extern "C" fn facet_light_next(light: &Light) -> Shine { light.next() }

#[unsafe(no_mangle)]
extern "C" fn facet_light_can_boost(light: &Light) -> bool { light.can_boost() }

#[unsafe(no_mangle)]
extern "C" fn facet_light_boost(light: &Light, wish: f64, most: f64, now: f64, frame: i64) -> Headroom { light.boost(wish, most, now, frame) }

#[unsafe(no_mangle)]
extern "C" fn facet_light_unfinished(light: &Light, shown: &Shine, headroom: &Headroom) -> bool { light.unfinished(*shown, *headroom) }

#[unsafe(no_mangle)]
extern "C" fn facet_frame_mode(can_wait: bool, policy: i32, asked: bool, tears: bool) -> Mode { Mode::choose(can_wait, Policy::new(policy), asked, tears) }

#[unsafe(no_mangle)]
extern "C" fn facet_cursor_delay(slowest: u32) -> i64 { light::cursor_delay(slowest) }
