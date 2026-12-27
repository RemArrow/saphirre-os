// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_wayland::picture::{self, Cut, Shown};

#[unsafe(no_mangle)]
extern "C" fn facet_picture_source(x: i32, y: i32, width: i32, height: i32) -> Cut { picture::source([x, y, width, height]) }

#[unsafe(no_mangle)]
extern "C" fn facet_picture_destination(width: i32, height: i32) -> Cut { picture::destination(width, height) }

#[unsafe(no_mangle)]
extern "C" fn facet_picture_shown(nanoseconds: i64, mode: u32, straight: bool) -> Shown { picture::shown(nanoseconds, mode, straight) }

#[unsafe(no_mangle)]
extern "C" fn facet_picture_refresh(nanoseconds: i64, mode: u32, version: i32) -> u32 { picture::refresh(nanoseconds, mode, version) }
