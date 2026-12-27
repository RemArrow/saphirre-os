// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which part of its picture a program shows, how large, and what it hears when that was on the screen.

/// Numbers with a fraction come from programs in steps of this.
const ONE: i32 = 256;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cut {
    /// All of it, in its own size
    Whole,
    Part,
    Wrong,
}

/// -1 everywhere stands for the whole picture.
pub fn source(numbers: [i32; 4]) -> Cut {
    let [x, y, width, height] = numbers;
    if numbers == [-ONE; 4] {
        Cut::Whole
    } else if x < 0 || y < 0 || width <= 0 || height <= 0 {
        Cut::Wrong
    } else {
        Cut::Part
    }
}

pub fn destination(width: i32, height: i32) -> Cut {
    if (width, height) == (-1, -1) {
        Cut::Whole
    } else if width <= 0 || height <= 0 {
        Cut::Wrong
    } else {
        Cut::Part
    }
}

/// When a picture was on the screen, as the protocol splits it: high and low half of the seconds, and the rest.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub seconds_high: u32,
    pub seconds_low: u32,
    pub nanoseconds: u32,
    pub flags: u32,
}

/// `mode`: with the screen's rhythm, with its own rhythm, or right away with either of them. `straight`: the program's
/// memory went to the screen without a copy.
pub fn shown(nanoseconds: i64, mode: u32, straight: bool) -> Shown {
    const SECOND: i64 = 1_000_000_000;
    // The time comes from the screen itself, which also said that the picture is there.
    const VSYNC: u32 = 1;
    const CLOCK: u32 = 2;
    const COMPLETION: u32 = 4;
    const ZERO_COPY: u32 = 8;
    let seconds = nanoseconds / SECOND;
    Shown {
        seconds_high: (seconds >> 32) as u32,
        seconds_low: seconds as u32,
        nanoseconds: (nanoseconds % SECOND) as u32,
        flags: CLOCK | COMPLETION | if tearing(mode) { 0 } else { VSYNC } | if straight { ZERO_COPY } else { 0 },
    }
}

/// In the compositor's order: with the rhythm, with a rhythm that adapts, right away, right away and adapting.
fn tearing(mode: u32) -> bool { mode == 2 || mode == 3 }
fn adapting(mode: u32) -> bool { mode == 1 || mode == 3 }

/// How long a picture stays, in nanoseconds. Old programs want to hear 0 when that isn't always the same.
pub fn refresh(nanoseconds: i64, mode: u32, version: i32) -> u32 { if adapting(mode) && version == 1 { 0 } else { nanoseconds as u32 } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts() {
        assert_eq!(source([-256; 4]), Cut::Whole);
        assert_eq!(source([0, 0, 1, 1]), Cut::Part);
        assert_eq!([[-1, 0, 1, 1], [0, -1, 1, 1], [0, 0, 0, 1], [0, 0, 1, 0], [-256, -256, -256, 1], [-1; 4]].map(source), [Cut::Wrong; 6]);
        assert_eq!((destination(-1, -1), destination(1, 1)), (Cut::Whole, Cut::Part));
        assert_eq!([(0, 1), (1, 0), (-1, 5), (5, -1), (i32::MIN, i32::MIN)].map(|(width, height)| destination(width, height)), [Cut::Wrong; 5]);
    }

    #[test]
    fn times() {
        let long = (1 << 32) + 5;
        assert_eq!(shown(long * 1_000_000_000 + 7, 0, false), Shown { seconds_high: 1, seconds_low: 5, nanoseconds: 7, flags: 7 });
        assert_eq!([0, 1, 2, 3].map(|mode| shown(0, mode, true).flags), [15, 15, 14, 14]);
    }

    #[test]
    fn rhythm() {
        assert_eq!([0, 1, 2, 3].map(|mode| refresh(16, mode, 1)), [16, 0, 16, 0]);
        assert_eq!([0, 1, 2, 3].map(|mode| refresh(16, mode, 2)), [16; 4]);
    }
}
