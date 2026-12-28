// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_wayland::clipboard::{self, Purpose};

#[unsafe(no_mangle)]
extern "C" fn facet_clipboard_in_time(serial: u32, last: u32) -> bool { clipboard::in_time(serial, last) }

#[unsafe(no_mangle)]
extern "C" fn facet_clipboard_given(serial: u32, newest: u32) -> u32 { clipboard::given(serial, newest) }

#[unsafe(no_mangle)]
extern "C" fn facet_clipboard_fills(reserve: bool, taken: bool, owner: bool) -> bool { clipboard::fills(reserve, taken, owner) }

#[unsafe(no_mangle)]
extern "C" fn facet_clipboard_purpose(actions: u32, version: u32, window: bool) -> Purpose { clipboard::purpose(actions, version, window) }

#[unsafe(no_mangle)]
extern "C" fn facet_paste_patience(bytes: i64, spent: i64) -> i32 { clipboard::patience(bytes, spent) }
