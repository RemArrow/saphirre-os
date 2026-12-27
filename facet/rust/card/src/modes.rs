// SPDX-FileCopyrightText: 2021 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which modes a screen gets, and how it is built in.

/// A mode as the kernel describes it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Mode {
    pub clock: u32,
    pub hdisplay: u16,
    pub hsync_start: u16,
    pub hsync_end: u16,
    pub htotal: u16,
    pub hskew: u16,
    pub vdisplay: u16,
    pub vsync_start: u16,
    pub vsync_end: u16,
    pub vtotal: u16,
    pub vscan: u16,
    pub vrefresh: u32,
    pub flags: u32,
    pub kind: u32,
    pub name: [u8; 32],
}

const PREFERRED: u32 = 1 << 3;

impl Mode {
    /// Without the name, and without the refresh rate, which the kernel rounds differently and which follows from the rest.
    pub fn is_like(&self, other: &Mode) -> bool {
        let timings = |mode: &Mode| {
            let across = [mode.hdisplay, mode.hsync_start, mode.hsync_end, mode.htotal, mode.hskew];
            let down = [mode.vdisplay, mode.vsync_start, mode.vsync_end, mode.vtotal, mode.vscan];
            (mode.clock, across, down, mode.flags)
        };
        timings(self) == timings(other)
    }

    /// How long the screen shows nothing new between two pictures, in nanoseconds.
    pub fn vblank(&self) -> i64 {
        let lines = i32::from(self.vtotal) - i32::from(self.vdisplay);
        let dots = lines.wrapping_mul(i32::from(self.htotal)) as u64;
        dots.wrapping_mul(1_000_000).checked_div(self.clock.into()).unwrap_or(0) as i64
    }

    /// Whether there is a picture at all, and at least one in 500 seconds. Everybody who plans pictures divides by how often
    /// they come.
    fn is_real(&self) -> bool {
        let pixels = u64::from(self.htotal) * u64::from(self.vtotal) * u64::from(self.vscan.max(1));
        let all_are_shown = (1..=self.htotal).contains(&self.hdisplay) && (1..=self.vtotal).contains(&self.vdisplay);
        all_are_shown && u64::from(self.clock) * 1_000_000 >= 2 * pixels
    }

    fn is_usable(&self) -> bool { self.kind & PREFERRED != 0 || self.hdisplay >= 640 && self.vdisplay >= 480 }
}

/// The numbers of the modes to offer: those that aren't tiny, or all of them if there are only such. Never one without a
/// size or a rate.
pub fn usable(modes: &[Mode]) -> impl Iterator<Item = usize> {
    let none = !modes.iter().any(|mode| mode.is_real() && mode.is_usable());
    (0..modes.len()).filter(move |number| modes[*number].is_real() && (none || modes[*number].is_usable()))
}

/// How large, and how often in 1000 seconds.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: i32,
    pub height: i32,
    pub refresh: u32,
}

impl Size {
    /// Like the original, this doesn't care whether the size fits into 32 bits.
    fn bandwidth(&self, refresh: u64) -> u64 { (self.width.wrapping_mul(self.height) as u64).wrapping_mul(refresh) }

    /// For people, these are the same.
    pub fn is_like(&self, other: &Size) -> bool {
        let hertz = |size: &Size| (f64::from(size.refresh) / 1000.0).round();
        (self.width, self.height) == (other.width, other.height) && hertz(self) == hertz(other)
    }
}

/// 4:3 and 5:4, then 16:10, then 16:9.
const COMMON: [(i32, i32); 15] = [
    (1600, 1200),
    (1280, 1024),
    (1024, 768),
    (2560, 1600),
    (1920, 1200),
    (1280, 800),
    (5120, 2880),
    (3840, 2160),
    (3200, 1800),
    (2880, 1620),
    (2560, 1440),
    (1920, 1080),
    (1600, 900),
    (1368, 768),
    (1280, 720),
];

/// What else to try on a screen that can make other sizes fit, with 60 Hz and with its highest rate: nothing that is larger
/// or needs more bandwidth than its best mode.
pub fn common(modes: &[Size]) -> Vec<Size> {
    let mut best = Size { width: -1, height: -1, refresh: 0 };
    for mode in modes {
        if mode.width >= best.width && mode.height >= best.height && mode.refresh >= best.refresh {
            best = *mode;
        }
    }
    let rates = [Some(60_000), (best.refresh > 60_000).then_some(best.refresh)];
    let fits = |size: &Size| size.width <= best.width && size.height <= best.height && size.bandwidth(size.refresh.into()) <= best.bandwidth(best.refresh.into());
    let all = COMMON.iter().flat_map(|(width, height)| rates.iter().flatten().map(|refresh| Size { width: *width, height: *height, refresh: *refresh }));
    all.filter(fits).collect()
}

