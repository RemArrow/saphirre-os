// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Scrolling, which libei has three events for and Facet one per direction.

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// By a distance.
    Smooth = 0,
    /// By the clicks of a wheel, 120 for each.
    Wheel = 1,
    /// The fingers are gone.
    Stop = 2,
}

/// One direction of a scroll event that has come in.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Move {
    pub distance: f64,
    pub clicks: i32,
    /// Whether there is anything to say about this direction.
    pub there: bool,
}

/// How far to scroll for one click of a wheel, which libei doesn't say.
const CLICK: f64 = 15.0;

/// What comes in, for one direction. `amount` is anything but zero if the fingers are gone.
pub fn incoming(how: How, amount: f64) -> Move {
    let there = amount != 0.0;
    match how {
        How::Smooth => Move { distance: amount, clicks: 0, there },
        How::Wheel => Move { distance: amount * (CLICK / 120.0), clicks: amount as i32, there },
        How::Stop => Move { distance: 0.0, clicks: 0, there },
    }
}

/// What goes out for a scroll event of Facet's.
pub fn outgoing(distance: f64, clicks: i32) -> (How, f64) {
    match (distance != 0.0, clicks != 0) {
        (true, true) => (How::Wheel, clicks.into()),
        (true, false) => (How::Smooth, distance),
        (false, _) => (How::Stop, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_in() {
        assert_eq!(incoming(How::Smooth, 2.5), Move { distance: 2.5, clicks: 0, there: true });
        assert_eq!(incoming(How::Wheel, -240.0), Move { distance: -30.0, clicks: -240, there: true });
        assert_eq!(incoming(How::Stop, 1.0), Move { distance: 0.0, clicks: 0, there: true });
        for how in [How::Smooth, How::Wheel, How::Stop] {
            assert!(!incoming(how, 0.0).there);
        }
    }

    #[test]
    fn events_out() {
        assert_eq!(outgoing(15.0, 120), (How::Wheel, 120.0));
        assert_eq!(outgoing(0.5, 0), (How::Smooth, 0.5));
        assert_eq!(outgoing(0.0, 0), (How::Stop, 1.0));
        assert_eq!(outgoing(0.0, 120), (How::Stop, 1.0));
    }
}
