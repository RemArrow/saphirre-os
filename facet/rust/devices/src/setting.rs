// SPDX-FileCopyrightText: 2016 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Everything that can be set up on a device. The values are numbers here: switches are 0 or 1, and choices have libinput's
//! numbers. Of the texts, the areas and the matrix there are only the names.

use std::ffi::CStr;

/// In the order in which a new device gets them.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Enabled,
    /// Off as long as there is a mouse.
    OffWithMouse,
    LeftHanded,
    DisableWhileTyping,
    PointerAcceleration,
    AccelerationProfile,
    TapToClick,
    LmrTapButtonMap,
    TapAndDrag,
    TapDragLock,
    MiddleEmulation,
    NaturalScroll,
    ScrollMethod,
    ScrollButton,
    ClickMethod,
    ScrollFactor,
    Orientation,
    CalibrationMatrix,
    OutputName,
    OutputArea,
    MapToWorkspace,
    PressureCurve,
    PressureRangeMin,
    PressureRangeMax,
    InputArea,
    TabletToolRelative,
    Rotation,
    OutputUuid,
    ScrollButtonLock,
}
use Setting::*;

pub const SETTINGS: usize = 29;

/// How the settings file says something.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Not as a number.
    Other,
    Switch,
    Number,
    /// A number that can be negative.
    Signed,
    Fraction,
    /// A fraction with three digits, as a text.
    Digits,
}
use Form::*;

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub name: &'static CStr,
    pub form: Form,
    /// How it says that for all devices of a kind, or `Other` if it can't.
    pub shared: Form,
}

impl Setting {
    pub fn entry(self) -> Entry {
        let entry = |name, form, shared| Entry { name, form, shared };
        match self {
            Enabled => entry(c"Enabled", Switch, Switch),
            OffWithMouse => entry(c"DisableEventsOnExternalMouse", Switch, Switch),
            LeftHanded => entry(c"LeftHanded", Switch, Switch),
            DisableWhileTyping => entry(c"DisableWhileTyping", Switch, Switch),
            PointerAcceleration => entry(c"PointerAcceleration", Digits, Other),
            AccelerationProfile => entry(c"PointerAccelerationProfile", Number, Number),
            TapToClick => entry(c"TapToClick", Switch, Switch),
            // For all devices of a kind, it's libinput's number
            LmrTapButtonMap => entry(c"LmrTapButtonMap", Switch, Number),
            TapAndDrag => entry(c"TapAndDrag", Switch, Switch),
            TapDragLock => entry(c"TapDragLock", Switch, Switch),
            MiddleEmulation => entry(c"MiddleButtonEmulation", Switch, Switch),
            NaturalScroll => entry(c"NaturalScroll", Switch, Switch),
            ScrollMethod => entry(c"ScrollMethod", Number, Number),
            ScrollButton => entry(c"ScrollButton", Number, Other),
            ClickMethod => entry(c"ClickMethod", Number, Number),
            ScrollFactor => entry(c"ScrollFactor", Fraction, Fraction),
            Orientation => entry(c"Orientation", Signed, Number),
            CalibrationMatrix => entry(c"CalibrationMatrix", Other, Other),
            OutputName => entry(c"OutputName", Other, Other),
            OutputArea => entry(c"OutputArea", Other, Other),
            MapToWorkspace => entry(c"MapToWorkspace", Switch, Switch),
            PressureCurve => entry(c"TabletToolPressureCurve", Other, Other),
            PressureRangeMin => entry(c"TabletToolPressureRangeMin", Fraction, Other),
            PressureRangeMax => entry(c"TabletToolPressureRangeMax", Fraction, Other),
            InputArea => entry(c"InputArea", Other, Other),
            TabletToolRelative => entry(c"TabletToolRelativeMode", Switch, Switch),
            Rotation => entry(c"Rotation", Number, Other),
            OutputUuid => entry(c"OutputUuid", Other, Other),
            ScrollButtonLock => entry(c"ScrollButtonLock", Switch, Other),
        }
    }

    /// Whether others hear of a change before it's written down.
    pub fn is_told_first(self) -> bool { matches!(self, PointerAcceleration | AccelerationProfile | ScrollMethod | ClickMethod) }
}

// libinput's numbers
/// Ways to send events, and ways to scroll.
const OFF: u32 = 1;
const OFF_WITH_MOUSE: u32 = 2;
const WITH_BUTTON: u32 = 4;

/// How a device is set up.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Setup {
    /// What the device supports: 0 if nothing, and one bit for each possible choice.
    pub can: [u32; SETTINGS],
    /// What it has if nobody wants something else.
    pub usual: [f64; SETTINGS],
    pub now: [f64; SETTINGS],
}

