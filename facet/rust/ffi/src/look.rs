// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_input::look::{self, Scene, Scroll, Shape, Source};

#[unsafe(no_mangle)]
extern "C" fn facet_look_source(scene: Scene) -> Source { scene.source() }

#[unsafe(no_mangle)]
extern "C" fn facet_look_drag(accepted: bool, action: u32) -> Shape { look::drag(accepted, action) }

#[unsafe(no_mangle)]
extern "C" fn facet_look_scroll(scroll: &mut Scroll, sideways: bool, delta: f64) -> Shape { scroll.turn(sideways, delta) }
