// SPDX-FileCopyrightText: 2022 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether a window goes back to its old place when a screen is plugged in again, or taken away.

/// A window at some time.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// How often someone moved or resized it.
    pub handled: u32,
    /// The directions in which it is maximized.
    pub maximized: u8,
    /// The sides of the screen that it is at, as in `KWin::QuickTileFlag`.
    pub tile: u8,
    pub fullscreen: bool,
}

/// It is in a tile that someone made.
const CUSTOM: u8 = 16;

impl State {
    /// Whether nobody did anything to it in between.
    fn untouched_since(&self, then: &State) -> bool {
        // A window in a custom tile loses that when its screen is unplugged.
        *self == *then || then.tile == CUSTOM && *self == State { tile: 0, ..*then }
    }
}

/// `saved` is how it was when the screens were like this for the last time, `placed` how it was left when it went back to
/// a place for the last time, if it is still on that screen. `gone` says that its screen isn't there any more.
pub fn goes_back(now: &State, saved: &State, placed: Option<&State>, gone: bool) -> bool {
    gone || now.untouched_since(saved) || placed.is_some_and(|placed| now.untouched_since(placed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: State = State { handled: 3, maximized: 0, tile: 1, fullscreen: false };

    #[test]
    fn only_a_window_that_nobody_touched_goes_back() {
        assert!(goes_back(&LEFT, &LEFT, None, false));
        for now in [State { handled: 4, ..LEFT }, State { maximized: 3, ..LEFT }, State { tile: 0, ..LEFT }, State { fullscreen: true, ..LEFT }] {
            assert!(!goes_back(&now, &LEFT, None, false));
            assert!(goes_back(&now, &LEFT, Some(&now), false));
            assert!(goes_back(&now, &LEFT, None, true));
        }
    }

    #[test]
    fn a_window_that_lost_its_tile_goes_back() {
        let tiled = State { tile: CUSTOM, ..LEFT };
        assert!(goes_back(&State { tile: 0, ..LEFT }, &tiled, None, false));
        assert!(!goes_back(&tiled, &State { tile: 0, ..LEFT }, None, false));
    }
}
