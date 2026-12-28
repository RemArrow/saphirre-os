// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{Out, slice};
use facet_wayland::seat::{self, Buttons, Events, Keys, Step, Turn};

#[unsafe(no_mangle)]
extern "C" fn facet_buttons_new() -> Box<Buttons> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_buttons_free(_: Option<Box<Buttons>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_buttons_change(buttons: &mut Buttons, code: u32, serial: u32, pressed: bool, drag: Option<&u32>) -> Step {
    buttons.change(code, serial, pressed, drag.copied())
}

#[unsafe(no_mangle)]
extern "C" fn facet_buttons_serial(buttons: &Buttons, code: u32) -> u32 { buttons.serial(code) }

#[unsafe(no_mangle)]
extern "C" fn facet_buttons_pressed(buttons: &Buttons, code: u32) -> bool { buttons.pressed(code) }

#[unsafe(no_mangle)]
extern "C" fn facet_buttons_any_pressed(buttons: &Buttons) -> bool { buttons.any_pressed() }

#[unsafe(no_mangle)]
extern "C" fn facet_buttons_holds(buttons: &Buttons, serial: u32) -> bool { buttons.holds(serial) }

#[unsafe(no_mangle)]
extern "C" fn facet_button_code(button: u32) -> u32 { seat::code(button) }

#[unsafe(no_mangle)]
extern "C" fn facet_axis_events(turn: &Turn, version: u32) -> Events { seat::events(turn, version) }

#[unsafe(no_mangle)]
extern "C" fn facet_keys_new() -> Box<Keys> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_keys_free(_: Option<Box<Keys>>) {}

/// # Safety
/// `down` must point to `count` numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_keys_begin(keys: &mut Keys, down: *const u32, count: usize) { keys.begin(unsafe { slice(down, count) }) }

#[unsafe(no_mangle)]
extern "C" fn facet_keys_change(keys: &mut Keys, key: u32, state: u32) -> bool { keys.change(key, state) }

#[unsafe(no_mangle)]
extern "C" fn facet_keys_down(keys: &Keys, count: &mut Out<usize>) -> *const u32 {
    count.write(keys.down().len());
    keys.down().as_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn facet_key_rate(rate: i32, version: u32) -> i32 { seat::key_rate(rate, version) }
