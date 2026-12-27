// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_wayland::drag::{self, Mistake, Wishes};

#[unsafe(no_mangle)]
extern "C" fn facet_drag_action(wishes: &Wishes) -> u32 { drag::action(wishes) }

#[unsafe(no_mangle)]
extern "C" fn facet_drag_known(actions: u32) -> bool { drag::known(actions) }

#[unsafe(no_mangle)]
extern "C" fn facet_drag_mistake(actions: u32, preferred: u32) -> Mistake { drag::mistake(actions, preferred) }

#[unsafe(no_mangle)]
extern "C" fn facet_drag_single(action: u32) -> u32 { drag::single(action) }

#[unsafe(no_mangle)]
extern "C" fn facet_drag_falls(target: bool, accepted: bool, action: u32) -> bool { drag::falls(target, accepted, action) }
