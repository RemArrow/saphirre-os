// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Input devices: what counts as a keyboard or a touchpad, every setting of theirs with its name in the settings file, and
//! the screen that a touch screen or a tablet belongs to. Whoever calls this talks to libinput.
#![forbid(unsafe_code)]

pub mod kind;
pub mod screen;
pub mod setting;
