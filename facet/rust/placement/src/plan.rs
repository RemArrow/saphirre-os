// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 1997-2002 Cristian Tibirna <tibirna@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2022 Natalie Clarius <natalie_clarius@yahoo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a new window gets its place: what kind it is and what the user has chosen lead to one of a few ways.
use facet_geometry::{Point, Rect};

/// What the user can choose, with the numbers of `KWin::PlacementPolicy`.
const NONE: i32 = 0;
const DEFAULT: i32 = 1;
const UNKNOWN: i32 = 2;
const RANDOM: i32 = 3;
const CENTERED: i32 = 5;
const CORNER: i32 = 6;
const POINTER: i32 = 7;
const PARENT: i32 = 8;
const MAXIMIZING: i32 = 9;

// Window types as in KWin.
const DIALOG: i32 = 5;
const UTILITY: i32 = 8;
const SPLASH: i32 = 9;
const NOTIFICATION: i32 = 13;
const DISPLAY: i32 = 16;
const CRITICAL: i32 = 17;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Newcomer {
    /// What a rule for this window says, or DEFAULT.
    pub rule: i32,
    /// What holds for all windows.
    pub usual: i32,
    pub kind: i32,
    /// Belongs to another window although it is no dialog.
    pub child: bool,
    pub picture: bool,
    pub maximizable: bool,
}

/// A window that the new one belongs to.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Parent {
    pub special: bool,
    pub current_desktop: bool,
    pub wallpaper: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Nowhere,
    Maximize,
    Smart,
    Random,
    Pointer,
    /// In the middle of the parent.
    Parent,
    Center,
    Corner,
    /// Where messages like the volume show up.
    Display,
    /// In the corner for videos that stay on top.
    Picture,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub way: Way,
    /// Which one, if it goes to a parent.
    pub parent: usize,
    /// Only whole pixels of the area count.
    pub whole: bool,
}

impl Newcomer {
    pub fn plan(&self, parents: &[Parent]) -> Plan {
        let plan = |way| Plan { way, parent: 0, whole: true };
        match self.kind {
            _ if self.rule != DEFAULT => self.follow(self.rule, parents, false),
            UTILITY => self.follow(self.usual, parents, true),
            DIALOG => self.join(self.usual, parents),
            SPLASH => self.join(UNKNOWN, parents),
            NOTIFICATION | DISPLAY | CRITICAL => plan(Way::Display),
            _ if self.child => self.join(self.usual, parents),
            _ if self.picture => plan(Way::Picture),
            _ => self.follow(self.usual, parents, false),
        }
    }

    /// Most ways only know whole pixels. The two that don't are told whether they should.
    fn follow(&self, policy: i32, parents: &[Parent], whole: bool) -> Plan {
        let policy = if matches!(policy, UNKNOWN | DEFAULT) { self.usual } else { policy };
        let (way, whole) = match policy {
            NONE => (Way::Nowhere, true),
            RANDOM => (Way::Random, true),
            CENTERED => (Way::Center, whole),
            CORNER => (Way::Corner, true),
            POINTER => (Way::Pointer, true),
            PARENT => return self.join(UNKNOWN, parents),
            MAXIMIZING => (if self.maximizable { Way::Maximize } else { Way::Center }, true),
            _ => (Way::Smart, whole),
        };
        Plan { way, parent: 0, whole }
    }

    /// With the window that it belongs to, as long as it is clear which one that is.
    fn join(&self, usual: i32, parents: &[Parent]) -> Plan {
        let plan = |way, parent| Plan { way, parent, whole: true };
        if usual == MAXIMIZING && self.maximizable {
            return plan(Way::Maximize, 0);
        }
        // Toolbars and the like don't count, unless there is nothing else.
        let mut fit = parents.iter().enumerate().filter(|(_, parent)| parents.len() == 1 || !parent.special);
        let mut here = fit.clone().filter(|(_, parent)| parent.current_desktop);
        let only = match (here.next(), here.next()) {
            (Some(one), None) => Some(one),
            (None, _) => fit.next().filter(|_| fit.next().is_none()),
            _ => None,
        };
        only.filter(|(_, parent)| !parent.wallpaper).map_or(plan(Way::Center, 0), |(index, _)| plan(Way::Parent, index))
    }
}

/// The corners of the screen, as in Qt.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    /// People can write any number into the settings file. One that means nothing is the corner that nobody has to choose.
    pub fn new(number: i32) -> Corner {
        [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft].into_iter().find(|corner| *corner as i32 == number).unwrap_or(Corner::BottomRight)
    }
}

