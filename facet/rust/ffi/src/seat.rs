// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_wayland::seat::{self, Buttons, Events, Step, Turn};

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
