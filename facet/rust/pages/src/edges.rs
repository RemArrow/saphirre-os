// SPDX-FileCopyrightText: 2008 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
// SPDX-FileCopyrightText: 2020 Cyril Rossi <cyril.rossi@enioka.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pages for the edges of the screen, for the mouse and for fingers. Edges have the numbers of `ElectricBorder`, and what
//! they are for has the number that it has in the menu: first the actions with those of `ElectricBorderAction`, then what KWin
//! itself has to offer, then effects and scripts. Each edge is for one thing, but the settings of most things have a list of
//! edges, and nobody says that these agree.

use crate::{Words, plain};
use std::ffi::CStr;

pub const COUNT: usize = 8;
/// In a list of edges, this means that there is none.
pub const NONE: i32 = 9;
/// What the settings call the edges.
pub const NAMES: [&CStr; COUNT] = [c"Top", c"TopRight", c"Right", c"BottomRight", c"Bottom", c"BottomLeft", c"Left", c"TopLeft"];

/// Something that an edge can be for.
#[derive(Clone, Copy, Debug)]
pub struct Task {
    /// Has "%1" in it for `of`.
    pub name: Words,
    pub of: Option<&'static CStr>,
    /// What the setting of an edge says then
    pub action: Option<&'static CStr>,
    /// The setting with a list of edges for it. For fingers there is "Touch" in front of it.
    pub setting: Option<&'static CStr>,
    /// Works only while this effect is on.
    pub effect: Option<&'static CStr>,
    /// Works only if windows don't get the focus just because the pointer is there.
    pub click: bool,
}

const fn action(name: &'static CStr, action: &'static CStr) -> Task { Task { name: plain(name), of: None, action: Some(action), setting: None, effect: None, click: false } }
const fn task(name: &'static CStr, setting: &'static CStr) -> Task { Task { name: plain(name), of: None, action: None, setting: Some(setting), effect: None, click: false } }
const WINDOWS: Option<&CStr> = Some(c"Present Windows");

pub const TASKS: [Task; 13] = [
    action(c"No Action", c"None"),
    action(c"Peek at Desktop", c"ShowDesktop"),
    action(c"Lock Screen", c"LockScreen"),
    action(c"Show KRunner", c"KRunner"),
    action(c"Activity Manager", c"ActivityManager"),
    action(c"Application Launcher", c"ApplicationLauncher"),
    Task { of: WINDOWS, effect: Some(c"windowview"), ..task(c"%1 - All Desktops", c"BorderActivateAll") },
    Task { of: WINDOWS, effect: Some(c"windowview"), ..task(c"%1 - Current Desktop", c"BorderActivatePresentWindows") },
    // KWin offers this one also without the effect.
    Task { of: WINDOWS, ..task(c"%1 - Current Application", c"BorderActivateClass") },
    Task { effect: Some(c"overview"), ..task(c"Overview", c"BorderActivateOverview") },
    Task { effect: Some(c"overview"), ..task(c"Grid", c"BorderActivateGrid") },
    Task { click: true, ..task(c"Toggle window switching", c"BorderActivateTabBox") },
    Task { click: true, ..task(c"Toggle alternative window switching", c"BorderAlternativeActivate") },
];

fn edge(number: i32) -> Option<usize> { usize::try_from(number).ok().filter(|edge| *edge < COUNT) }

/// Gives edges to a task. Whoever had them before loses them.
pub fn give(edges: &mut [i32; COUNT], to: i32, list: &[i32]) { list.iter().filter_map(|number| edge(*number)).for_each(|edge| edges[edge] = to); }

