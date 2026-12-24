// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_effects::night;

#[unsafe(no_mangle)]
extern "C" fn facet_night_limit(kelvin: i64) -> i32 { night::limit(kelvin) }

#[unsafe(no_mangle)]
extern "C" fn facet_night_step(current: i32, target: i32) -> i32 { night::step(current, target) }

#[unsafe(no_mangle)]
extern "C" fn facet_night_quick(current: i32, target: i32, preview: bool) -> i32 { night::quick(current, target, preview) }

#[unsafe(no_mangle)]
extern "C" fn facet_night_slow(current: i32, target: i32, remaining: i64) -> i32 { night::slow(current, target, remaining) }

#[unsafe(no_mangle)]
extern "C" fn facet_night_daylight(started: bool, morning: bool, next_started: bool, next_morning: bool) -> bool { night::daylight(started, morning, next_started, next_morning) }

#[unsafe(no_mangle)]
extern "C" fn facet_night_target(day: i32, night: i32, constant: bool, daylight: bool) -> i32 { night::target(day, night, constant, daylight) }

#[unsafe(no_mangle)]
extern "C" fn facet_night_temperature(day: i32, night: i32, running: bool, constant: bool, daylight: bool, elapsed: i64, duration: i64) -> i32 { night::temperature(day, night, running, constant, daylight, elapsed, duration) }
