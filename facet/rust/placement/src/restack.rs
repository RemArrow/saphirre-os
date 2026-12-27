// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which window someone means who looks at the stack from above, where a window goes that is raised or lowered among
//! others, and what X11 gets to know of it all. Every list starts at the bottom.
use crate::{Constraints, Layered};

/// KWin's layers for wallpapers and for what is active and covers the screen.
const DESKTOP: u32 = 0;
const ACTIVE: u32 = 5;

/// What matters about a window when someone looks for one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Stacked {
    pub at: Layered,
    /// Neither closed nor one that X11 programs manage themselves.
    pub managed: bool,
    pub shown: bool,
    /// On the virtual desktop in question.
    pub desktop: bool,
    pub activity: bool,
    /// Belongs to the screen in question.
    pub screen: bool,
    /// At least a part of it is on that screen.
    pub touches: bool,
    pub wallpaper: bool,
    /// Someone can work in it: the window switcher has it, and it is no panel or the like.
    pub normal: bool,
    pub pointer: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackSearch {
    Any,
    Normal,
    Wallpaper,
    /// The one below the pointer.
    Pointer,
}

impl Stacked {
    pub fn fits(&self, wanted: StackSearch) -> bool {
        self.managed && self.shown && self.desktop && match wanted {
            StackSearch::Any => self.activity && self.screen,
            StackSearch::Normal => self.activity && self.screen && self.normal,
            // Every activity has the same.
            StackSearch::Wallpaper => self.touches && self.wallpaper,
            StackSearch::Pointer => self.activity && self.touches && self.pointer,
        }
    }
}

/// The layer of every window. If a program covers the screen, the rest of its X11 group on that screen comes along.
pub fn layers(windows: &[Layered]) -> Vec<u32> {
    let active: Vec<&Layered> = windows.iter().filter(|window| window.group != 0 && window.layer == ACTIVE).collect();
    let lifted = |window: &Layered| active.iter().any(|other| {
        (other.group, other.screen) == (window.group, window.screen) && other.window != window.window
    });
    windows.iter().map(|window| if window.layer != DESKTOP && lifted(window) { ACTIVE } else { window.layer }).collect()
}

impl Constraints {
    /// Whether nothing covers a window, apart from what always has to be above it.
    pub fn uncovered(&self, windows: &[Stacked], window: usize) -> bool {
        let layers = layers(&windows.iter().map(|other| other.at).collect::<Vec<_>>());
        let Some(own) = windows.iter().position(|other| other.at.window == window) else { return false };
        windows.iter().zip(&layers).rev()
            .filter(|(other, layer)| **layer == layers[own] && other.fits(StackSearch::Normal))
            .find(|(other, _)| other.at.window == window || !self.applies(window, other.at.window))
            .is_some_and(|(other, _)| other.at.window == window)
    }
}

/// What matters about the windows that another one goes between.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Neighbor {
    pub window: usize,
    pub layer: u32,
    /// The position in the last session. Negative if there was none.
    pub session: i32,
    pub managed: bool,
    pub closed: bool,
    /// Belongs to the program in question.
    pub related: bool,
}

impl Neighbor {
    fn open(&self) -> bool { self.managed && !self.closed }
}

/// Where a window goes that a program lowers: below everything else of this program. The window itself is not in the list.
pub fn below_program(others: &[Neighbor]) -> usize { others.iter().position(|other| other.open() && other.related).unwrap_or(0) }

/// Which window a program's window goes above when the program raises it. None if it is the highest one already.
pub fn above_program(others: &[Neighbor], window: usize) -> Option<usize> {
    let found = others.iter().rposition(|other| other.open() && (other.window == window || other.related))?;
    (others[found].window != window).then_some(found)
}

/// The lowest window of the active program. A new window goes below that one, so that it covers nothing of this program.
pub fn lowest_active(others: &[Neighbor], layer: u32) -> Option<usize> {
    others.iter().position(|other| other.managed && other.layer == layer && other.related)
}

/// Where a window goes that had this position in the last session.
pub fn restored(others: &[Neighbor], session: i32) -> usize {
    others.iter().position(|other| other.open() && other.session > session).unwrap_or(others.len())
}

/// Sorts windows as they are in the stack. Those that aren't in it stay in front.
pub fn sort(stack: &[usize], list: &mut Vec<usize>) {
    if list.len() < 2 {
        return;
    }
    for window in stack {
        let before = list.len();
        list.retain(|other| other != window);
        if list.len() < before {
            list.push(*window);
        }
    }
}

/// An X11 window in the stack. `hidden` ones are only there for their preview.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Mapped {
    pub window: u32,
    pub hidden: bool,
}