/// What to do about a new value.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Tell libinput, and keep it if libinput agrees.
    Tell,
    Keep,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wish {
    pub step: Step,
    /// For libinput.
    pub tell: f64,
    /// For us and for the settings file.
    pub keep: f64,
}

const NOTHING: Wish = Wish { step: Step::Nothing, tell: 0.0, keep: 0.0 };

fn switch(on: bool) -> f64 { f64::from(u8::from(on)) }

impl Setup {
    /// Makes sense of what libinput says about a device. For what it knows nothing about, everything is 0.
    pub fn tidy(&mut self) {
        let Setup { can, usual, now } = self;
        let bits = |value: f64| value as u32;
        let (modes, mode, usual_mode) = (can[Enabled as usize], bits(now[Enabled as usize]), bits(usual[Enabled as usize]));
        can[Enabled as usize] = modes & OFF;
        now[Enabled as usize] = switch(modes & OFF == 0 || mode & OFF == 0);
        can[OffWithMouse as usize] = modes & OFF_WITH_MOUSE;
        now[OffWithMouse as usize] = switch(modes & mode & OFF_WITH_MOUSE != 0);
        usual[OffWithMouse as usize] = switch(modes & usual_mode & OFF_WITH_MOUSE != 0);
        for setting in [LeftHanded, DisableWhileTyping, TapToClick, TapAndDrag, TapDragLock, MiddleEmulation, NaturalScroll] {
            usual[setting as usize] = switch(usual[setting as usize] != 0.0);
            now[setting as usize] = switch(now[setting as usize] != 0.0);
        }
        for setting in [LeftHanded, DisableWhileTyping, NaturalScroll] {
            now[setting as usize] *= switch(can[setting as usize] != 0);
        }
        // There has to be a second finger to tell the two maps apart
        can[LmrTapButtonMap as usize] = u32::from(can[TapToClick as usize] > 1);
        for setting in [ScrollButton, ScrollButtonLock] {
            can[setting as usize] = can[ScrollMethod as usize] & WITH_BUTTON;
        }
        // Whatever libinput says about these, people want them
        for setting in [Enabled, TapToClick, TapAndDrag, ScrollFactor, PressureRangeMax] {
            usual[setting as usize] = 1.0;
        }
        for setting in [ScrollFactor, PressureRangeMax] {
            now[setting as usize] = 1.0;
        }
        // About the first two, only libinput knows, and says so when it's told
        for setting in [TapAndDrag, TapDragLock, ScrollFactor, MapToWorkspace, PressureRangeMin, PressureRangeMax, TabletToolRelative] {
            can[setting as usize] = 1;
        }
    }

    /// What to do if somebody wants a value, or doesn't want this choice any more.
    pub fn wish(&self, setting: Setting, value: f64, wanted: bool) -> Wish {
        let (can, now) = (self.can[setting as usize], self.now[setting as usize]);
        let is_on = value != 0.0;
        let tell = |value| Wish { step: Step::Tell, tell: value, keep: value };
        // The settings file may well ask for two at once
        let choice = |value: f64| if can & value as u32 == 0 || !(value as u32).is_power_of_two() { NOTHING } else { tell(value) };
        match setting {
            // This is how it's written down that somebody doesn't want to scroll. If it's usual, nobody may have written anything
            ScrollMethod if value == 0.0 => if can == 0 || now == 0.0 || self.usual[ScrollMethod as usize] == 0.0 { NOTHING } else { tell(0.0) },
            // Some choices need another one in their place
            AccelerationProfile | ClickMethod | ScrollMethod if choice(value) == NOTHING => NOTHING,
            AccelerationProfile | ClickMethod if !wanted => choice(if value == 1.0 { 2.0 } else { 1.0 }),
            ScrollMethod if !wanted => if now == value { tell(0.0) } else { NOTHING },
            _ if can == 0 => NOTHING,
            Enabled => {
                let on = if self.can[OffWithMouse as usize] != 0 && self.now[OffWithMouse as usize] != 0.0 { OFF_WITH_MOUSE } else { 0 };
                Wish { tell: f64::from(if is_on { on } else { OFF }), ..tell(value) }
            }
            OffWithMouse => {
                // A device that is off anyway mustn't go on again
                let step = if self.now[Enabled as usize] != 0.0 { Step::Tell } else { Step::Keep };
                Wish { step, tell: f64::from(if is_on { OFF_WITH_MOUSE } else { 0 }), keep: value }
            }
            PointerAcceleration => tell(value.clamp(-1.0, 1.0)),
            Orientation | Rotation if now == value => NOTHING,
            ScrollFactor | MapToWorkspace | PressureRangeMin | PressureRangeMax | TabletToolRelative => Wish { step: Step::Keep, ..tell(value) },
            _ => tell(value),
        }
    }

