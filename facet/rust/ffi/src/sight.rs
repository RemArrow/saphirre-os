// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Out;
use facet_effects::sight::Sight;

#[unsafe(no_mangle)]
extern "C" fn facet_sight(kind: u32, strength: f32) -> Sight { Sight::new(kind, strength) }

#[unsafe(no_mangle)]
extern "C" fn facet_sight_same(a: Sight, b: Sight) -> bool { a.is_same(b) }

#[unsafe(no_mangle)]
extern "C" fn facet_sight_matrix(sight: Sight, to: &mut Out<[f32; 9]>) -> bool {
    let matrix = sight.matrix();
    to.write(matrix.unwrap_or_default());
    matrix.is_some()
}

#[unsafe(no_mangle)]
extern "C" fn facet_sight_saturation(sight: Sight, saturation: f64) -> f64 { sight.saturation(saturation) }