/// The order for the X server, which starts at the top. Windows that programs manage themselves stay above `roof`. Below `floor` are
/// those that should not be there at all, so that they are in nobody's way.
pub fn server_order(windows: &[Mapped], overlays: &[u32], roof: u32, floor: u32) -> Vec<u32> {
    let part = |hidden| windows.iter().rev().filter(move |window| window.hidden == hidden).map(|window| window.window);
    let mut order = vec![roof];
    order.extend(overlays);
    order.extend(part(false));
    order.push(floor);
    order.extend(part(true));
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stacked(window: usize) -> Stacked {
        let at = Layered { window, layer: 2, ..Default::default() };
        Stacked { at, managed: true, shown: true, desktop: true, activity: true, screen: true, touches: true, normal: true, ..Default::default() }
    }

    #[test]
    fn looking_for_windows() {
        let wallpaper = Stacked { wallpaper: true, normal: false, activity: false, ..stacked(1) };
        let panel = Stacked { normal: false, ..stacked(3) };
        let windows = [wallpaper, Stacked { pointer: true, ..stacked(2) }, panel, Stacked { shown: false, ..stacked(4) }];
        let fit = |wanted| windows.map(|window| window.fits(wanted));
        assert_eq!(fit(StackSearch::Any), [false, true, true, false]);
        assert_eq!(fit(StackSearch::Normal), [false, true, false, false]);
        assert_eq!(fit(StackSearch::Wallpaper), [true, false, false, false]);
        assert_eq!(fit(StackSearch::Pointer), [false, true, false, false]);
    }

    #[test]
    fn a_group_comes_along() {
        let window = |window, layer, group, screen| Layered { window, layer, group, screen };
        let windows = [window(1, 0, 7, 1), window(2, 2, 7, 1), window(3, ACTIVE, 7, 1), window(4, 2, 7, 2), window(5, 2, 0, 1), window(6, 9, 7, 1)];
        assert_eq!(layers(&windows), [0, ACTIVE, ACTIVE, 2, 2, ACTIVE]);
    }

    #[test]
    fn covered_windows() {
        let mut constraints = Constraints::default();
        let windows = [stacked(1), stacked(2), stacked(3)];
        assert!(constraints.uncovered(&windows, 3));
        assert!(!constraints.uncovered(&windows, 1));
        constraints.add(1, 3);
        assert!(!constraints.uncovered(&windows, 1));
        constraints.add(3, 2);
        assert!(constraints.uncovered(&windows, 1));
        assert!(!constraints.uncovered(&windows, 9));
        // A panel covers nothing, and is never covered itself.
        let panel = Stacked { normal: false, ..stacked(4) };
        assert!(constraints.uncovered(&[stacked(3), panel], 3));
        assert!(!constraints.uncovered(&[stacked(3), panel], 4));
    }

    #[test]
    fn within_a_program() {
        let other = |window, related| Neighbor { window, related, managed: true, ..Default::default() };
        let windows = [other(1, false), other(2, true), other(3, false), other(4, true)];
        assert_eq!(below_program(&windows), 1);
        assert_eq!(below_program(&windows[..1]), 0);
        assert_eq!(above_program(&windows, 1), Some(3));
        assert_eq!(above_program(&windows, 4), None);
        assert_eq!(above_program(&windows[..1], 9), None);
        assert_eq!(lowest_active(&windows, 0), Some(1));
        assert_eq!(lowest_active(&windows, 3), None);
        let closed = Neighbor { closed: true, ..other(5, true) };
        assert_eq!(below_program(&[other(1, false), closed]), 0);
        assert_eq!(lowest_active(&[other(1, false), closed], 0), Some(1));
    }

    #[test]
    fn order_of_the_last_session() {
        let other = |session| Neighbor { session, managed: true, ..Default::default() };
        assert_eq!(restored(&[other(1), other(-1), other(5)], 3), 2);
        assert_eq!(restored(&[other(1), other(3)], 3), 2);
        assert_eq!(restored(&[Neighbor { managed: false, ..other(8) }], 3), 1);
    }

    #[test]
    fn sorted_like_the_stack() {
        let mut list = vec![3, 9, 1, 2];
        sort(&[1, 2, 3], &mut list);
        assert_eq!(list, [9, 1, 2, 3]);
        let mut twice = vec![3, 1, 3];
        sort(&[1, 2, 3], &mut twice);
        assert_eq!(twice, [1, 3]);
    }

    #[test]
    fn what_the_server_gets() {
        let window = |window, hidden| Mapped { window, hidden };
        assert_eq!(server_order(&[window(1, false), window(2, true), window(3, false)], &[8], 100, 0), [100, 8, 3, 1, 0, 2]);
    }
}
