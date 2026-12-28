// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use facet_edges::{Border, Settings, Use, Uses};

#[unsafe(no_mangle)]
extern "C" fn facet_edge_ready(uses: &Uses) -> bool { uses.ready() }

#[unsafe(no_mangle)]
extern "C" fn facet_edge_switches(border: Border, beside: bool, above: bool) -> bool { border.switches(beside, above) }

#[unsafe(no_mangle)]
extern "C" fn facet_edge_use(held: bool, resizing: bool, with_windows: bool, panel: bool) -> Use { facet_edges::purpose(held, resizing, with_windows, panel) }

#[unsafe(no_mangle)]
extern "C" fn facet_edge_touchable(border: Border, blocked: bool, used: bool, action: i32) -> bool { border.touchable(blocked, used, action) }

#[unsafe(no_mangle)]
extern "C" fn facet_edge_swipe(border: Border) -> i32 { border.swipe() }

#[unsafe(no_mangle)]
extern "C" fn facet_edge_settings(settings: &mut Settings, delay: i32, cooldown: i32, desktops: i32) { settings.read(delay, cooldown, desktops) }

/// # Safety
/// `name` must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_edge_action(name: Utf16) -> i32 { facet_edges::action(unsafe { name.letters() }) }
