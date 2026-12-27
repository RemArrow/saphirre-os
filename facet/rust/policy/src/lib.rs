// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Window rules, virtual desktops, focus order, the window switcher and window shortcuts.
#![forbid(unsafe_code)]

pub mod commands;
pub mod decoration;
pub mod desktops;
pub mod focus;
pub mod layers;
pub mod permission;
pub mod rules;
pub mod scripts;
pub mod shortcut;
pub mod switcher;
pub mod x11;