/// Where the ways lead that need nothing but the size of the window.
pub fn spot(way: Way, width: f64, height: f64, area: &Rect<f64>, corner: Corner, margin: i32) -> Point {
    let (left, top) = (area.left, area.top);
    let (across, down) = (area.right - left, area.bottom - top);
    let margin = f64::from(margin);
    let whole = |value: f64| f64::from(value as i32);
    let (x, y) = match way {
        Way::Center => (whole((left + (across - width) / 2.0).max(left)), whole((top + (down - height) / 2.0).max(top))),
        // Two thirds of the way down.
        Way::Display => (whole(left + (across - width) / 2.0), whole(top + f64::from(2 * down as i32 / 3) - height / 2.0)),
        Way::Picture => {
            let right = matches!(corner, Corner::TopRight | Corner::BottomRight);
            let bottom = matches!(corner, Corner::BottomLeft | Corner::BottomRight);
            (if right { area.right - width - margin } else { left + margin }, if bottom { area.bottom - height - margin } else { top + margin })
        }
        _ => (left, top),
    };
    Point { x, y }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: Newcomer = Newcomer { rule: DEFAULT, usual: CENTERED, kind: 0, child: false, picture: false, maximizable: true };
    const HERE: Parent = Parent { special: false, current_desktop: true, wallpaper: false };
    const AWAY: Parent = Parent { current_desktop: false, ..HERE };

    fn way(window: Newcomer) -> Way { window.plan(&[]).way }

    #[test]
    fn choices() {
        assert_eq!(NORMAL.plan(&[]), Plan { way: Way::Center, parent: 0, whole: false });
        assert_eq!(way(Newcomer { usual: MAXIMIZING, ..NORMAL }), Way::Maximize);
        assert_eq!(way(Newcomer { usual: MAXIMIZING, maximizable: false, ..NORMAL }), Way::Center);
        assert_eq!(way(Newcomer { rule: UNKNOWN, usual: CORNER, ..NORMAL }), Way::Corner);
        assert_eq!(way(Newcomer { rule: NONE, kind: DISPLAY, ..NORMAL }), Way::Nowhere);
        assert_eq!(way(Newcomer { usual: DEFAULT, ..NORMAL }), Way::Smart);
        assert!(Newcomer { kind: UTILITY, ..NORMAL }.plan(&[]).whole);
        assert!(Newcomer { rule: PARENT, ..NORMAL }.plan(&[]).whole);
    }

    #[test]
    fn kinds() {
        assert_eq!(way(Newcomer { kind: DISPLAY, ..NORMAL }), Way::Display);
        assert_eq!(way(Newcomer { picture: true, ..NORMAL }), Way::Picture);
        assert_eq!(way(Newcomer { kind: DIALOG, usual: MAXIMIZING, ..NORMAL }), Way::Maximize);
        assert_eq!(way(Newcomer { kind: SPLASH, usual: MAXIMIZING, ..NORMAL }), Way::Center);
    }

    #[test]
    fn parents() {
        let dialog = Newcomer { kind: DIALOG, ..NORMAL };
        let parent = |parents: &[Parent]| Some(dialog.plan(parents)).filter(|plan| plan.way == Way::Parent).map(|plan| plan.parent);
        assert_eq!(parent(&[HERE]), Some(0));
        assert_eq!(parent(&[AWAY]), Some(0));
        assert_eq!(parent(&[AWAY, HERE]), Some(1));
        assert_eq!(parent(&[HERE, HERE]), None);
        assert_eq!(parent(&[AWAY, AWAY]), None);
        assert_eq!(parent(&[Parent { special: true, ..HERE }, AWAY]), Some(1));
        assert_eq!(parent(&[Parent { special: true, ..HERE }]), Some(0));
        assert_eq!(parent(&[Parent { wallpaper: true, ..HERE }]), None);
        assert_eq!(parent(&[]), None);
    }

    #[test]
    fn spots() {
        let area = Rect { left: 10.0, top: 20.0, right: 110.0, bottom: 121.0 };
        let at = |way, width, height, corner| {
            let point = spot(way, width, height, &area, corner, 4);
            (point.x, point.y)
        };
        assert_eq!(at(Way::Center, 51.0, 200.0, Corner::TopLeft), (34.0, 20.0));
        assert_eq!(at(Way::Display, 200.0, 20.0, Corner::TopLeft), (-40.0, 77.0));
        assert_eq!(at(Way::Picture, 20.0, 20.0, Corner::TopRight), (86.0, 24.0));
        assert_eq!(at(Way::Picture, 20.0, 20.0, Corner::BottomLeft), (14.0, 97.0));
        assert_eq!(at(Way::Corner, 20.0, 20.0, Corner::BottomLeft), (10.0, 20.0));
    }

    #[test]
    fn corners_from_the_settings() {
        use Corner::*;
        assert_eq!([-1, 0, 1, 2, 3, 4, i32::MIN].map(Corner::new), [BottomRight, TopLeft, TopRight, BottomLeft, BottomRight, BottomRight, BottomRight]);
    }
}
