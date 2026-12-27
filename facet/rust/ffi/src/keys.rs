// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Out;
use facet_keys::State;
use facet_keys::access::{Bells, BounceKeys, Changes, Filtered, SlowKeys, StickyConfig, StickyKeys};
use facet_keys::mouse::{Action, Motion, MouseKeys};
use facet_keys::symbols;

#[unsafe(no_mangle)]
extern "C" fn facet_bounce_new() -> Box<BounceKeys> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_bounce_free(_keys: Option<Box<BounceKeys>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_bounce_clear(keys: &mut BounceKeys) { keys.clear(); }

#[unsafe(no_mangle)]
extern "C" fn facet_bounce_filter(keys: &mut BounceKeys, key: i32, state: State, time: i64, delay: i32) -> bool { keys.filter(key, state, time, delay) }

#[unsafe(no_mangle)]
extern "C" fn facet_slow_new() -> Box<SlowKeys> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_slow_free(_keys: Option<Box<SlowKeys>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_slow_clear(keys: &mut SlowKeys) { keys.clear(); }

#[unsafe(no_mangle)]
extern "C" fn facet_slow_filter(keys: &mut SlowKeys, key: i32, state: State, now: i64, delay: i32, bells: Bells) -> Filtered {
    keys.filter(key, state, now, delay, bells)
}

#[unsafe(no_mangle)]
extern "C" fn facet_sticky_configure(keys: &mut StickyKeys, config: StickyConfig, enabled: bool) -> Changes { keys.configure(config, enabled) }

#[unsafe(no_mangle)]
extern "C" fn facet_sticky_key(keys: &mut StickyKeys, modifier: u32, state: State) -> Changes { keys.key(modifier, state) }

#[unsafe(no_mangle)]
extern "C" fn facet_sticky_unlatch(keys: &mut StickyKeys) -> u32 { keys.unlatch() }

#[unsafe(no_mangle)]
extern "C" fn facet_mouse_configure(keys: &mut MouseKeys, enabled: bool, steps_to_max: i32, curve: i32, max_speed: i32) {
    keys.configure(enabled, steps_to_max, curve, max_speed);
}

#[unsafe(no_mangle)]
extern "C" fn facet_mouse_key(keys: &mut MouseKeys, scan: u32, state: State) -> Action { keys.key(scan, state) }

#[unsafe(no_mangle)]
extern "C" fn facet_mouse_motion(keys: &mut MouseKeys, repeat: bool) -> Motion { keys.motion(repeat) }

/// Returns how many symbols there are for this key of Qt's.
#[unsafe(no_mangle)]
extern "C" fn facet_key_symbols(key: u32, on_keypad: bool, with_shift: bool, all: &mut [Out<u32>; symbols::MOST]) -> usize {
    all.iter_mut().zip(symbols::symbols(key, on_keypad, with_shift)).map(|(place, symbol)| place.write(symbol)).count()
}
