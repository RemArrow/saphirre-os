// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notifications that slide out of the picture.
use facet_geometry::{Point, Rect};

/// Something else at the edge of the screen.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub area: Rect<f64>,
    /// Another notification otherwise.
    pub panel: bool,
}

/// How far a notification slides to disappear, or where it comes from: out of the screen, or below the next panel.
pub fn way_out(notice: &Rect<f64>, screen: &Rect<f64>, obstacles: &[Obstacle]) -> Point {
    let middle = |r: &Rect<f64>| (r.left + (r.right - r.left) / 2.0, r.top + (r.bottom - r.top) / 2.0);
    let ((x, y), (screen_x, screen_y)) = (middle(notice), middle(screen));
    let vertical = notice.left < screen_x && screen_x < notice.right;
    let back = if vertical { y < screen_y } else { x < screen_x };

    // With numbers that grow in the direction it goes.
    let along = |r: &Rect<f64>| {
        let (start, end) = if vertical { (r.top, r.bottom) } else { (r.left, r.right) };
        if back { (-end, -start) } else { (start, end) }
    };
    let across = |r: &Rect<f64>| if vertical { (r.left, r.right) } else { (r.top, r.bottom) };
    let ((start, end), (_, border), (side, other)) = (along(notice), along(screen), across(notice));
    let size = end - start;
    // Only as far as the notification is large.
    let reach = border.min(end + size);
    let near = |area: &Rect<f64>| {
        let ((from, to), (first, last)) = (along(area), across(area));
        !area.is_empty() && from < reach && end < to && first < other && side < last && end < reach
    };
    let mut panel = None::<f64>;
    // To the side, it also goes behind other notifications.
    for obstacle in obstacles.iter().filter(|obstacle| (obstacle.panel || vertical) && near(&obstacle.area)) {
        if !obstacle.panel {
            return Point { x: 0.0, y: 0.0 };
        }
        let distance = along(&obstacle.area).0 - end;
        panel = Some(panel.map_or(distance, |nearest| nearest.min(distance)));
    }
    let far = if vertical { border - end >= size } else { border - end >= 0.5 * size };
    let way = panel.unwrap_or(if !far { size } else if vertical { 0.0 } else { 0.5 * size });
    let way = if back { -way } else { way };
    if vertical { Point { x: 0.0, y: way } } else { Point { x: way, y: 0.0 } }
}