/// The list of edges that a task has, if the settings said `before` until now. Only edges that aren't for the same as they
/// `had` been come and go. Everything else stays, also numbers that mean nothing to us, and an edge that two lists have.
pub fn list(edges: &[i32; COUNT], had: &[i32; COUNT], of: i32, before: &[i32]) -> Vec<i32> {
    let now = |number: i32| edge(number).filter(|edge| edges[*edge] != had[*edge]).map(|edge| edges[edge]);
    let new: Vec<i32> = (0..COUNT as i32).filter(|number| now(*number) == Some(of) && !before.contains(number)).collect();
    let is_gone = |number: i32| now(number).is_some_and(|task| task != of);
    if new.is_empty() && !before.iter().any(|number| is_gone(*number)) {
        return before.to_vec();
    }
    let stay = before.iter().copied().filter(|number| !is_gone(*number) && !(COUNT as i32..=NONE).contains(number));
    let list: Vec<i32> = stay.chain(new).collect();
    if list.is_empty() { vec![NONE] } else { list }
}

/// What the setting of an edge says from now on, or nothing if it can stay: the name of something that we don't know is no
/// reason to forget it, as long as nobody has given the edge another task than it had. Tasks that aren't actions have lists
/// instead.
pub fn written(task: i32, had: i32, before: &[u16]) -> Option<&'static CStr> {
    let name = usize::try_from(task).ok().and_then(|task| TASKS.get(task)).and_then(|task| task.action);
    let known = before.is_empty() || facet_edges::action(before) != 0 || String::from_utf16_lossy(before).eq_ignore_ascii_case("none");
    if task == had && !known { None } else { name.or(TASKS[0].action) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u16> { text.encode_utf16().collect() }

    #[test]
    fn actions_mean_the_same_to_the_window_manager() {
        for (number, task) in TASKS.iter().enumerate() {
            assert!(task.action.is_some() != task.setting.is_some());
            if let Some(name) = task.action {
                assert_eq!(facet_edges::action(&utf16(name.to_str().unwrap())), number as i32);
                assert_eq!(written(number as i32, 0, &[]), Some(name));
            }
            assert_eq!(task.name.text.to_str().unwrap().contains("%1"), task.of.is_some());
        }
    }

    #[test]
    fn edges_belong_to_the_last_one() {
        let mut edges = [-1; COUNT];
        give(&mut edges, 9, &[7, 0]);
        give(&mut edges, 10, &[0, 8, 9, -1, 42, i32::MIN]);
        assert_eq!(edges, [10, -1, -1, -1, -1, -1, -1, 9]);
    }

    #[test]
    fn lists_only_change_where_somebody_did() {
        let had = [0, 0, 0, 11, 11, 0, 0, 9];
        for before in [&[7, 0, 0][..], &[], &[9], &[8, 9, 42, -3], &[3, 7]] {
            assert_eq!(list(&had, &had, 9, before), before);
        }
        // The top edge gets something, and the one at the right below another one.
        let now = [9, 0, 0, 10, 11, 0, 0, 9];
        assert_eq!(list(&now, &had, 9, &[7, 9, -1]), [7, -1, 0]);
        assert_eq!(list(&now, &had, 9, &[9]), [0]);
        assert_eq!(list(&now, &had, 10, &[]), [3]);
        assert_eq!(list(&now, &had, 11, &[4, 3]), [4]);
        assert_eq!(list(&now, &had, 11, &[3]), [NONE]);
        // Another list has it as well, which nobody could see.
        assert_eq!(list(&now, &had, 12, &[3, 7]), [7]);
    }

    #[test]
    fn what_nobody_knows_stays() {
        assert_eq!(list(&[4; COUNT], &[5; COUNT], 5, &[0, 42, 8, 9, -7]), [42, -7]);
        assert_eq!(written(0, 0, &utf16("Dance")), None);
        assert_eq!(written(2, 0, &utf16("Dance")), Some(c"LockScreen"));
        // Something with a list has it as well, or somebody wants that now, or nothing any more.
        assert_eq!(written(9, 9, &utf16("Dance")), None);
        assert_eq!(written(9, 0, &utf16("Dance")), Some(c"None"));
        assert_eq!(written(0, 9, &utf16("Dance")), Some(c"None"));
        assert_eq!(written(0, 0, &utf16("lockscreen")), Some(c"None"));
        assert_eq!(written(0, 0, &utf16("nOnE")), Some(c"None"));
        assert_eq!(written(-1, -1, &utf16("KRunner")), Some(c"None"));
    }
}
