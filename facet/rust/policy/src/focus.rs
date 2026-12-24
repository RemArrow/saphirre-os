// SPDX-FileCopyrightText: 2012 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The most recently used window is at the end of each chain.
//! Window and desktop identities are opaque. Ask the caller for live window properties only as needed.

#[derive(Default)]
pub struct Focus {
    recent: Vec<usize>,
    desktops: Vec<(usize, Vec<usize>)>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Window {
    pub id: usize,
    pub tab_focus: bool,
    pub deleted: bool,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub enum Change {
    First,
    Last,
    Update,
}

#[repr(C)]
pub struct Candidate {
    pub shown: bool,
    pub activity: bool,
    pub desktop: bool,
    pub output: bool,
}

impl Candidate {
    pub fn usable(&self, activation: bool, separate: bool) -> bool {
        self.shown && self.activity && (activation || self.desktop) && (!separate || self.output)
    }
}

impl Focus {
    pub fn add_desktop(&mut self, desktop: usize) {
        self.remove_desktop(desktop);
        self.desktops.push((desktop, Vec::new()));
    }

    pub fn remove_desktop(&mut self, desktop: usize) { self.desktops.retain(|(id, _)| *id != desktop); }

    fn chain(&self, desktop: usize) -> &[usize] {
        self.desktops.iter().find(|(id, _)| *id == desktop).map_or(&[], |(_, chain)| chain)
    }

    pub fn contains(&self, window: usize, desktop: Option<usize>) -> bool {
        desktop.map_or(&self.recent[..], |id| self.chain(id)).contains(&window)
    }

    pub fn remove(&mut self, window: usize) {
        for (_, chain) in &mut self.desktops {
            chain.retain(|w| *w != window);
        }
        self.recent.retain(|w| *w != window);
    }

    pub fn update(&mut self, window: Window, change: Change, active: usize, current: usize, desktops: &[usize]) {
        if !window.tab_focus {
            self.remove(window.id);
            return;
        }
        for (id, chain) in &mut self.desktops {
            if desktops.is_empty() {
                // A sticky window only changes rank on the current desktop.
                insert(chain, window, if *id == current { change } else { Change::Update }, active);
            } else if desktops.contains(id) {
                insert(chain, window, change, active);
            } else {
                chain.retain(|w| *w != window.id);
            }
        }
        insert(&mut self.recent, window, change, active);
    }

    pub fn move_relative(&mut self, window: Window, reference: usize, before: bool, desktops: &[usize], same_app: impl Fn(usize) -> bool) {
        if window.deleted || !window.tab_focus || window.id == reference {
            return;
        }
        let shift = |chain: &mut Vec<usize>| {
            if !chain.contains(&reference) {
                return;
            }
            chain.retain(|w| *w != window.id);
            // Within an application move by one window, otherwise past the whole application.
            let within = same_app(window.id);
            let matches = |&w: &usize| if within { w == reference } else { same_app(w) };
            if before {
                if let Some(index) = chain.iter().rposition(matches) {
                    chain.insert(index + 1, window.id);
                }
            } else if let Some(index) = chain.iter().position(matches) {
                chain.insert(index, window.id);
            }
        };
        for (id, chain) in &mut self.desktops {
            if desktops.is_empty() || desktops.contains(id) {
                shift(chain);
            }
        }
        shift(&mut self.recent);
    }

    pub fn first(&self) -> usize { self.recent.first().copied().unwrap_or_default() }

    pub fn next(&self, reference: usize) -> usize {
        match self.recent.iter().position(|w| *w == reference) {
            None => self.first(),
            Some(0) => self.recent[self.recent.len() - 1],
            Some(i) => self.recent[i - 1],
        }
    }

    pub fn select(&self, desktop: usize, previous: usize, activation: bool, separate: bool, query: impl Fn(usize) -> Candidate) -> usize {
        self.chain(desktop).iter().rev().copied()
            .find(|&id| id != previous && query(id).usable(activation, separate))
            .unwrap_or_default()
    }
}

fn insert(chain: &mut Vec<usize>, window: Window, change: Change, active: usize) {
    if window.deleted {
        return;
    }
    if change == Change::Update {
        if chain.contains(&window.id) {
            return;
        }
        if active != 0 && chain.last() == Some(&active) {
            chain.insert(chain.len() - 1, window.id);
            return;
        }
    } else {
        chain.retain(|w| *w != window.id);
    }
    if change == Change::Last {
        chain.insert(0, window.id);
    } else {
        chain.push(window.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: usize) -> Window { Window { id, tab_focus: true, deleted: false } }

    #[test]
    fn sticky_and_multi_desktop() {
        let mut focus = Focus::default();
        assert_eq!(focus.next(4), 0);
        focus.add_desktop(1);
        focus.add_desktop(2);
        focus.update(window(5), Change::First, 0, 1, &[]);
        focus.update(window(6), Change::Update, 5, 1, &[]);
        focus.update(window(6), Change::First, 5, 1, &[]);
        assert_eq!(focus.chain(1), [5, 6]);
        assert_eq!(focus.chain(2), [6, 5]);
        assert_eq!(focus.next(5), 6);
        assert_eq!(focus.next(0), 5);
        focus.update(window(5), Change::Last, 0, 2, &[1, 2]);
        assert_eq!(focus.chain(2), [5, 6]);
        focus.update(Window { deleted: true, ..window(5) }, Change::First, 0, 2, &[2]);
        assert_eq!(focus.chain(1), [6]);
        assert_eq!(focus.chain(2), [5, 6]);
        focus.update(Window { tab_focus: false, ..window(5) }, Change::First, 0, 2, &[]);
        assert!(!focus.contains(5, None));
        focus.remove_desktop(1);
        assert!(!focus.contains(6, Some(1)));
    }

    #[test]
    fn group_order_and_candidates() {
        let mut focus = Focus::default();
        focus.add_desktop(1);
        for id in 1..=4 {
            focus.update(window(id), Change::First, 0, 1, &[]);
        }
        focus.move_relative(window(4), 3, false, &[], |w| w % 2 == 1);
        assert_eq!(focus.recent, [4, 1, 2, 3]);
        focus.move_relative(window(3), 1, true, &[], |w| w % 2 == 1);
        assert_eq!(focus.chain(1), [4, 1, 3, 2]);
        let query = |id| Candidate { shown: true, activity: id != 3, desktop: id != 2, output: id != 1 };
        assert_eq!(focus.select(1, 0, true, true, query), 2);
        assert_eq!(focus.select(1, 0, false, false, query), 1);
        assert_eq!(focus.select(1, 4, false, true, query), 0);
    }
}
