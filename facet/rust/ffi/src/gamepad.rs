// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Out;
use facet_keys::gamepad::{Answer, Gamepad, Range};
use facet_keys::rebinds::Codes;

#[unsafe(no_mangle)]
extern "C" fn facet_gamepad_new(ranges: &[Range; 4]) -> Box<Gamepad> { Box::new(Gamepad::new(*ranges)) }

#[unsafe(no_mangle)]
extern "C" fn facet_gamepad_free(_pad: Option<Box<Gamepad>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_gamepad_event(pad: &mut Gamepad, kind: u16, code: u16, value: i32, most: i32) -> Answer { pad.event(kind, code, value, most) }

#[unsafe(no_mangle)]
extern "C" fn facet_gamepad_hold(pad: &mut Gamepad, code: u16, codes: &Codes) { pad.hold(code, *codes); }

#[unsafe(no_mangle)]
extern "C" fn facet_gamepad_let_go(pad: &mut Gamepad, answer: &mut Out<Answer>) -> bool { pad.let_go().map(|next| answer.write(next)).is_some() }

#[unsafe(no_mangle)]
extern "C" fn facet_gamepad_step(pad: &Gamepad, step: &mut [f64; 2]) { *step = pad.step(); }
