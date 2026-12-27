// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2022 Natalie Clarius <natalie_clarius@yahoo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What panels leave free for windows.
use facet_geometry::{Rect, max, min};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub pixels: Rect<i32>,
    /// The same without rounding. With some scales, a screen ends in the middle of a pixel.
    pub exact: Rect<f64>,
}

/// A panel, with the strip that it needs along each edge of its screen. Most need one, and the others are empty.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Panel {
    pub left: Rect<f64>,
    pub top: Rect<f64>,
    pub right: Rect<f64>,
    pub bottom: Rect<f64>,
    pub screen: Screen,
}

/// A part of a screen where only a panel should be. The edge is one of `KWin::StrutArea`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    pub place: Rect<f64>,
    pub edge: i32,
}

impl Panel {
    /// What it leaves of an area.
    pub fn leaves(&self, area: &Rect<f64>) -> Rect<f64> {
        let screen = &self.screen.exact;
        // Only what is on its own screen counts.
        let left = Rect { left: max(self.left.left, screen.left), ..self.left };
        let top = Rect { top: max(self.top.top, screen.top), ..self.top };
        let right = Rect { right: min(self.right.right, screen.right), ..self.right };
        let bottom = Rect { bottom: min(self.bottom.bottom, screen.bottom), ..self.bottom };
        Rect {
            left: if left.intersects(area) { left.right } else { area.left },
            top: if top.intersects(area) { top.bottom } else { area.top },
            right: if right.intersects(area) { right.left } else { area.right },
            bottom: if bottom.intersects(area) { bottom.top } else { area.bottom },
        }
    }

    fn strips(&self) -> impl Iterator<Item = Strip> {
        let screen = self.screen.pixels.into();
        [(self.top, 1), (self.right, 2), (self.bottom, 4), (self.left, 8)].into_iter()
            .map(move |(strip, edge)| Strip { place: strip.intersected(&screen), edge })
            .filter(|strip| !strip.place.is_empty())
    }
}

/// The free part of all screens together and of each one, and what the panels have.
#[derive(Debug, PartialEq)]
pub struct Room {
    pub desk: Rect<f64>,
    pub screens: Vec<Rect<f64>>,
    pub strips: Vec<Strip>,
}

pub fn room(desk: &Rect<f64>, screens: &[Screen], panels: &[Panel]) -> Room {
    let mut room = Room { desk: *desk, screens: screens.iter().map(|screen| screen.exact).collect(), strips: Vec::new() };
    for panel in panels {
        let mut rest = panel.leaves(desk);
        if rest.is_empty() {
            // The screens have changed, and the panel hasn't moved yet.
            continue;
        }
        if screens.iter().any(|screen| !rest.intersects(&screen.pixels.into())) {
            // Nobody gets a whole screen.
            rest = *desk;
        }
        room.desk = room.desk.intersected(&rest);
        room.strips.extend(panel.strips());
        for (free, screen) in room.screens.iter_mut().zip(screens) {
            let rest = free.intersected(&panel.leaves(&screen.exact));
            if !rest.is_empty() {
                *free = rest;
            }
        }
    }
    room
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Rect<f64> = Rect { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };

    fn screen(left: i32, top: i32, right: i32, bottom: i32) -> Screen {
        let pixels = Rect::new(left, top, right, bottom);
        Screen { pixels, exact: pixels.into() }
    }

    fn at_the_bottom(screen: Screen, height: f64) -> Panel {
        let bottom = Rect { top: screen.exact.bottom - height, ..screen.exact };
        Panel { left: NONE, top: NONE, right: NONE, bottom, screen }
    }

    #[test]
    fn a_panel_takes_room_from_its_screen_only() {
        let screens = [screen(0, 0, 1000, 800), screen(1000, 0, 2000, 1000)];
        let desk = Rect::new(0.0, 0.0, 2000.0, 1000.0);
        let one = room(&desk, &screens, &[at_the_bottom(screens[1], 50.0)]);
        assert_eq!(one.desk, Rect::new(0.0, 0.0, 2000.0, 950.0));
        assert_eq!(one.screens, [screens[0].exact, Rect::new(1000.0, 0.0, 2000.0, 950.0)]);
        assert_eq!(one.strips, [Strip { place: Rect::new(1000.0, 950.0, 2000.0, 1000.0), edge: 4 }]);
        // The other screen is lower, so its panel ends the room of both.
        let two = room(&desk, &screens, &[at_the_bottom(screens[0], 30.0), at_the_bottom(screens[1], 50.0)]);
        assert_eq!(two.desk, Rect::new(0.0, 0.0, 2000.0, 770.0));
        assert_eq!(two.screens[0], Rect::new(0.0, 0.0, 1000.0, 770.0));
        assert_eq!(two.strips.len(), 2);
    }

    #[test]
    fn nobody_gets_a_whole_screen() {
        let screens = [screen(0, 0, 100, 100), screen(0, 100, 100, 200)];
        let desk = Rect::new(0.0, 0.0, 100.0, 200.0);
        // A panel between the two, which would leave nothing of the lower one
        let panel = at_the_bottom(screens[0], 10.0);
        let room = room(&desk, &screens, &[panel]);
        assert_eq!(room.desk, desk);
        assert_eq!(room.screens, [Rect::new(0.0, 0.0, 100.0, 90.0), screens[1].exact]);
    }

    #[test]
    fn a_panel_that_has_not_moved_yet_does_not_count() {
        let screens = [screen(0, 0, 100, 100)];
        let desk = screens[0].exact;
        let old = Panel { bottom: Rect::new(0.0, -20.0, 100.0, 300.0), ..at_the_bottom(screens[0], 10.0) };
        let full = room(&desk, &screens, &[old]);
        assert_eq!((full.desk, full.strips.len()), (desk, 0));
        assert_eq!(room(&desk, &[], &[]), Room { desk, screens: vec![], strips: vec![] });
    }

    #[test]
    fn every_edge() {
        let screen = screen(0, 0, 100, 100);
        let panel = Panel {
            left: Rect::new(-5.0, 0.0, 10.0, 100.0), top: Rect::new(0.0, 0.0, 100.0, 5.0),
            right: Rect::new(80.0, 0.0, 120.0, 100.0), bottom: Rect::new(0.0, 98.5, 100.0, 100.0), screen,
        };
        let room = room(&screen.exact, &[screen], &[panel]);
        assert_eq!(room.screens, [Rect::new(10.0, 5.0, 80.0, 98.5)]);
        assert_eq!(room.strips.iter().map(|strip| strip.edge).collect::<Vec<_>>(), [1, 2, 4, 8]);
        assert_eq!(room.strips[3].place, Rect::new(0.0, 0.0, 10.0, 100.0));
    }
}
