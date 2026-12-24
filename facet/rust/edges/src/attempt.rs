// SPDX-FileCopyrightText: 2011 Arthur Arlt <a.arlt@stud.uni-heidelberg.de>
// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Border, Pixel};
use facet_geometry::Rect;

/// Whoever moves the pointer further than this does not mean the edge any more.
const TOO_FAR: u32 = 30;

impl Pixel {
    fn far_from(self, other: Self) -> bool { self.x.abs_diff(other.x).saturating_add(self.y.abs_diff(other.y)) > TOO_FAR }
}

/// How long the pointer has to push, and how long an edge rests afterwards. In microseconds, like all times here.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Patience {
    pub delay: i64,
    pub cooldown: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contact {
    Nothing,
    Push,
    Trigger,
}

/// The pointer's attempt to trigger an edge. Zero is a valid time.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Attempt {
    pub triggered: i64,
    pub started: i64,
    pub last: Pixel,
    pub has_triggered: bool,
    pub has_started: bool,
}

impl Attempt {
    /// `at_edge`: the pointer touches the edge, which is there for the pointer now. `direct`: without pushing first.
    pub fn check(&mut self, pos: Pixel, now: i64, at_edge: bool, direct: bool, patience: Patience) -> Contact {
        if !at_edge {
            if pos.far_from(self.last) {
                self.has_started = false;
            }
            return Contact::Nothing;
        }
        if self.has_triggered && now.saturating_sub(self.triggered) < patience.cooldown.saturating_sub(patience.delay) {
            // Start again, so that the user has to keep the pointer still for this long to trigger it once more.
            self.triggered = now;
            return Contact::Nothing;
        }
        if direct || self.pushed_enough(pos, now, patience) {
            *self = Attempt { triggered: now, has_triggered: true, last: pos, has_started: false, ..*self };
            return Contact::Trigger;
        }
        self.last = pos;
        Contact::Push
    }

    fn pushed_enough(&mut self, pos: Pixel, now: i64, patience: Patience) -> bool {
        let pushing = now.saturating_sub(self.started);
        if !self.has_started || pushing > patience.cooldown {
            // The first time, or the last attempt was given up.
            (self.started, self.has_started) = (now, true);
            return false;
        }
        pushing >= patience.delay && !pos.far_from(self.last)
    }
}

impl Border {
    /// Only the outermost pixels count.
    pub fn hit(self, area: Rect<i32>, pos: Pixel) -> bool {
        area.contains_point(pos.x, pos.y)
            && (!self.left() || pos.x == area.left)
            && (!self.right() || pos.x == area.right.wrapping_sub(1))
            && (!self.top() || pos.y == area.top)
            && (!self.bottom() || pos.y == area.bottom.wrapping_sub(1))
    }

    /// Where the pointer goes when the edge pushes it back.
    pub fn push(self, pos: Pixel, distance: Pixel) -> Pixel {
        let dx = i32::from(self.left()) - i32::from(self.right());
        let dy = i32::from(self.top()) - i32::from(self.bottom());
        Pixel { x: pos.x.wrapping_add(distance.x.wrapping_mul(dx)), y: pos.y.wrapping_add(distance.y.wrapping_mul(dy)) }
    }

    /// The pointer comes out on the other side of the next desktop. A corner can lead to one beside it, above it, or both.
    pub fn warp(self, mut pos: Pixel, size: Pixel, beside: bool, above: bool) -> Pixel {
        const INSET: i32 = 2;
        if beside {
            pos.x = if self.left() { size.x.wrapping_sub(1 + INSET) } else { INSET };
        }
        if above {
            pos.y = if self.top() { size.y.wrapping_sub(1 + INSET) } else { INSET };
        }
        pos
    }
}
