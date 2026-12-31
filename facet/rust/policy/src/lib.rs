// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Window rules, virtual desktops, focus order, the window switcher, window shortcuts, and what scripts may do.
#![forbid(unsafe_code)]

pub mod asks;
pub mod commands;
pub mod decoration;
pub mod desktops;
pub mod focus;
pub mod layers;
pub mod next;
pub mod permission;
pub mod rules;
pub mod scripts;
pub mod search;
pub mod session;
pub mod shortcut;
pub mod start;
pub mod switcher;
pub mod toplevel;
pub mod x11;
