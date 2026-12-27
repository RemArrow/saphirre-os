// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2009 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window switcher (Alt+Tab): which windows it lists, which one comes next, and what a key does to it.
//! Windows are opaque numbers, and 0 is none.

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub id: usize,
    /// The dialog that has to be answered before the window can be used.
    pub modal: usize,
    pub modal_minimized: bool,
    pub minimized: bool,
    pub on_desktop: bool,
    pub on_activity: bool,
    pub on_screen: bool,
    /// Whether it can be switched to at all.
    pub offered: bool,
}

/// The settings are as in `TabBoxConfig`, but nobody checks what the settings file says, so they can be any number.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub desktops: i32,
    pub activities: i32,
    pub applications: i32,
    pub minimized: i32,
    pub screens: i32,
    pub active: usize,
    /// The window that comes first wherever it was.
    pub first: usize,
    /// The entry for the desktop itself.
    pub desktop: usize,
    pub minimized_last: bool,
}

const ONE_PER_APPLICATION: i32 = 1;
const CURRENT_APPLICATION: i32 = 2;

/// The windows to list, out of all of them in their order. `same` tells whether two windows are of one application.
pub fn list(windows: &[Window], rules: &Rules, same: impl Fn(usize, usize) -> bool) -> Vec<usize> {
    let mut list: Vec<(usize, bool)> = Vec::with_capacity(windows.len() + 1);
    for window in windows {
        // Everything, only what is here, or only what isn't.
        let place = |setting, here: bool| match setting {
            0 => true,
            2 => !here,
            _ => here,
        };
        let fits = window.offered
            && place(rules.desktops, window.on_desktop)
            && place(rules.activities, window.on_activity)
            && place(rules.screens, window.on_screen)
            && match rules.minimized {
                1 => !window.minimized,
                2 => window.minimized,
                _ => true,
            }
            && match rules.applications {
                ONE_PER_APPLICATION => !list.iter().any(|(other, _)| same(*other, window.id)),
                CURRENT_APPLICATION => rules.active != 0 && same(rules.active, window.id),
                _ => true,
            };
        if !fits {
            continue;
        }
        // A dialog stands for the window that waits for it.
        let add = if window.modal == 0 || window.modal == window.id {
            (window.id, window.minimized)
        } else if list.iter().all(|(other, _)| *other != window.modal) {
            (window.modal, window.modal_minimized)
        } else {
            continue;
        };
        if add.0 == rules.first {
            list.retain(|(other, _)| *other != add.0);
            list.insert(0, add);
        } else {
            list.push(add);
        }
    }
    if rules.minimized_last {
        list.sort_by_key(|(_, minimized)| *minimized);
    }
    if !list.is_empty() && rules.applications != CURRENT_APPLICATION && rules.desktop != 0 {
        list.push((rules.desktop, false));
    }
    list.into_iter().map(|(id, _)| id).collect()
}

/// The row next to this one, around the end. There is no row -1, it means that none is chosen yet. An empty list has a
/// first row, too, and goes on from there.
pub fn step(row: i32, count: i32, forward: bool) -> i32 {
    match (count, forward) {
        (0, true) => row + 1,
        (0, false) => if row > 0 { row - 1 } else { row },
        (_, true) => if row + 1 < count { row + 1 } else { 0 },
        (_, false) => if row > 0 { (row - 1).min(count - 1) } else { count - 1 },
    }
}

/// How a window counts for [`beside`].
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Turn {
    /// It has a place in the order.
    pub counts: bool,
    /// It can have its turn now.
    pub ready: bool,
}

/// The next window that is ready, around the end. It is the same one again if none of the others is, and none if there
/// are no others.
pub fn beside(windows: &[Turn], from: usize, forward: bool) -> Option<usize> {
    let others = (1..windows.len()).map(|i| (from + if forward { i } else { windows.len() - i }) % windows.len());
    let mut alone = true;
    for i in others.filter(|i| windows[*i].counts) {
        if windows[i].ready {
            return Some(i);
        }
        alone = false;
    }
    (!alone).then_some(from)
}

// As in Qt.
const SHIFT: u32 = 0x0200_0000;
const KEY: u32 = 0x01ff_ffff;
const ESCAPE: u32 = 0x0100_0000;
const TAB: u32 = 0x0100_0001;
const BACKTAB: u32 = 0x0100_0002;

