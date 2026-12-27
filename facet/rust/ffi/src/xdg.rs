// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_wayland::commit::Size;
use facet_wayland::xdg::{self, Conflict, Numbers, Step};

/// Unknown numbers come out as `u32::MAX`.
fn known(number: Option<u32>) -> u32 { number.unwrap_or(u32::MAX) }

#[unsafe(no_mangle)]
extern "C" fn facet_xdg_edges(number: u32) -> u32 { known(xdg::edges(number)) }

#[unsafe(no_mangle)]
extern "C" fn facet_xdg_gravity(edge: u32) -> u32 { known(xdg::gravity(edge)) }

#[unsafe(no_mangle)]
extern "C" fn facet_xdg_states(flags: u32, version: u32) -> Numbers { xdg::states(flags, version) }

#[unsafe(no_mangle)]
extern "C" fn facet_xdg_capabilities(flags: u32) -> Numbers { xdg::capabilities(flags) }

#[unsafe(no_mangle)]
extern "C" fn facet_xdg_step(picture: bool, configured: bool, had_picture: bool) -> Step { xdg::step(picture, configured, had_picture) }

#[unsafe(no_mangle)]
extern "C" fn facet_xdg_conflict(min: &Size, max: &Size) -> Conflict { xdg::conflict(*min, *max) }
