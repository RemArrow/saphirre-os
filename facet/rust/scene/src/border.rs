// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{Size, quad, sized};
use facet_geometry::Rect;
use facet_geometry::quads::Quad;

/// The parts of a thin line around a window of this size, line included, and how many there are. Round corners come first
/// and are drawn as squares; `radii` go clockwise from the top left.
pub fn outline(size: Size, thickness: f64, radii: [f64; 4], out: &mut [Quad; 8]) -> usize {
    let Size { width, height } = size;
    let mut count = 0;
    let mut add = |left: f64, top: f64, width: f64, height: f64| {
        out[count] = quad(sized(left, top, width, height), Rect::new(0.0, 0.0, 1.0, 1.0), false);
        count += 1;
    };
    let [top_left, top_right, bottom_right, bottom_left] = radii.map(|radius| if radius > 0.0 { thickness + radius } else { 0.0 });
    let corners = [
        (top_left, 0.0, 0.0),
        (top_right, width - top_right, 0.0),
        (bottom_right, width - bottom_right, height - bottom_right),
        (bottom_left, 0.0, height - bottom_left),
    ];
    for (size, left, top) in corners {
        if size > 0.0 {
            add(left, top, size, size);
        }
    }
    add(top_left, 0.0, width - top_left - top_right, thickness);
    add(bottom_left, height - thickness, width - bottom_left - bottom_right, thickness);
    // At a square corner, the upper and the lower line already cover it.
    let covered = |corner: f64| if corner > 0.0 { corner } else { thickness };
    for (left, upper, lower) in [(0.0, top_left, bottom_left), (width - thickness, top_right, bottom_right)] {
        add(left, covered(upper), thickness, height - covered(upper) - covered(lower));
    }
    count
}
