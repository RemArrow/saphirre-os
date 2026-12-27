// SPDX-FileCopyrightText: 2022 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tiles live in fractions of the output. The client area sets the scale when placing a window,
//! but dragging its edges uses the entire output.
#![forbid(unsafe_code)]
pub mod custom;
pub mod quick;
pub mod saved;
#[cfg(test)]
mod tests;

use facet_placement::Gravity;

pub type Rect = facet_geometry::Rect<f64>;
pub const SCREEN: Rect = Rect { left: 0.0, top: 0.0, right: 1.0, bottom: 1.0 };

// LayoutDirection. A missing parent has no direction.
pub const ROOT: i32 = -1;
pub const FLOATING: i32 = 0;
pub const HORIZONTAL: i32 = 1;
pub const VERTICAL: i32 = 2;

// Edge bits. Quick tile modes have their own numbering.
const TOP: i32 = 1;
const LEFT: i32 = 2;
const RIGHT: i32 = 4;
const BOTTOM: i32 = 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect { Rect::new(x, y, x + width, y + height) }
fn width(r: Rect) -> f64 { r.right - r.left }
fn height(r: Rect) -> f64 { r.bottom - r.top }
fn center(r: Rect) -> (f64, f64) { (r.left + width(r) / 2.0, r.top + height(r) / 2.0) }

// Keep the first argument on ties and unordered comparisons, as in std::max and std::min.
fn max(a: f64, b: f64) -> f64 { if a < b { b } else { a } }
fn min(a: f64, b: f64) -> f64 { if b < a { b } else { a } }

pub fn constrain(r: Rect, minimum: Size) -> Rect { rect(r.left, r.top, max(width(r), minimum.width), max(height(r), minimum.height)) }

pub fn relative(r: Rect, output: Rect, padding: f64) -> Rect {
    let r = Rect::new(r.left - padding, r.top - padding, r.right + padding, r.bottom + padding);
    let (w, h) = (width(output), height(output));
    rect((r.left - output.left) / w, (r.top - output.top) / h, width(r) / w, height(r) / h)
}

pub fn absolute(r: Rect, area: Rect, in_screen: bool) -> Rect {
    let (w, h) = (width(area), height(area));
    let (x, y) = (r.left * w, r.top * h);
    let (x, y) = if in_screen { (x, y) } else { (area.left + x, area.top + y) };
    // Round the size separately, even when adjacent tiles end up a pixel apart.
    rect(x.round(), y.round(), (width(r) * w).round(), (height(r) * h).round())
}

pub fn window(r: Rect, area: Rect, output: Rect, padding: f64) -> Rect {
    let visible = absolute(r, area, false).intersected(&output);
    let gap = |inside| if inside { padding / 2.0 } else { padding };
    Rect::new(visible.left + gap(r.left > 0.0), visible.top + gap(r.top > 0.0),
              visible.right - gap(r.right < 1.0), visible.bottom - gap(r.bottom < 1.0))
}

pub fn anchors(r: Rect, padding: f64) -> i32 {
    if padding > 0.0 {
        return 0;
    }
    // qFuzzyCompare uses a relative tolerance, so only zero compares equal to zero.
    let at_one = |v: f64| (v - 1.0).abs() * 1e12 <= v.abs().min(1.0);
    let mut edges = 0;
    if r.left == 0.0 { edges |= LEFT; }
    if r.top == 0.0 { edges |= TOP; }
    if at_one(r.right) { edges |= RIGHT; }
    if at_one(r.bottom) { edges |= BOTTOM; }
    edges
}

fn edges(gravity: Gravity) -> i32 {
    use Gravity::*;
    match gravity {
        Center => 0,
        Left => LEFT,
        Right => RIGHT,
        Top => TOP,
        Bottom => BOTTOM,
        TopLeft => TOP | LEFT,
        TopRight => TOP | RIGHT,
        BottomLeft => BOTTOM | LEFT,
        BottomRight => BOTTOM | RIGHT,
    }
}

pub fn supports(r: Rect, gravity: Gravity, root: bool, direction: i32) -> bool {
    let e = edges(gravity);
    e != 0 && (direction == FLOATING || (!root
        && (e & LEFT == 0 || r.left > 0.0) && (e & RIGHT == 0 || r.right < 1.0)
        && (e & TOP == 0 || r.top > 0.0) && (e & BOTTOM == 0 || r.bottom < 1.0)))
}

pub fn drag(mut r: Rect, output: Rect, padding: f64, gravity: Gravity, x: f64, y: f64) -> Rect {
    let e = edges(gravity);
    let (w, h) = (width(output), height(output));
    let (x, y) = ((x - output.left) / w, (y - output.top) / h);
    if e & LEFT != 0 { r.left = x - padding / w; }
    if e & RIGHT != 0 { r.right = x + padding / w; }
    if e & TOP != 0 { r.top = y - padding / h; }
    if e & BOTTOM != 0 { r.bottom = y + padding / h; }
    r
}

pub fn resize(mut r: Rect, output: Rect, delta: f64, edge: i32) -> Rect {
    match edge {
        LEFT => r.left += delta / width(output),
        RIGHT => r.right += delta / width(output),
        TOP => r.top += delta / height(output),
        BOTTOM => r.bottom += delta / height(output),
        _ => {}
    }
    r
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Candidate {
    pub absolute: Rect,
    pub layout: bool,
}

/// Floating tiles may overlap. Containment gives a head start of one output width.
/// Keep the first tile in tree order on ties, and skip unordered distances.
pub fn pick(tiles: &[Candidate], x: f64, y: f64, output_width: f64) -> Option<usize> {
    let mut best = None;
    let mut least = f64::MAX;
    for (i, tile) in tiles.iter().enumerate() {
        if tile.layout {
            continue;
        }
        let (cx, cy) = center(tile.absolute);
        let mut distance = (cx - x).abs() + (cy - y).abs();
        if !tile.absolute.contains_point(x, y) {
            distance += output_width;
        }
        if distance < least {
            least = distance;
            best = Some(i);
        }
    }
    best
}
