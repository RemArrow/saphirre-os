// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_edges::{Border, Uses};

#[unsafe(no_mangle)]
extern "C" fn facet_edge_ready(uses: &Uses) -> bool { uses.ready() }

#[unsafe(no_mangle)]
extern "C" fn facet_edge_switches(border: Border, beside: bool, above: bool) -> bool { border.switches(beside, above) }
