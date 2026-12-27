// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

mod areas;
mod paint;
mod surface;
mod tree;
mod view;

use crate::{slice, slice_mut};
use facet_geometry::quads::{Quad, Vertex};
use facet_geometry::{Point, Rect};
use facet_scene::atlas::{self, Pixels, Sprite, Upload};
use facet_scene::mesh::{self, MeshVertex};
use facet_scene::{Size, border, shadow};
use std::cell::RefCell;
use std::mem::ManuallyDrop;

#[unsafe(no_mangle)]
extern "C" fn facet_scene_quad(place: &Rect<f64>, picture: &Rect<i32>, turned: bool, out: &mut Quad) {
    *out = facet_scene::quad(*place, (*picture).into(), turned);
}

#[unsafe(no_mangle)]
extern "C" fn facet_scene_shadow(outer: &Rect<f64>, sizes: &[Size; 8], out: &mut [Quad; 8]) -> usize { shadow::shadow(*outer, sizes, out) }

#[unsafe(no_mangle)]
extern "C" fn facet_scene_outline(size: &Size, thickness: f64, radii: &[f64; 4], out: &mut [Quad; 8]) -> usize {
    border::outline(*size, thickness, *radii, out)
}

#[unsafe(no_mangle)]
extern "C" fn facet_mesh_vertex(corner: &Vertex, scale: f64, snap: bool, out: &mut MeshVertex) { *out = mesh::vertex(corner, scale, snap); }

#[unsafe(no_mangle)]
extern "C" fn facet_mesh_whole(quad: &Quad, scale: f64, snap: bool, out: &mut [MeshVertex; 6]) { *out = mesh::whole(quad, scale, snap); }

#[unsafe(no_mangle)]
extern "C" fn facet_mesh_part(quad: &Quad, part: &Rect<f64>, scale: f64, out: &mut [MeshVertex; 6]) { *out = mesh::part(quad, *part, scale); }

/// `vertices` stays valid until this thread's next call; C++ copies it right away.
#[repr(C)]
struct RawMesh {
    vertices: *const MeshVertex,
    len: usize,
}

/// # Safety
/// `quads` and `clips` must point to that many quads and rectangles.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_mesh_clipped(
    quads: *const Quad, quads_len: usize, clips: *const Rect<i32>, clips_len: usize, shift: &Point, scale: f64,
) -> RawMesh {
    // Never freed, for the reason given in region.rs.
    thread_local!(static BUFFER: RefCell<ManuallyDrop<Vec<MeshVertex>>> = const { RefCell::new(ManuallyDrop::new(Vec::new())) });
    let (quads, clips) = unsafe { (slice(quads, quads_len), slice(clips, clips_len)) };
    BUFFER.with_borrow_mut(|buffer| {
        buffer.clear();
        mesh::clipped(quads, clips, *shift, scale, buffer);
        RawMesh { vertices: buffer.as_ptr(), len: buffer.len() }
    })
}

/// # Safety
/// `pictures` and `sprites` must point to `len` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_atlas_layout(pictures: *const Pixels, len: usize, sprites: *mut Sprite) -> Pixels {
    let (pictures, sprites) = unsafe { (slice(pictures, len), slice_mut(sprites, len)) };
    atlas::layout(pictures, sprites)
}

#[unsafe(no_mangle)]
extern "C" fn facet_atlas_upload(sprite: &Sprite, picture: &Pixels, part: &Rect<i32>) -> Upload { atlas::upload(sprite, *picture, *part) }

/// # Safety
/// `pixels` must point to the picture, whose rows are `stride` pixels long, and `out` to as many pixels as the target has.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_atlas_copy(upload: &Upload, picture: &Pixels, pixels: *const u32, stride: usize, out: *mut u32) {
    let Rect { left, top, right, bottom } = upload.target;
    let (pixels, out) =
        unsafe { (slice(pixels, stride * picture.height as usize), slice_mut(out, (right - left) as usize * (bottom - top) as usize)) };
    upload.copy(*picture, pixels, stride, out);
}
