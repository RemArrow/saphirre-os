// SPDX-FileCopyrightText: 2023 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notices when someone shakes the pointer because they can't find it: it goes a long way without getting far.
use facet_geometry::Point;
use std::collections::VecDeque;

#[derive(Debug, Default)]
pub struct Detector {
    /// The turning points of the way, and when the pointer was there, in microseconds.
    path: VecDeque<(Point, i64)>,
}

/// Whether both go the same way. Tiny movements go every way.
fn same_way(a: f64, b: f64) -> bool { (a >= -1.0 && b >= -1.0) || (a <= 1.0 && b <= 1.0) }

impl Detector {
    pub fn reset(&mut self) { self.path.clear(); }

    /// `interval` is how many microseconds count, `sensitivity` how many times longer than its extent the way has to be.
    pub fn update(&mut self, to: Point, now: i64, interval: i64, sensitivity: f64) -> bool {
        while self.path.front().is_some_and(|(_, time)| now - time >= interval) {
            self.path.pop_front();
        }
        if let Some(before) = self.path.len().checked_sub(2) {
            let ((from, _), last) = (self.path[before], &mut self.path[before + 1]);
            if same_way(last.0.x - from.x, to.x - last.0.x) && same_way(last.0.y - from.y, to.y - last.0.y) {
                *last = (to, now);
                return false;
            }
        }
        self.path.push_back((to, now));

        let start = self.path[0].0;
        let (mut low, mut high, mut length) = (start, start, 0.0);
        for ((from, _), (to, _)) in self.path.iter().zip(self.path.iter().skip(1)) {
            length += Point { x: to.x - from.x, y: to.y - from.y }.length();
            low = Point { x: low.x.min(to.x), y: low.y.min(to.y) };
            high = Point { x: high.x.max(to.x), y: high.y.max(to.y) };
        }
        let extent = Point { x: high.x - low.x, y: high.y - low.y }.length();
        let shaken = extent >= 100.0 && length / extent > sensitivity;
        if shaken {
            self.path.clear();
        }
        shaken
    }
}
