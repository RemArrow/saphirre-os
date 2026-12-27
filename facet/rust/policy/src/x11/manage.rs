// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{DESKTOP, SPLASH};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Start {
    pub restore: bool,
    pub placed: bool,
    pub ignore_position: bool,
    pub minimized: bool,
}

pub fn start(mapped: bool, session: bool, minimized: bool, iconic: bool, kind: i32, transient: bool, net: bool) -> Start {
    let restore = mapped || session;
    let placed = restore || kind == DESKTOP;
    // Even a dialog with parents may give its position. Only a splash normally has to use placement.
    let ignore_position = placed || kind == SPLASH && (!transient || net);
    Start { restore, placed, ignore_position, minimized: if session { minimized } else { !mapped && iconic } }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Parent {
    pub special: bool,
    pub current: bool,
    pub all: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop { All, Current, Session, Parent }

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Home {
    pub desktop: Desktop,
    pub parent: usize,
}

/// The last eligible parent gives the activities even when an earlier parent decides the desktop.
pub fn home(parents: &[Parent], modal: bool, desktop: bool, session: bool, all: bool, saved: bool) -> Home {
    use Desktop::*;
    let mut home = Home { desktop: if desktop { All } else { Current }, parent: parents.len() };
    if session {
        if all { home.desktop = All; } else if saved { home.desktop = Session; }
        return home;
    }
    let mut anywhere = false;
    let mut here = false;
    for (index, parent) in parents.iter().enumerate() {
        if parents.len() > 1 && parent.special && !modal {
            continue;
        }
        anywhere |= parent.all;
        here |= parent.current;
        home.parent = index;
        home.desktop = if anywhere { All } else if here { Current } else { Parent };
    }
    home
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon {
    pub minimized: bool,
    pub attention: bool,
}

/// The second check includes ancestors that have been taken out of the direct parent list.
pub fn icon(minimized: bool, parents: bool, shown: bool, saving: bool, visible_ancestor: bool) -> Icon {
    let keep = minimized && !shown;
    let attention = !keep && parents && !saving && !visible_ancestor;
    Icon { minimized: keep || attention, attention }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Show {
    pub allow: bool,
    pub switch_desktop: bool,
    pub override_activity: bool,
    pub under_active: bool,
}

pub fn show(mapped: bool, session: bool, active: bool, occupied: bool, stacked: bool, allowed: bool, saving: bool) -> Show {
    let allow = if session { active && !occupied } else { allowed };
    let new = !mapped && !session;
    Show { allow, switch_desktop: new && (allow || saving), override_activity: new && saving, under_active: !mapped && !allow && !stacked }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus { Leave, Ask, Attention }

pub fn focus(mapped: bool, session: bool, special: bool, allow: bool, current: bool, wants: bool) -> Focus {
    match () {
        _ if mapped || special => Focus::Leave,
        _ if allow && current => if wants { Focus::Ask } else { Focus::Leave },
        _ if !session => Focus::Attention,
        _ => Focus::Leave,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility { Hide, Keep, Show }

pub fn visibility(minimized: bool, powered: bool, desktop: bool, locked: bool, activity: bool) -> Visibility {
    if minimized || !powered { Visibility::Hide } else if !desktop || locked || !activity { Visibility::Keep } else { Visibility::Show }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splash_and_session() {
        assert!(start(false, false, false, true, SPLASH, false, false).ignore_position);
        assert!(!start(false, false, false, true, SPLASH, true, false).ignore_position);
        let saved = start(true, true, true, false, SPLASH, true, false);
        assert!(saved.minimized && saved.placed && saved.restore);
        assert!(!show(false, true, true, true, false, true, false).allow);
    }

    #[test]
    fn parents_in_order() {
        let other = Parent { all: false, current: false, special: false };
        let parents = [Parent { current: true, ..other }, other, Parent { all: true, special: true, ..other }];
        let first = home(&parents, false, false, false, false, false);
        assert_eq!((first.desktop, first.parent), (Desktop::Current, 1));
        assert_eq!(home(&parents, true, false, false, false, false).desktop, Desktop::All);
        assert_eq!(home(&parents, true, true, true, false, true).desktop, Desktop::Session);
        assert_eq!(home(&[], false, true, true, false, false).desktop, Desktop::All);
        assert_eq!(icon(true, true, true, false, true), Icon { minimized: false, attention: false });
        assert!(icon(false, true, false, false, false).attention);
        assert!(!icon(false, true, false, true, false).minimized);
    }
}