/// What a key does to the switcher when it's open.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Nothing,
    /// Close it, and stay where one was.
    Cancel,
    /// The list gets the key.
    Pass,
    /// Take what is chosen, and go on in another mode.
    Change,
    Step,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Press {
    /// As in `QKeyCombination`
    pub key: u32,
    /// Two shortcuts belong to each mode.
    pub mode: u32,
    pub row: i32,
    pub rows: i32,
    /// Because somebody holds the key
    pub repeated: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub deed: Deed,
    pub forward: bool,
    pub mode: u32,
}

pub fn press(press: &Press, shortcuts: &[&[u32]]) -> Answer {
    let answer = |deed| Answer { deed, forward: false, mode: press.mode };
    let Some(which) = shortcut(press.key, shortcuts, press.mode as usize) else {
        return answer(if press.key & KEY == ESCAPE { Deed::Cancel } else { Deed::Pass });
    };
    let (mode, forward) = (which as u32 / 2, which % 2 == 0);
    if mode != press.mode {
        return Answer { deed: Deed::Change, forward, mode };
    }
    // Somebody who holds the key stops at the end of the list.
    let end = if forward { press.rows - 1 } else { 0 };
    Answer { forward, ..answer(if press.repeated && press.row == end { Deed::Nothing } else { Deed::Step }) }
}

/// The steps for a turn of the wheel over the list, more than none for forward. `rest` is what earlier turns have left over:
/// a wheel can be finer than a step.
pub fn wheel(rest: &mut i32, x: i32, y: i32) -> i32 {
    const STEP: i32 = 120;
    // Under X11 it can also be the other direction.
    let turned = rest.wrapping_add(if x.wrapping_abs() > y.wrapping_abs() { x } else { y });
    *rest = turned % STEP;
    -(turned / STEP)
}

