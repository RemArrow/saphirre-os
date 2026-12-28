// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Out;
use crate::gpu::Text;
use facet_gpu::names;
use facet_gpu::texture::{self, Part, Pixels};

#[unsafe(no_mangle)]
extern "C" fn facet_texture_pixels(image: i32, has_bgra: bool) -> Pixels { texture::pixels(image, has_bgra) }

#[unsafe(no_mangle)]
extern "C" fn facet_texture_filters(wanted: u32, has_smaller_copies: bool, smaller: &mut Out<u32>, bigger: &mut Out<u32>) {
    let filters = texture::filters(wanted, has_smaller_copies);
    smaller.write(filters.0);
    bigger.write(filters.1);
}

/// Writes the left, bottom, right and top edge.
#[unsafe(no_mangle)]
extern "C" fn facet_texture_edges(part: Part, height: i32, mirrors_x: bool, mirrors_y: bool, edges: &mut Out<[i32; 4]>) {
    edges.write(part.mirrored_edges(height, mirrors_x, mirrors_y));
}

/// Empty if there is no name for it.
#[unsafe(no_mangle)]
extern "C" fn facet_gl_name(number: u32) -> Text { names::trouble(number).into() }