/// How red, green and blue lie next to each other, from libdrm's number to that of BackendOutput::SubPixel.
pub fn subpixel(kernels: u32) -> u32 {
    match kernels {
        2..=5 => kernels,
        6 => 1,
        _ => 0,
    }
}

/// How to turn the picture for a panel that is built in normally, upside down, or with its left or right side up. The answer
/// is one of OutputTransform.
pub fn orientation(panel: u32) -> u32 {
    match panel {
        1 => 2,
        2 => 1,
        3 => 3,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_HD: Mode = Mode { clock: 148_500, hdisplay: 1920, htotal: 2200, vdisplay: 1080, vtotal: 1125, ..EMPTY };
    const EMPTY: Mode = Mode {
        clock: 0,
        hdisplay: 0,
        hsync_start: 0,
        hsync_end: 0,
        htotal: 0,
        hskew: 0,
        vdisplay: 0,
        vsync_start: 0,
        vsync_end: 0,
        vtotal: 0,
        vscan: 0,
        vrefresh: 0,
        flags: 0,
        kind: 0,
        name: [0; 32],
    };

    #[test]
    fn names_make_no_difference() {
        assert_eq!(size_of::<Mode>(), 68);
        assert!(FULL_HD.is_like(&Mode { name: [7; 32], vrefresh: 60, kind: PREFERRED, ..FULL_HD }));
        assert!(!FULL_HD.is_like(&Mode { flags: 1, ..FULL_HD }));
        assert!(!FULL_HD.is_like(&Mode { vscan: 1, ..FULL_HD }));
    }

    #[test]
    fn time_between_pictures() {
        assert_eq!(FULL_HD.vblank(), 666_666);
        assert_eq!(EMPTY.vblank(), 0);
    }

    #[test]
    fn tiny_modes_only_if_there_is_nothing_else() {
        let tiny = Mode { hdisplay: 320, vdisplay: 200, ..FULL_HD };
        let numbers = |modes: &[Mode]| usable(modes).collect::<Vec<_>>();
        assert_eq!(numbers(&[tiny, FULL_HD, tiny]), [1]);
        assert_eq!(numbers(&[tiny, tiny]), [0, 1]);
        assert_eq!(numbers(&[FULL_HD, Mode { kind: PREFERRED, ..tiny }]), [0, 1]);
        assert_eq!(numbers(&[]), [0; 0]);
    }

    #[test]
    fn no_modes_that_cannot_be() {
        let numbers = |modes: &[Mode]| usable(modes).collect::<Vec<_>>();
        let broken = [
            EMPTY,
            Mode { clock: 0, ..FULL_HD },
            Mode { clock: 1, vscan: 500, ..FULL_HD },
            Mode { hdisplay: 0, ..FULL_HD },
            Mode { vdisplay: 0, kind: PREFERRED, ..FULL_HD },
            Mode { htotal: 0, ..FULL_HD },
            Mode { vtotal: 1079, ..FULL_HD },
        ];
        assert_eq!(numbers(&broken), [0; 0]);
        // Even a tiny one is better.
        let tiny = Mode { hdisplay: 320, vdisplay: 200, ..FULL_HD };
        assert_eq!(numbers(&[broken[1], tiny, broken[4]]), [1]);
        assert_eq!(numbers(&[Mode { clock: 5, ..FULL_HD }]), [0]);
    }

    #[test]
    fn nothing_beyond_the_best_mode() {
        let size = |width, height, refresh| Size { width, height, refresh };
        let found = common(&[size(800, 600, 60_000), size(1920, 1080, 144_000), size(1920, 1080, 60_000)]);
        assert_eq!(found.len(), 14); // seven sizes with two rates
        assert_eq!(found[0], size(1280, 1024, 60_000));
        assert_eq!(found[1], size(1280, 1024, 144_000));
        assert!(found.contains(&size(1920, 1080, 144_000)));
        assert_eq!(common(&[]), []);
        assert!(size(1920, 1080, 59_940).is_like(&size(1920, 1080, 60_000)));
        assert!(!size(1920, 1080, 59_440).is_like(&size(1920, 1080, 60_000)));
    }

    #[test]
    fn how_it_is_built_in() {
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 7].map(subpixel), [0, 0, 2, 3, 4, 5, 1, 0]);
        assert_eq!([0, 1, 2, 3].map(orientation), [0, 2, 1, 3]);
    }
}
