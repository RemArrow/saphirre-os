// SPDX-FileCopyrightText: 2011 Arthur Arlt <a.arlt@stud.uni-heidelberg.de>
// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Border;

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

impl Border {
    /// Whether an edge can lead to another desktop, if there are several beside or above each other.
    pub fn switches(self, beside: bool, above: bool) -> bool {
        let (side, end) = (self.left() || self.right(), self.top() || self.bottom());
        side && end || beside && side || above && end
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BOTTOM, LEFT, TOP, TOP_LEFT};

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
    fn to_other_desktops() {
        assert!(TOP_LEFT.switches(false, false));
        assert!(LEFT.switches(true, false) && !LEFT.switches(false, true));
        assert!(TOP.switches(false, true) && !BOTTOM.switches(true, false));
        assert!(!Border(8).switches(true, true));
    }
}