/// The number of the shortcut that a key belongs to. They come in pairs, forward and backward, and the pair `current` is
/// asked first. The key is as in `QKeyCombination`.
fn shortcut(key: u32, shortcuts: &[&[u32]], current: usize) -> Option<usize> {
    let pairs = shortcuts.len() / 2;
    (0..pairs).map(|i| (current + i) % pairs * 2).find_map(|pair| {
        let has = |key| (pair..pair + 2).find(|i| shortcuts[*i].contains(&key));
        let either = |a, b| (pair..pair + 2).find(|i| shortcuts[*i].contains(&a) || shortcuts[*i].contains(&b));
        has(key).or_else(|| {
            if key & SHIFT == 0 {
                return None;
            }
            // Shift turns Tab into Backtab, and shortcuts are written either way.
            let modifiers = key & !KEY;
            let tab = matches!(key & KEY, TAB | BACKTAB).then(|| either(modifiers | BACKTAB, modifiers | TAB)).flatten();
            // Shift can also be a part of the letter: Alt+~ arrives as Alt+Shift+~.
            tab.or_else(|| has(key & !SHIFT))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: Rules = Rules { desktops: 1, activities: 1, applications: 0, minimized: 0, screens: 0, active: 0, first: 0, desktop: 0, minimized_last: false };

    fn window(id: usize) -> Window {
        Window { id, modal: 0, modal_minimized: false, minimized: false, on_desktop: true, on_activity: true, on_screen: true, offered: true }
    }

    // Windows 10 to 19 are of one application, and so on.
    fn listed(windows: &[Window], rules: Rules) -> Vec<usize> { list(windows, &rules, |a, b| a / 10 == b / 10) }

    #[test]
    fn filters() {
        let mut all = [window(10), window(11), window(20), window(30)];
        assert_eq!(listed(&all, RULES), [10, 11, 20, 30]);
        assert_eq!(listed(&all, Rules { applications: 1, ..RULES }), [10, 20, 30]);
        assert_eq!(listed(&all, Rules { applications: 2, active: 12, ..RULES }), [10, 11]);
        assert_eq!(listed(&all, Rules { applications: 2, ..RULES }), [0; 0]);
        all[0].on_desktop = false;
        all[1].minimized = true;
        all[2].on_screen = false;
        all[3].on_activity = false;
        assert_eq!(listed(&all, RULES), [11, 20]);
        assert_eq!(listed(&all, Rules { desktops: 2, ..RULES }), [10]);
        assert_eq!(listed(&all, Rules { desktops: 0, activities: 0, ..RULES }), [10, 11, 20, 30]);
        assert_eq!(listed(&all, Rules { desktops: 7, minimized: 1, ..RULES }), [20]);
        assert_eq!(listed(&all, Rules { minimized: 2, ..RULES }), [11]);
        assert_eq!(listed(&all, Rules { screens: 2, ..RULES }), [20]);
        assert_eq!(listed(&all, Rules { screens: 1, ..RULES }), [11]);
        all[2].offered = false;
        assert_eq!(listed(&all, RULES), [11]);
    }

    #[test]
    fn order() {
        let mut all = [window(10), window(20), window(30)];
        all[0].minimized = true;
        assert_eq!(listed(&all, Rules { first: 30, ..RULES }), [30, 10, 20]);
        assert_eq!(listed(&all, Rules { minimized_last: true, desktop: 5, ..RULES }), [20, 30, 10, 5]);
        assert_eq!(listed(&all, Rules { applications: 2, active: 10, desktop: 5, ..RULES }), [10]);
        assert_eq!(listed(&[], Rules { desktop: 5, ..RULES }), [0; 0]);
    }

    #[test]
    fn dialogs() {
        let mut all = [window(10), window(11), window(20)];
        all[0].modal = 15;
        all[1].modal = 15;
        assert_eq!(listed(&all, RULES), [15, 20]);
        // One that comes later is there twice, unless it is the first.
        all[1] = window(15);
        assert_eq!(listed(&all, RULES), [15, 15, 20]);
        assert_eq!(listed(&all, Rules { first: 15, ..RULES }), [15, 20]);
    }

    #[test]
    fn steps() {
        assert_eq!([-1, 0, 2, 5].map(|row| step(row, 3, true)), [0, 1, 0, 0]);
        assert_eq!([-1, 0, 2, 5].map(|row| step(row, 3, false)), [2, 2, 1, 2]);
        assert_eq!([-1, 0, 2].map(|row| step(row, 0, true)), [0, 1, 3]);
        assert_eq!([-1, 0, 2].map(|row| step(row, 0, false)), [-1, 0, 1]);
    }

    #[test]
    fn turns() {
        let [ready, waits, other] = [(true, true), (true, false), (false, true)].map(|(counts, ready)| Turn { counts, ready });
        let all = [ready, waits, other, ready, waits];
        assert_eq!(beside(&all, 0, true), Some(3));
        assert_eq!(beside(&all, 3, true), Some(0));
        assert_eq!(beside(&all, 0, false), Some(3));
        assert_eq!(beside(&all, 3, false), Some(0));
        assert_eq!(beside(&[ready, waits, other], 0, true), Some(0));
        assert_eq!(beside(&[ready, other], 0, true), None);
        assert_eq!(beside(&[ready], 0, false), None);
    }

    #[test]
    fn keys() {
        const ALT: u32 = 0x0800_0000;
        const TILDE: u32 = 0x7e;
        let shortcuts: [&[u32]; 4] = [&[ALT | TAB], &[ALT | SHIFT | TAB], &[ALT | 0x60, ALT | TAB], &[ALT | TILDE]];
        assert_eq!(shortcut(ALT | TAB, &shortcuts, 0), Some(0));
        assert_eq!(shortcut(ALT | TAB, &shortcuts, 1), Some(2));
        assert_eq!(shortcut(ALT | SHIFT | BACKTAB, &shortcuts, 0), Some(1));
        assert_eq!(shortcut(ALT | SHIFT | TILDE, &shortcuts, 0), Some(3));
        assert_eq!(shortcut(ALT | 0x61, &shortcuts, 0), None);
        assert_eq!(shortcut(TAB, &shortcuts, 0), None);

        let now = Press { key: ALT | TAB, mode: 0, row: 2, rows: 3, repeated: false };
        let does = |now: Press| { let a = press(&now, &shortcuts); (a.deed, a.forward, a.mode) };
        assert_eq!(does(now), (Deed::Step, true, 0));
        assert_eq!(does(Press { repeated: true, ..now }), (Deed::Nothing, true, 0));
        assert_eq!(does(Press { repeated: true, row: 0, ..now }), (Deed::Step, true, 0));
        assert_eq!(does(Press { repeated: true, row: 0, key: ALT | SHIFT | TAB, ..now }), (Deed::Nothing, false, 0));
        assert_eq!(does(Press { key: ALT | TILDE, ..now }), (Deed::Change, false, 1));
        assert_eq!(does(Press { key: ALT | ESCAPE, ..now }), (Deed::Cancel, false, 0));
        assert_eq!(does(Press { key: ALT | 0x61, mode: 1, ..now }), (Deed::Pass, false, 1));
    }

    #[test]
    fn turning_the_wheel() {
        let mut rest = 0;
        assert_eq!([(0, -120), (0, -60), (10, -60), (0, 119), (0, 1), (300, -5)].map(|(x, y)| wheel(&mut rest, x, y)), [1, 0, 1, 0, -1, -2]);
        assert_eq!(rest, 60);
    }
}