    /// Keeps a value, and says whether it's a new one.
    pub fn keep(&mut self, setting: Setting, value: f64) -> bool {
        let now = &mut self.now[setting as usize];
        let is_new = *now != value;
        if is_new {
            *now = value;
        }
        is_new
    }
}

/// A matrix of Qt's, column by column.
pub type Matrix = [f32; 16];

/// Turns what a device reports along with its screen. The matrix says how to calibrate the device, and libinput wants the
/// first two rows, without the third column.
pub fn turned(matrix: &Matrix, orientation: i32) -> [f32; 6] {
    // The same columns as Qt's, for a quarter, half and three quarters of a turn
    let turn: [[f32; 4]; 3] = match orientation {
        1 => [[0.0, 1.0, 0.0, 0.0], [-1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 1.0, 0.0]],
        8 => [[-1.0, 0.0, 0.0, 0.0], [0.0, -1.0, 0.0, 0.0], [1.0, 1.0, 1.0, 0.0]],
        4 => [[0.0, -1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 1.0, 0.0]],
        _ => return [0, 4, 8, 1, 5, 9].map(|place| matrix[place]),
    };
    let sum = |row: usize, by: [f32; 4]| matrix[row] * by[0] + matrix[4 + row] * by[1] + matrix[8 + row] * by[2] + matrix[12 + row] * by[3];
    let row = |row| turn.map(|by| sum(row, by));
    let ([a, b, c], [d, e, f]) = (row(0), row(1));
    [a, b, c, d, e, f]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device that can do everything, with everything off.
    fn setup() -> Setup {
        let mut setup = Setup { can: [0; SETTINGS], usual: [0.0; SETTINGS], now: [0.0; SETTINGS] };
        for (setting, can) in [(Enabled, 3), (LeftHanded, 1), (PointerAcceleration, 1), (AccelerationProfile, 7), (TapToClick, 2), (ScrollMethod, 7), (ClickMethod, 3), (Orientation, 1)] {
            setup.can[setting as usize] = can;
        }
        setup.tidy();
        setup
    }
    fn step(setup: &Setup, setting: Setting, value: f64) -> Step { setup.wish(setting, value, true).step }

    #[test]
    fn names() {
        // The order is the one in the table, and the file has 29 different names
        let all: [Setting; SETTINGS] = [
            Enabled, OffWithMouse, LeftHanded, DisableWhileTyping, PointerAcceleration, AccelerationProfile, TapToClick, LmrTapButtonMap, TapAndDrag, TapDragLock,
            MiddleEmulation, NaturalScroll, ScrollMethod, ScrollButton, ClickMethod, ScrollFactor, Orientation, CalibrationMatrix, OutputName, OutputArea,
            MapToWorkspace, PressureCurve, PressureRangeMin, PressureRangeMax, InputArea, TabletToolRelative, Rotation, OutputUuid, ScrollButtonLock,
        ];
        assert!(all.iter().enumerate().all(|(place, &setting)| place == setting as usize));
        let mut names = all.map(|setting| setting.entry().name).to_vec();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), SETTINGS);
    }

    #[test]
    fn sending_events() {
        let mut device = setup();
        assert_eq!(device.now[Enabled as usize], 1.0);
        assert_eq!(device.wish(Enabled, 0.0, true), Wish { step: Step::Tell, tell: 1.0, keep: 0.0 });
        assert_eq!(device.wish(Enabled, 1.0, true).tell, 0.0);
        device.keep(OffWithMouse, 1.0);
        assert_eq!(device.wish(Enabled, 1.0, true).tell, 2.0);
        assert_eq!(device.wish(OffWithMouse, 1.0, true), Wish { step: Step::Tell, tell: 2.0, keep: 1.0 });
        device.keep(Enabled, 0.0);
        assert_eq!(device.wish(OffWithMouse, 0.0, true).step, Step::Keep);

        let mut fixed = Setup { can: [0; SETTINGS], usual: [3.0; SETTINGS], now: [3.0; SETTINGS] };
        fixed.tidy();
        // It can't be off if nobody can switch it on
        assert_eq!((fixed.now[Enabled as usize], fixed.now[OffWithMouse as usize], fixed.usual[OffWithMouse as usize]), (1.0, 0.0, 0.0));
        assert_eq!(step(&fixed, Enabled, 0.0), Step::Nothing);
    }

    #[test]
    fn unsupported() {
        let device = setup();
        assert_eq!(step(&device, LeftHanded, 1.0), Step::Tell);
        assert_eq!(step(&device, NaturalScroll, 1.0), Step::Nothing);
        assert_eq!(step(&device, LmrTapButtonMap, 1.0), Step::Tell);
        assert_eq!(step(&device, ScrollButton, 5.0), Step::Tell);
        let mut one = Setup { can: [1; SETTINGS], usual: [0.0; SETTINGS], now: [1.0; SETTINGS] };
        one.can[NaturalScroll as usize] = 0;
        one.tidy();
        assert_eq!(step(&one, TapToClick, 1.0), Step::Tell);
        assert_eq!(step(&one, LmrTapButtonMap, 1.0), Step::Nothing);
        assert_eq!(step(&one, ScrollButton, 5.0), Step::Nothing);
        assert_eq!((one.now[NaturalScroll as usize], one.now[LeftHanded as usize]), (0.0, 1.0));
        assert_eq!((one.usual[TapToClick as usize], one.usual[TapDragLock as usize]), (1.0, 0.0));
    }

    #[test]
    fn choices() {
        let mut device = setup();
        assert_eq!(device.wish(AccelerationProfile, 1.0, false).tell, 2.0);
        assert_eq!(device.wish(AccelerationProfile, 4.0, false).tell, 1.0);
        assert_eq!(device.wish(AccelerationProfile, 8.0, true), NOTHING);
        assert_eq!(device.wish(AccelerationProfile, 0.0, true), NOTHING);
        for setting in [AccelerationProfile, ScrollMethod, ClickMethod] {
            assert_eq!(device.wish(setting, 3.0, true), NOTHING);
        }
        device.can[ClickMethod as usize] = 1;
        assert_eq!(device.wish(ClickMethod, 1.0, false), NOTHING);
        assert_eq!(device.wish(ScrollMethod, 2.0, false), NOTHING);
        assert!(device.keep(ScrollMethod, 2.0));
        assert_eq!(device.wish(ScrollMethod, 2.0, false).tell, 0.0);
        assert_eq!(step(&device, ScrollMethod, 2.0), Step::Tell);
        assert!(!device.keep(ScrollMethod, 2.0));
        // Not to scroll at all is a choice too, unless it's like that anyway
        assert_eq!(device.wish(ScrollMethod, 0.0, true), NOTHING);
        device.usual[ScrollMethod as usize] = 1.0;
        assert_eq!(device.wish(ScrollMethod, 0.0, true), Wish { step: Step::Tell, tell: 0.0, keep: 0.0 });
        assert!(device.keep(ScrollMethod, 0.0));
        assert_eq!(device.wish(ScrollMethod, 0.0, true), NOTHING);
        device.can[ScrollMethod as usize] = 0;
        assert!(device.keep(ScrollMethod, 1.0));
        assert_eq!(device.wish(ScrollMethod, 0.0, true), NOTHING);
    }

    #[test]
    fn numbers() {
        let mut device = setup();
        assert_eq!(device.wish(PointerAcceleration, 7.0, true).tell, 1.0);
        assert!(device.wish(PointerAcceleration, f64::NAN, true).tell.is_nan());
        assert_eq!(step(&device, ScrollFactor, 1.0), Step::Keep);
        assert!(!device.keep(ScrollFactor, 1.0) && device.keep(ScrollFactor, 1.5));
        assert_eq!(step(&device, Rotation, 90.0), Step::Nothing);
        device.can[Rotation as usize] = 1;
        assert_eq!(step(&device, Rotation, 0.0), Step::Nothing);
        assert_eq!(step(&device, Rotation, 90.0), Step::Tell);
        assert_eq!(step(&device, Orientation, 0.0), Step::Nothing);
    }

    #[test]
    fn turning() {
        // Column by column: twice as wide, and moved by a quarter and by a half
        let matrix = [2.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.25, 0.5, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        for upright in [0, 2, 3, -1] {
            assert_eq!(turned(&matrix, upright), [2.0, 0.0, 0.25, 0.0, 1.0, 0.5]);
        }
        assert_eq!(turned(&matrix, 1), [0.0, -2.0, 2.25, 1.0, 0.0, 0.5]);
        assert_eq!(turned(&matrix, 8), [-2.0, 0.0, 2.25, 0.0, -1.0, 1.5]);
        assert_eq!(turned(&matrix, 4), [0.0, 2.0, 0.25, -1.0, 0.0, 1.5]);
    }
}
