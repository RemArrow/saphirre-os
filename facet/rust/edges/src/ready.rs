// SPDX-FileCopyrightText: 2011 Arthur Arlt <a.arlt@stud.uni-heidelberg.de>
// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{BOTTOM, Border, LEFT, RIGHT, TOP};

// ElectricBorderAction
const NO_ACTION: i32 = 0;
const SHOW_DESKTOP: i32 = 1;
const APPLICATION_LAUNCHER: i32 = 5;

/// What the pointer is doing, and what an edge is there for.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Uses {
    /// The pointer can't get there, because a window holds it.
    pub confined: bool,
    /// Something is dragged and dropped.
    pub dragging: bool,
    pub pressed: bool,
    /// A window is moved, not just resized.
    pub moving: bool,
    /// Edges lead to other desktops, not only with a window.
    pub switching: bool,
    /// This one leads to another desktop now.
    pub leads_on: bool,
    pub panel: bool,
    pub callbacks: bool,
    pub action: i32,
}

impl Uses {
    /// Whether the pointer can do something at the edge now.
    pub fn ready(&self) -> bool {
        let fits = if self.dragging {
            // Most actions can't deal with it yet, but these two can.
            self.switching || matches!(self.action, NO_ACTION | SHOW_DESKTOP | APPLICATION_LAUNCHER)
        } else {
            // Pulling a scroll bar all the way to the edge is no wish to use the edge.
            !self.pressed || self.moving
        };
        !self.confined && fits && (self.panel || self.leads_on || self.callbacks || self.action != NO_ACTION)
    }
}

/// What an edge is good for when the pointer has pushed long enough.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Nothing,
    Desktop,
    /// The hidden panel there shows up.
    Panel,
    /// The edge's action or somebody who waits for it. If there is none, it leads to another desktop, if edges do that.
    Action,
}

/// `held`: somebody moves or resizes a window. `with_windows`: edges lead to other desktops then.
pub fn purpose(held: bool, resizing: bool, with_windows: bool, panel: bool) -> Use {
    match (held, panel) {
        (true, _) if with_windows && !resizing => Use::Desktop,
        // Nobody wants to lock the screen with a window in the hand.
        (true, _) => Use::Nothing,
        (false, true) => Use::Panel,
        (false, false) => Use::Action,
    }
}

/// What the settings file says about edges. Times are in milliseconds.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub delay: i64,
    pub cooldown: i64,
    /// Edges always lead to other desktops, or only with a window.
    pub always: bool,
    pub with_windows: bool,
}

impl Settings {
    pub fn read(&mut self, delay: i32, cooldown: i32, desktops: i32) {
        self.delay = i64::from(delay);
        // Without a rest, one push would trigger twice.
        self.cooldown = (self.delay + 50).max(i64::from(cooldown));
        // Any other number leaves it as it was.
        if let 0..=2 = desktops {
            (self.always, self.with_windows) = (desktops == 2, desktops > 0);
        }
    }
}

/// The action that the settings file means by a name.
pub fn action(name: &[u16]) -> i32 {
    let small: String = char::decode_utf16(name.iter().copied()).flat_map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER).to_lowercase()).collect();
    match small.as_str() {
        "showdesktop" => SHOW_DESKTOP,
        "lockscreen" => 2,
        "krunner" => 3,
        "activitymanager" => 4,
        "applicationlauncher" => APPLICATION_LAUNCHER,
        _ => NO_ACTION,
    }
}

impl Border {
    /// Which way fingers swipe from here, as in SwipeDirection. They can't use corners, so there it is 0.
    pub fn swipe(self) -> i32 {
        match self {
            TOP => 1,
            RIGHT => 2,
            BOTTOM => 3,
            LEFT => 4,
            _ => 0,
        }
    }

    /// Whether fingers can use the edge. `used`: there is a panel, or somebody waits for them.
    pub fn touchable(self, blocked: bool, used: bool, action: i32) -> bool { self.swipe() != 0 && !blocked && (used || action != NO_ACTION) }

    /// Whether an edge can lead to another desktop, if there are several beside or above each other.
    pub fn switches(self, beside: bool, above: bool) -> bool {
        let (side, end) = (self.left() || self.right(), self.top() || self.bottom());
        side && end || beside && side || above && end
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TOP_LEFT;

    #[test]
    fn needs_a_reason() {
        let nothing = Uses::default();
        assert!(!nothing.ready());
        for uses in [Uses { panel: true, ..nothing }, Uses { leads_on: true, ..nothing }, Uses { callbacks: true, ..nothing }, Uses { action: 3, ..nothing }] {
            assert!(uses.ready());
            assert!(!Uses { confined: true, ..uses }.ready());
            assert!(!Uses { pressed: true, ..uses }.ready());
            assert!(Uses { pressed: true, moving: true, ..uses }.ready());
        }
    }

    #[test]
    fn dragging() {
        let ready = |action, switching| Uses { dragging: true, pressed: true, panel: true, action, switching, ..Uses::default() }.ready();
        assert_eq!([0, 1, 2, 3, 4, 5].map(|action| ready(action, false)), [true, true, false, false, false, true]);
        assert!(ready(2, true));
    }

    #[test]
    fn purposes() {
        assert_eq!(purpose(true, false, true, true), Use::Desktop);
        assert_eq!([purpose(true, true, true, true), purpose(true, false, false, true)], [Use::Nothing; 2]);
        assert_eq!([purpose(false, false, true, true), purpose(false, false, true, false)], [Use::Panel, Use::Action]);
    }

    #[test]
    fn settings() {
        let mut settings = Settings::default();
        let mut read = |delay, cooldown, desktops| { settings.read(delay, cooldown, desktops); settings };
        assert_eq!(read(75, 350, 2), Settings { delay: 75, cooldown: 350, always: true, with_windows: true });
        assert_eq!(read(330, 350, 7), Settings { delay: 330, cooldown: 380, always: true, with_windows: true });
        assert_eq!(read(i32::MAX, -1, 1), Settings { delay: 2147483647, cooldown: 2147483697, always: false, with_windows: true });
        assert_eq!(read(0, 0, 0), Settings { delay: 0, cooldown: 50, always: false, with_windows: false });
        let actions = ["None", "ShowDesktop", "LOCKSCREEN", "krunner", "ActivityManager", "applicationLauncher", "krunner "];
        assert_eq!(actions.map(|name| action(&name.encode_utf16().collect::<Vec<_>>())), [0, 1, 2, 3, 4, 5, 0]);
    }

    #[test]
    fn fingers() {
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 7, 9].map(|border| Border(border).swipe()), [1, 0, 2, 0, 3, 0, 4, 0, 0]);
        assert!(TOP.touchable(false, true, 0) && LEFT.touchable(false, false, 2));
        assert!(!TOP.touchable(true, true, 1) && !TOP_LEFT.touchable(false, true, 1) && !TOP.touchable(false, false, 0));
    }

    #[test]
    fn to_other_desktops() {
        assert!(TOP_LEFT.switches(false, false));
        assert!(LEFT.switches(true, false) && !LEFT.switches(false, true));
        assert!(TOP.switches(false, true) && !BOTTOM.switches(true, false));
        assert!(!Border(8).switches(true, true));
    }
}
