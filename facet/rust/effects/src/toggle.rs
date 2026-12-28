// SPDX-FileCopyrightText: 2023 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Effects that are on or off, or somewhere in between while fingers hold them there.

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status { Off, Opening, Closing, On, Stopped }

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Toggled { Stays, On, Off }

/// The fingers that opened or closed it are gone. It goes on by itself if they came far enough, and back if not.
pub fn let_go(status: Status, opened: bool, part: f64, threshold: f64) -> Toggled {
    match (status, opened) {
        (Status::Opening, true) if part > threshold => Toggled::On,
        (Status::Opening, true) => Toggled::Off,
        (Status::Closing, false) if part < 1.0 - threshold => Toggled::Off,
        (Status::Closing, false) => Toggled::On,
        _ => Toggled::Stays,
    }
}

/// Whether fingers that open or close it can move it now.
pub fn follows(status: Status, opens: bool) -> bool {
    if opens { matches!(status, Status::Off | Status::Opening) } else { matches!(status, Status::On | Status::Closing) }
}

/// The way back from that of a `SwipeDirection`: nowhere, down, left, up and right. Others have none.
pub fn swipe_back(way: u32) -> u32 { if (1..=4).contains(&way) { (way + 1) % 4 + 1 } else { 0 } }

/// The way back from that of a `PinchDirection`. Outwards is 0, and inwards 1.
pub fn pinch_back(way: u32) -> u32 { u32::from(way == 0) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingers_let_go() {
        let turns = |status, opened| [0.2, 0.5, 0.8].map(|part| let_go(status, opened, part, 0.5));
        assert_eq!(turns(Status::Opening, true), [Toggled::Off, Toggled::Off, Toggled::On]);
        assert_eq!(turns(Status::Closing, false), [Toggled::Off, Toggled::On, Toggled::On]);
        // The other way's gesture has nothing to say.
        assert_eq!(turns(Status::Opening, false), [Toggled::Stays; 3]);
        assert_eq!(turns(Status::On, true), [Toggled::Stays; 3]);
    }

    #[test]
    fn who_may_move_it() {
        let all = [Status::Off, Status::Opening, Status::Closing, Status::On, Status::Stopped];
        assert_eq!(all.map(|status| follows(status, true)), [true, true, false, false, false]);
        assert_eq!(all.map(|status| follows(status, false)), [false, false, true, true, false]);
    }

    #[test]
    fn ways_back() {
        assert_eq!([0, 1, 2, 3, 4, 5].map(swipe_back), [0, 3, 4, 1, 2, 0]);
        assert_eq!([0, 1, 2].map(pinch_back), [1, 0, 0]);
    }
}
