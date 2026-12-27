// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_geometry::Point;
use facet_placement::frame::{self, Key};
use facet_placement::Gravity;
use facet_policy::layers::{Layer, Window};

#[unsafe(no_mangle)]
extern "C" fn facet_window_layer(window: &Window) -> Layer { window.layer() }

#[unsafe(no_mangle)]
extern "C" fn facet_frame_held(section: u32) -> Gravity { frame::held(section) }

#[unsafe(no_mangle)]
extern "C" fn facet_frame_pointer(gravity: Gravity, moving: bool) -> i32 { frame::pointer(gravity, moving) }

#[unsafe(no_mangle)]
extern "C" fn facet_frame_key(key: u32, control: bool, alt: bool, at: &mut Point) -> Key { frame::key(key, control, alt, at) }
