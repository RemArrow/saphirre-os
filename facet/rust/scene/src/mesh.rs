// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2022 Arjen Hiemstra <ahiemstra@heimr.nl>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::corners;
use facet_geometry::quads::{Quad, Vertex};
use facet_geometry::{Point, Rect};

/// A corner of a triangle, the way the graphics card gets it. Positions are device pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeshVertex {
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub v: f32,
}

/// Snapped to whole pixels, or between them for effects that bend windows.
pub fn vertex(corner: &Vertex, scale: f64, snap: bool) -> MeshVertex {
    let place = |at: f64| if snap { (at * scale).round() as f32 } else { at as f32 * scale as f32 };
    MeshVertex { x: place(corner.x), y: place(corner.y), u: corner.u as f32, v: corner.v as f32 }
}

fn triangles([a, b, c, d]: [MeshVertex; 4]) -> [MeshVertex; 6] { [a, d, b, b, d, c] }

pub fn whole(quad: &Quad, scale: f64, snap: bool) -> [MeshVertex; 6] { triangles(quad.0.each_ref().map(|corner| vertex(corner, scale, snap))) }

/// `part` is in device pixels already.
pub fn part(quad: &Quad, part: Rect<f64>, scale: f64) -> [MeshVertex; 6] {
    let all = quad.bounds();
    let (left, top) = ((all.left * scale).round(), (all.top * scale).round());
    let (width, height) = ((all.right * scale).round() - left, (all.bottom * scale).round() - top);
    triangles(corners(part).map(|(x, y)| {
        // From the rounded position, which is where the card puts it.
        let (x, y) = (x as f32, y as f32);
        let (right, low) = ((f64::from(x) - left) / width, (f64::from(y) - top) / height);
        let (left, high) = (1.0 - right, 1.0 - low);
        let mix = |of: fn(&Vertex) -> f64| {
            (left * high * of(&quad.0[0]) + right * high * of(&quad.0[1]) + right * low * of(&quad.0[2]) + left * low * of(&quad.0[3])) as f32
        };
        MeshVertex { x, y, u: mix(|corner| corner.u), v: mix(|corner| corner.v) }
    }))
}

/// Only what has to be drawn again. `clips` are in device pixels and don't overlap; `shift` is where the quads' own
/// corner is there.
pub fn clipped(quads: &[Quad], clips: &[Rect<i32>], shift: Point, scale: f64, out: &mut Vec<MeshVertex>) {
    for quad in quads {
        let all = Rect::from(quad.bounds().scaled(scale, scale).rounded());
        for clip in clips {
            let seen = Rect::from(*clip).translated(-shift.x, -shift.y).intersected(&all);
            if seen.is_empty() {
                continue;
            }
            if seen == all {
                out.extend(whole(quad, scale, true));
                break;
            }
            out.extend(part(quad, seen, scale));
        }
    }
}
