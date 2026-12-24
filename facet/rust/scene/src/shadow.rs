// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018, 2022 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{Size, quad, sized};
use facet_geometry::Rect;
use facet_geometry::quads::Quad;

/// If the first one reaches into the second one, both end in the middle of what they share.
fn part_ways((start, end): (f64, &mut f64), (next_start, next_end): (&mut f64, f64)) {
    if *end > *next_start {
        let (from, to) = (start.max(*next_start), end.min(next_end));
        let half = (to - from) / 2.0;
        *end = to - half;
        *next_start = from + half;
    }
}
fn part_sideways(left: &mut Rect<f64>, right: &mut Rect<f64>) { part_ways((left.left, &mut left.right), (&mut right.left, right.right)); }
fn part_up_and_down(upper: &mut Rect<f64>, lower: &mut Rect<f64>) { part_ways((upper.top, &mut upper.bottom), (&mut lower.top, lower.bottom)); }

/// Puts a shadow together around `outer` and returns the number of its parts. `sizes` are those of the eight pictures,
/// clockwise from the top one; they are parts of one picture, in which each side is as wide as its widest part.
pub fn shadow(outer: Rect<f64>, sizes: &[Size; 8], out: &mut [Quad; 8]) -> usize {
    let [top, top_right, right, bottom_right, bottom, bottom_left, left, top_left] = *sizes;
    let widest = |a: Size, b: Size, c: Size| a.width.max(b.width).max(c.width);
    let highest = |a: Size, b: Size, c: Size| a.height.max(b.height).max(c.height);
    let sides = Rect {
        left: widest(top_left, left, bottom_left),
        top: highest(top_left, top, top_right),
        right: widest(top_right, right, bottom_right),
        bottom: highest(bottom_right, bottom, bottom_left),
    };
    // The whole picture, which has no half pixels.
    let width = f64::from((sides.left + top.width.max(bottom.width) + sides.right) as i32);
    let height = f64::from((sides.top + left.height.max(right.height) + sides.bottom) as i32);

    // A corner without a picture is where the sides meet.
    let corner = |size: Size, at_right: bool, at_bottom: bool| {
        let missing = size.width <= 0.0 || size.height <= 0.0;
        let left = match (at_right, missing) {
            (false, false) => outer.left,
            (false, true) => outer.left + sides.left,
            (true, false) => outer.right - size.width,
            (true, true) => outer.right - sides.right,
        };
        let top = match (at_bottom, missing) {
            (false, false) => outer.top,
            (false, true) => outer.top + sides.top,
            (true, false) => outer.bottom - size.height,
            (true, true) => outer.bottom - sides.bottom,
        };
        if missing { sized(left, top, 0.0, 0.0) } else { sized(left, top, size.width, size.height) }
    };
    let mut nw = corner(top_left, false, false);
    let mut ne = corner(top_right, true, false);
    let mut se = corner(bottom_right, true, true);
    let mut sw = corner(bottom_left, false, true);
    // Around a small window the corners share the room, and there is nothing left for the sides. Shadows are symmetric,
    // so this looks right.
    part_sideways(&mut nw, &mut ne);
    part_sideways(&mut sw, &mut se);
    part_up_and_down(&mut nw, &mut sw);
    part_up_and_down(&mut ne, &mut se);

    let mut n = Rect::new(nw.right, outer.top, ne.left, outer.top + top.height);
    let mut e = Rect::new(outer.right - right.width, ne.bottom, outer.right, se.top);
    let mut s = Rect::new(sw.right, outer.bottom - bottom.height, se.left, outer.bottom);
    let mut w = Rect::new(outer.left, nw.bottom, outer.left + left.width, sw.top);
    part_sideways(&mut w, &mut e);
    part_up_and_down(&mut n, &mut s);

    // Corners show their part of the picture as it is, sides are stretched along the window.
    let across = |r: Rect<f64>| r.right - r.left;
    let down = |r: Rect<f64>| r.bottom - r.top;
    let parts = [
        (nw, Rect::new(0.0, 0.0, across(nw), down(nw))),
        (ne, Rect::new(width - across(ne), 0.0, width, down(ne))),
        (se, Rect::new(width - across(se), height - down(se), width, height)),
        (sw, Rect::new(0.0, height - down(sw), across(sw), height)),
        (n, Rect::new(sides.left, 0.0, sides.left + top.width, down(n))),
        (e, Rect::new(width - across(e), sides.top, width, sides.top + right.height)),
        (s, Rect::new(sides.left, height - down(s), sides.left + bottom.width, height)),
        (w, Rect::new(0.0, sides.top, across(w), sides.top + left.height)),
    ];
    let mut count = 0;
    for (place, picture) in parts.into_iter().filter(|(place, _)| !place.is_empty()) {
        out[count] = quad(place, picture, false);
        count += 1;
    }
    count
}
