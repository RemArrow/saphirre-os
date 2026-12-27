// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keyboard decisions. The caller supplies clocks and input events.
#![forbid(unsafe_code)]

pub mod access;
pub mod gamepad;
pub mod mouse;
pub mod rebinds;
pub mod symbols;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum State {
    Released,
    Pressed,
    Repeated,
}

// Modifier bits as in Xkb::Modifier.
pub const SHIFT: u32 = 1;
pub const CONTROL: u32 = 4;
pub const ALT: u32 = 8;
pub const META: u32 = 64;
pub const ALT_GR: u32 = 128;
