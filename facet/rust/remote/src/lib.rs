// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Input that comes from other programs (remote control of the desktop), and input that goes to them (one mouse and keyboard
//! for several computers). Both go through libei, which has devices like a real seat.
//!
//! Nothing here talks to libei. It says which devices a program gets, what they have pressed, what an event becomes and when
//! the mouse pointer leaves for another computer.
#![forbid(unsafe_code)]

pub mod barrier;
pub mod device;
pub mod held;
pub mod scroll;
pub mod symbol;
