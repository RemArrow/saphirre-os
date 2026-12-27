// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_wayland::drag::{self, Wishes};

#[unsafe(no_mangle)]
extern "C" fn facet_drag_action(wishes: &Wishes) -> u32 { drag::action(wishes) }
