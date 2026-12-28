// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a program can ask for through X11, and what it gets.
pub mod event;
pub mod group;
pub mod manage;
pub mod request;
pub mod time;

// Window types as in KWin and NET.
const NORMAL: i32 = 0;
const DESKTOP: i32 = 1;
const DOCK: i32 = 2;
const TOOLBAR: i32 = 3;
const MENU: i32 = 4;
const DIALOG: i32 = 5;
const TOP_MENU: i32 = 7;
const UTILITY: i32 = 8;
const SPLASH: i32 = 9;
const NOTIFICATION: i32 = 13;
const DISPLAY: i32 = 16;
const CRITICAL: i32 = 17;
const APPLET: i32 = 18;

/// Whether a window comes without a frame, as long as its Motif hints say nothing else. The type "override" is only good for that.
pub fn frameless(kind: i32, override_hint: bool) -> bool {
    override_hint || matches!(kind, DESKTOP | DOCK | TOP_MENU | SPLASH | NOTIFICATION | DISPLAY | CRITICAL | APPLET)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decoration {
    None,
    Client,
    Shadow,
    Server,
}

/// The frame that a window should have. `policy` is KWin's `DecorationPolicy`: none, what the program wants, always a frame, or
/// a frame and at least a shadow. A `bare` window wants none, and one with `extents` draws its own.
pub fn decoration(policy: i32, plugin: bool, fullscreen: bool, bare: bool, extents: bool, shadows: bool) -> Decoration {
    use Decoration::*;
    match policy {
        _ if !plugin => Client,
        _ if fullscreen => None,
        1 if extents => Client,
        1 if bare => None,
        3 if bare => if shadows { Shadow } else { Client },
        1..=3 => Server,
        _ => None,
    }
}

/// Whether the user may move it. Programs that know nothing of the newer rules for window managers say it with Motif hints.
pub fn movable(kind: i32, special: bool, net: bool, motif: bool, fixed: bool, enabled: bool) -> bool {
    (net || motif) && (!special || matches!(kind, TOOLBAR | SPLASH)) && !fixed && enabled
}

/// A dialog whose parents are all minimized has to be able to follow them.
pub fn minimizable(kind: i32, special: bool, transient: bool, allowed: bool, shown_parent: bool, tab: bool) -> bool {
    (!special || transient) && kind != APPLET && allowed && (transient && !shown_parent || tab)
}

/// `restore` and `full` are what the rules of the user make of these two states.
pub fn maximizable(kind: i32, resizable: bool, restore: i32, full: i32) -> bool {
    resizable && !matches!(kind, TOOLBAR | APPLET) && restore == 0 && full != 0
}

/// Programs ask for the whole screen even for windows of a fixed size.
pub fn fullscreen(kind: i32, allowed: bool) -> bool { allowed && matches!(kind, NORMAL | DIALOG) }

/// What panels and pagers offer, in the bits of `NET::Action`. Changing desktops is always there. Maximizing means both axes.
pub fn actions(movable: bool, resize: bool, minimize: bool, maximize: bool, full: bool, close: bool) -> u32 {
    256 | u32::from(movable) | u32::from(resize) << 1 | u32::from(minimize) << 2
        | (if maximize { 96 } else { 0 }) | u32::from(full) << 7 | u32::from(close) << 9
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        assert!(frameless(SPLASH, false));
        assert!(frameless(NORMAL, true));
        assert_eq!(decoration(1, true, false, true, true, false), Decoration::Client);
        assert_eq!(decoration(3, true, false, true, false, true), Decoration::Shadow);
        assert_eq!(decoration(2, false, true, false, false, false), Decoration::Client);
    }

    #[test]
    fn special_windows() {
        assert!(movable(SPLASH, true, true, false, false, true));
        assert!(!maximizable(TOOLBAR, true, 0, 3));
        assert!(minimizable(UTILITY, false, true, true, false, false));
        assert!(!minimizable(APPLET, true, true, true, false, true));
        assert_eq!(actions(false, false, false, true, false, false), 256 | 96);
    }
}
