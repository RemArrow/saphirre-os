// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What can be done with a window of a Wayland program, and who draws its frame.
use crate::x11::{self, Decoration};

// Window types as in KWin.
const NORMAL: i32 = 0;
const DESKTOP: i32 = 1;
const DOCK: i32 = 2;
const TOOLTIP: i32 = 12;
const NOTIFICATION: i32 = 13;
const DISPLAY: i32 = 16;
const CRITICAL: i32 = 17;
const APPLET: i32 = 18;

/// The type of a window that has a role in Plasma's own protocol.
pub fn kind(role: i32) -> i32 {
    match role {
        1 => DESKTOP,
        2 => DOCK,
        3 => DISPLAY,
        4 => NOTIFICATION,
        5 => TOOLTIP,
        6 => CRITICAL,
        7 => APPLET,
        _ => NORMAL,
    }
}

/// Whether it can have the keyboard. `asks` is what panels and notifications want, which others don't get asked.
pub fn focusable(kind: Option<i32>, asks: bool, ready: bool) -> bool {
    match kind {
        Some(DISPLAY | TOOLTIP) => false,
        Some(DOCK | NOTIFICATION | CRITICAL) => asks,
        _ => ready,
    }
}

/// `fixed` is a position that the user's rules force.
pub fn movable(kind: i32, special: bool, fixed: bool, enabled: bool) -> bool { x11::movable(kind, special, true, true, fixed, enabled) }

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// `fixed` is a size that the user's rules force.
pub fn resizable(kind: i32, special: bool, fullscreen: bool, fixed: bool, least: Size, most: Size) -> bool {
    !fullscreen && (!special || kind == APPLET) && !fixed && (least.width < most.width || least.height < most.height)
}

/// `restore` and `full` are what the rules of the user make of these two states.
pub fn maximizable(kind: i32, resizable: bool, restore: i32, full: i32) -> bool { resizable && kind != APPLET && restore == 0 && full == 3 }

pub fn minimizable(kind: i32, special: bool, transient: bool, allowed: bool) -> bool { (!special || transient) && kind != APPLET && allowed }

/// The frame that a window should have. `policy` is as for X11 windows. `wish` is what the program says in the protocol that everybody
/// has (0 for no wish, 1 for no frame, 2 for its own, 3 for ours), and `old_wish` the same in KDE's older one, where there is always a wish.
pub fn decoration(policy: i32, plugin: bool, fullscreen: bool, shadows: bool, wish: Option<i32>, old_wish: Option<i32>) -> Decoration {
    use Decoration::*;
    match policy {
        _ if !plugin => Client,
        _ if fullscreen => None,
        0 => None,
        1 => match wish.or(old_wish.map(|wish| wish + 1)) {
            Some(0 | 3) => Server,
            Some(1) => None,
            _ => Client,
        },
        2 => Server,
        3 if shadows => Shadow,
        _ => Client,
    }
}

/// What the program gets to know, in the numbers of the older protocol. It should draw no frame around our shadow.
pub fn told(frame: Decoration) -> i32 {
    match frame {
        Decoration::None => 0,
        Decoration::Client => 1,
        Decoration::Shadow | Decoration::Server => 2,
    }
}

/// What is left for the program inside of our frame. There is always something.
pub fn inside(size: Size, frame: Size) -> Size {
    let left = |all: f64, frame: f64| if all - frame > 1.0 { all - frame } else { 1.0 };
    Size { width: left(size.width, frame.width), height: left(size.height, frame.height) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: Size = Size { width: 20.0, height: 20.0 };
    const LARGE: Size = Size { width: 20.0, height: 500.0 };

    #[test]
    fn roles() {
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 7, 8].map(kind), [NORMAL, DESKTOP, DOCK, DISPLAY, NOTIFICATION, TOOLTIP, CRITICAL, APPLET, NORMAL]);
        assert!(!focusable(Some(TOOLTIP), true, true));
        assert!(focusable(Some(DOCK), true, false));
        assert!(!focusable(Some(DOCK), false, true));
        assert!(focusable(None, false, true));
        assert!(!focusable(Some(APPLET), true, false));
    }

    #[test]
    fn possible_actions() {
        assert!(movable(NORMAL, false, false, true));
        assert!(!movable(DOCK, true, false, true));
        assert!(resizable(NORMAL, false, false, false, SMALL, LARGE));
        assert!(!resizable(NORMAL, false, false, false, SMALL, SMALL));
        assert!(resizable(APPLET, true, false, false, SMALL, LARGE));
        assert!(!maximizable(APPLET, true, 0, 3));
        assert!(!maximizable(NORMAL, true, 0, 1));
        assert!(minimizable(DOCK, true, true, true));
        assert!(!minimizable(APPLET, true, true, true));
    }

    #[test]
    fn frames() {
        let wish = |wish, old| decoration(1, true, false, true, wish, old);
        assert_eq!([0, 1, 2, 3].map(|new| wish(Some(new), Some(0))), [Decoration::Server, Decoration::None, Decoration::Client, Decoration::Server]);
        assert_eq!([0, 1, 2].map(|old| wish(None, Some(old))), [Decoration::None, Decoration::Client, Decoration::Server]);
        assert_eq!(wish(None, None), Decoration::Client);
        assert_eq!(decoration(3, true, false, false, None, None), Decoration::Client);
        assert_eq!(decoration(3, true, false, true, None, None), Decoration::Shadow);
        assert_eq!(decoration(2, true, true, true, None, None), Decoration::None);
        assert_eq!(decoration(2, false, true, true, None, None), Decoration::Client);
        assert_eq!(told(Decoration::Shadow), 2);
    }

    #[test]
    fn room_inside() {
        let room = inside(LARGE, SMALL);
        assert_eq!((room.width, room.height), (1.0, 480.0));
    }
}
