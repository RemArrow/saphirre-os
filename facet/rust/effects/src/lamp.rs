// SPDX-FileCopyrightText: 2008 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Windows that are drawn into their icon like a spirit into its lamp.
use crate::zoom::Place;
use facet_geometry::Rect;
use facet_geometry::quads::Quad;

/// Where a window goes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}
use Side::*;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    pub icon: Rect<i32>,
    pub side: Side,
}

/// What there is around a window and its icon.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Surroundings {
    pub pointer: Place,
    /// The one with the icon, or empty.
    pub panel: Rect<f64>,
    pub panel_hidden: bool,
    pub panel_screen: Rect<f64>,
    pub window_screen: Rect<f64>,
    /// Only needed without a panel.
    pub icon_screen: Rect<f64>,
}

/// Finds out where a window goes. Without an icon, that is the pointer.
pub fn aim(window: &Rect<i32>, icon: &Rect<i32>, around: &Surroundings) -> Goal {
    if icon.is_empty() {
        let Place { x, y } = around.pointer;
        if !window.contains_point(x, y) {
            let side = if y < window.top { Top } else if x < window.left { Left } else if y >= window.bottom { Bottom } else { Right };
            return Goal { icon: Rect::new(x, y, x, y), side };
        }
        // A goal inside the window looks ugly, so it is the nearest border.
        let ways = [(y - window.top, Top, x, window.top), (x - window.left, Left, window.left, y), (window.bottom - y, Bottom, x, window.bottom), (window.right - x, Right, window.right, y)];
        let (_, side, x, y) = ways.into_iter().min_by_key(|way| way.0).unwrap();
        return Goal { icon: Rect::new(x, y, x, y), side };
    }
    let real = Rect::new(icon.left.into(), icon.top.into(), icon.right.into(), icon.bottom.into());
    if around.panel.is_empty() {
        // It may hide itself. The icon should be at one edge of the screen then.
        let (screen, seen) = (&around.icon_screen, around.icon_screen.intersected(&real));
        let side = if seen.left == screen.left { Left } else if seen.right == screen.right { Right } else if seen.top == screen.top { Top } else { Bottom };
        return Goal { icon: *icon, side };
    }
    let (panel, screen) = (&around.panel, &around.window_screen);
    let side = if panel.right - panel.left >= panel.bottom - panel.top {
        if f64::from(icon.top + (icon.bottom - icon.top) / 2) <= screen.top + (screen.bottom - screen.top) / 2.0 { Top } else { Bottom }
    } else if f64::from(icon.left + (icon.right - icon.left) / 2) <= screen.left + (screen.right - screen.left) / 2.0 {
        Left
    } else {
        Right
    };
    if !around.panel_hidden {
        return Goal { icon: *icon, side };
    }
    let (screen, width, height) = (&around.panel_screen, icon.right - icon.left, icon.bottom - icon.top);
    let (left, top) = match side {
        Top => (icon.left, (screen.top - f64::from(height)) as i32),
        Bottom => (icon.left, screen.bottom as i32),
        Left => ((screen.left - f64::from(width)) as i32, icon.top),
        Right => (screen.right as i32, icon.top),
    };
    Goal { icon: Rect::new(left, top, left + width, top + height), side }
}

/// Moves the corners of a window's parts on their way. `progress` goes from 0 to 1, where all of it is at the icon.
pub fn bend(quads: &mut [Quad], window: &Rect<i32>, goal: &Goal, progress: f64) {
    let vertical = matches!(goal.side, Top | Bottom);
    let back = matches!(goal.side, Top | Left);
    let along = |r: &Rect<i32>| if vertical { (r.top, r.bottom) } else { (r.left, r.right) };
    let across = |r: &Rect<i32>| if vertical { (r.left, r.right) } else { (r.top, r.bottom) };
    let ((start, end), (icon_start, icon_end)) = (along(window), along(&goal.icon));
    let ((edge, other), (icon_edge, icon_other)) = (across(window), across(&goal.icon));
    // From the far end of the window to the icon.
    let distance = if back { end - icon_end } else { icon_start - start };
    let limit = (if back { icon_end - start } else { distance }) as f32;
    let size = f64::from(end - start);
    let cube = (size as f32) * (size as f32) * (size as f32);

    for corner in quads.iter_mut().flat_map(|quad| &mut quad.0) {
        let (along, across) = if vertical { (&mut corner.y, &mut corner.x) } else { (&mut corner.x, &mut corner.y) };
        let (near, rest) = if back { (size - *along, *along) } else { (*along, size - *along) };
        // The far end starts slowly.
        let speed = (near + rest * progress) as f32;
        let offset = ((f64::from(distance) + *along) * progress * f64::from(speed * speed * speed / cube)) as f32;
        // As far as it is on its way, it also is as narrow as the icon.
        let part = if offset == 0.0 { 0.0 } else { (offset / (distance as f32 - near as f32)).abs().min(1.0) };
        let target = f64::from(icon_edge) + f64::from(icon_other - icon_edge) * (*across / f64::from(other - edge));
        *across += (target - (*across + f64::from(edge))) * f64::from(part);
        *along = if back { limit.max(*along as f32 - offset) } else { limit.min(*along as f32 + offset) }.into();
    }
}
