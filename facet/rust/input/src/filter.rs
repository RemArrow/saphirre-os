// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Small questions of the filters that events go through one after the other.

/// Whether an event goes on to the next filter.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Pass,
    /// It ends here, and nothing happens.
    Take,
    /// It ends here and does something.
    Act,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Down,
    Motion,
    Up,
}

/// A finger while another one, or itself, may hold the frame of a window. `held` is the number of that one, or -1.
/// The frame can be gone when the finger is lifted, because the window was tiled in the meantime.
pub fn on_frame(touch: Touch, held: i32, finger: i32, frame: bool) -> Answer {
    match touch {
        Touch::Down if held != -1 => Answer::Take,
        Touch::Down if frame => Answer::Act,
        Touch::Up if !frame && held == finger => Answer::Act,
        Touch::Motion | Touch::Up if frame && held != -1 => if held == finger { Answer::Act } else { Answer::Take },
        _ => Answer::Pass,
    }
}

/// The finger that pulls a window around, which is the first one that moves.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Puller {
    finger: i32,
    known: bool,
}

impl Puller {
    pub fn moves(&mut self, finger: i32) -> bool {
        if !self.known {
            *self = Puller { finger, known: true };
        }
        self.finger == finger
    }

    /// Whether lifting this finger lets go of the window. If none has moved yet, any does.
    pub fn lets_go(&mut self, finger: i32) -> bool {
        let last = std::mem::take(self);
        !last.known || last.finger == finger
    }
}

/// What a key does while someone chooses a window or a place on the screen.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub cancel: bool,
    pub accept: bool,
    /// How far the pointer moves.
    pub x: i32,
    pub y: i32,
}

/// `key` has the number that Qt gives it. With `slow`, the pointer moves by single pixels.
pub fn choice(key: u32, slow: bool) -> Choice {
    let step = if slow { 1 } else { 10 };
    match key {
        0x0100_0000 => Choice { cancel: true, ..Choice::default() },
        // Space, and both keys that are called Enter
        0x20 | 0x0100_0004 | 0x0100_0005 => Choice { accept: true, ..Choice::default() },
        0x0100_0012 => Choice { x: -step, ..Choice::default() },
        0x0100_0013 => Choice { y: -step, ..Choice::default() },
        0x0100_0014 => Choice { x: step, ..Choice::default() },
        0x0100_0015 => Choice { y: step, ..Choice::default() },
        _ => Choice::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingers_on_a_frame() {
        use Touch::*;
        assert_eq!(on_frame(Down, -1, 3, true), Answer::Act);
        assert_eq!(on_frame(Down, -1, 3, false), Answer::Pass);
        assert_eq!(on_frame(Down, 2, 3, false), Answer::Take);
        for touch in [Motion, Up] {
            assert_eq!(on_frame(touch, 3, 3, true), Answer::Act);
            assert_eq!(on_frame(touch, 2, 3, true), Answer::Take);
            assert_eq!(on_frame(touch, -1, 3, true), Answer::Pass);
            assert_eq!(on_frame(touch, 2, 3, false), Answer::Pass);
        }
        assert_eq!(on_frame(Motion, 3, 3, false), Answer::Pass);
        assert_eq!(on_frame(Up, 3, 3, false), Answer::Act);
    }

    #[test]
    fn pulling() {
        let mut puller = Puller::default();
        assert!(puller.lets_go(7));
        assert!(puller.moves(2) && !puller.moves(1) && puller.moves(2));
        assert!(!puller.lets_go(1));
        // Then the next one that moves takes over
        assert!(puller.moves(1) && !puller.moves(2));
        assert!(puller.lets_go(1));
    }

    #[test]
    fn choosing() {
        assert!(choice(0x0100_0000, false).cancel);
        assert!([0x20, 0x0100_0004, 0x0100_0005].iter().all(|&key| choice(key, false).accept));
        assert_eq!(choice(0x0100_0012, false), Choice { x: -10, ..Choice::default() });
        assert_eq!(choice(0x0100_0015, true), Choice { y: 1, ..Choice::default() });
        assert_eq!(choice(0x41, true), Choice::default());
    }
}
