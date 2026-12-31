// SPDX-FileCopyrightText: 2022 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a display can show: sizes and how often a second, with exact timings if they are known.
use crate::json::{Object, Value};
use crate::{Mode, Scan};

/// The display itself says that it likes this one.
pub const PREFERRED: u32 = 1;
/// Nobody knows whether this one works.
pub const GENERATED: u32 = 2;
/// Somebody has typed it in.
pub const CUSTOM: u32 = 8;
pub const REDUCED_BLANKING: u32 = 16;

const INTERLACED: u32 = 1 << 4;
const DOUBLED: u32 = 1 << 5;
/// In thousandths of a Hertz. Files and programs get it as a signed number.
const FASTEST: u64 = i32::MAX as u64;

/// Exact timings, laid out like `KWin::CvtModeline`
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timings {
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
    pub flags: u32,
}

impl Timings {
    /// In thousandths of a Hertz. That can be more than a mode can keep.
    fn wide_refresh(&self) -> u64 {
        let (htotal, vtotal) = (i64::from(self.htotal), i64::from(self.vtotal));
        // Somebody could have written that into the file.
        if htotal == 0 || vtotal == 0 {
            return 0;
        }
        let mut refresh = ((i64::from(self.clock) * 1_000_000 / htotal + vtotal / 2) / vtotal) as u64;
        if self.flags & INTERLACED != 0 {
            refresh *= 2;
        }
        if self.flags & DOUBLED != 0 {
            refresh /= 2;
        }
        refresh / u64::from(self.vscan.max(1))
    }

    /// In thousandths of a Hertz
    pub fn refresh(&self) -> u32 { self.wide_refresh() as u32 }

    /// Whether there is a picture at all, and at least one in 500 seconds. Everybody who plans pictures divides by how often
    /// they come.
    pub fn is_real(&self) -> bool {
        let all_are_shown = (1..=self.htotal).contains(&self.hdisplay) && (1..=self.vtotal).contains(&self.vdisplay);
        all_are_shown && (2..=FASTEST).contains(&self.wide_refresh())
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modeline {
    pub width: i32,
    pub height: i32,
    pub refresh: u32,
    pub flags: u32,
    /// The size and the refresh rate come from the timings, then.
    pub is_exact: bool,
    pub timings: Timings,
}

/// One that a display has at the moment
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Offered {
    pub mode: Modeline,
    /// It's about to go away.
    pub is_removed: bool,
}

impl Offered {
    pub(crate) fn candidate(&self) -> Mode {
        let Modeline { width, height, refresh, flags, is_exact, timings } = self.mode;
        let scan = if !is_exact { Scan::Unknown } else if timings.flags & INTERLACED != 0 { Scan::Interlaced } else { Scan::Progressive };
        Mode { width, height, refresh, scan, preferred: flags & PREFERRED != 0, doubtful: self.is_removed || flags & GENERATED != 0 }
    }
}

impl Modeline {
    /// Nothing for timings that can't be. Somebody could have typed them in.
    pub fn exact(timings: Timings, flags: u32) -> Option<Self> {
        let refresh = timings.refresh();
        timings.is_real().then_some(Self { width: timings.hdisplay.into(), height: timings.vdisplay.into(), refresh, flags, is_exact: true, timings })
    }

    pub fn size(&self) -> (i32, i32) { (self.width, self.height) }

    fn is_like(&self, other: &Self) -> bool { self.size() == other.size() && self.refresh == other.refresh }

    /// The same one without exact timings, as in files of older versions. Even older ones didn't have the flags.
    pub fn find_old<'a>(&self, modes: impl Iterator<Item = &'a Self> + Clone, needs_flags: bool) -> Option<Self> {
        let exact = modes.clone().find(|m| self.is_like(m) && self.flags == m.flags);
        exact.or_else(|| modes.into_iter().find(|m| !needs_flags && self.is_like(m))).copied()
    }

    /// Size and refresh rate, if none of them is missing
    fn read_plain(from: &Object, flags: u32) -> Option<Self> {
        let [width, height, refresh] = ["width", "height", "refreshRate"].map(|name| from.int(name));
        (width > 0 && height > 0 && refresh > 0).then(|| Self { width, height, refresh: refresh as u32, flags, ..Self::default() })
    }

    pub fn read(from: &Object) -> Option<Self> {
        let flags = from.int("flags") as u32;
        let Some(timings) = from.object("cvt") else { return Self::read_plain(from.object("basic")?, flags) };
        // One that is too large must not turn into another that looks fine.
        let short = |name| u16::try_from(timings.int(name)).ok();
        let clock = Some(timings.int("clock")).filter(|clock| *clock > 0)?;
        Self::exact(
            Timings {
                clock: clock as u32,
                hdisplay: short("hdisplay")?,
                hsync_start: short("hsyncStart")?,
                hsync_end: short("hsyncEnd")?,
                htotal: short("htotal")?,
                hskew: short("hskew")?,
                vdisplay: short("vdisplay")?,
                vsync_start: short("vsyncStart")?,
                vsync_end: short("vsyncEnd")?,
                vtotal: short("vtotal")?,
                vscan: short("vscan")?,
                flags: timings.int("flags") as u32,
            },
            flags,
        )
    }

    /// From a file of an older version. There, everything is at the top.
    pub fn read_old(from: &Object) -> Option<Self> { Self::read_plain(from, from.int("flags") as u32) }

    fn write_plain(&self, to: &mut Object) {
        to.set("width", self.width);
        to.set("height", self.height);
        to.set("refreshRate", self.refresh as i32);
    }

    pub fn write(&self) -> Value {
        let (mut all, mut inside, timings) = (Object::default(), Object::default(), &self.timings);
        all.set("flags", self.flags as i32);
        if self.is_exact {
            inside.set("clock", timings.clock as i32);
            inside.set("flags", timings.flags as i32);
            let shorts = [("hdisplay", timings.hdisplay), ("hsyncStart", timings.hsync_start), ("hsyncEnd", timings.hsync_end), ("htotal", timings.htotal), ("hskew", timings.hskew), ("vdisplay", timings.vdisplay), ("vsyncStart", timings.vsync_start), ("vsyncEnd", timings.vsync_end), ("vtotal", timings.vtotal), ("vscan", timings.vscan)];
            shorts.into_iter().for_each(|(name, value)| inside.set(name, i32::from(value)));
            all.set("cvt", inside);
        } else {
            self.write_plain(&mut inside);
            all.set("basic", inside);
        }
        all.into()
    }

    pub fn write_old(&self) -> Value {
        let mut all = Object::default();
        self.write_plain(&mut all);
        all.set("flags", self.flags as i32);
        all.into()
    }
}
