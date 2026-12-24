// SPDX-FileCopyrightText: 2020 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Size, Span};
use facet_geometry::Rect;

/// The on-screen keyboard: at the bottom of the available area, and in its middle if it fits in there.
pub fn keyboard(input: Rect<f64>, area: Rect<f64>, output: Rect<f64>) -> Rect<f64> {
    let (mut x, mut y) = (Span::x(input), Span::y(input));
    let fits = x.length() < Span::x(area).length();
    x.move_center(Span::x(if fits { area } else { output }).center());
    y.move_end(area.bottom);
    x.rect(y)
}

/// Suggestions while typing: below the cursor, or above it if there is no room.
pub fn suggestions(size: Size, cursor: Rect<f64>, screen: Rect<f64>) -> Rect<f64> {
    let mut x = Span::new(cursor.left, size.width);
    x.slide(Span::x(screen));
    let mut y = Span::new(cursor.top + Span::y(cursor).length(), size.height);
    if !y.within(Span::y(screen)) {
        let above = Span::new(cursor.top - size.height, size.height);
        if above.within(Span::y(screen)) {
            y.move_start(above.start);
        }
    }
    y.slide(Span::y(screen));
    x.rect(y)
}
