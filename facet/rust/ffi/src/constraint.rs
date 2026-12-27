// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_wayland::constraint::{self, Refusal};

#[unsafe(no_mangle)]
extern "C" fn facet_constraint_refusal(still: bool, taken: bool, lifetime: u32) -> Refusal { constraint::refusal(still, taken, lifetime) }
