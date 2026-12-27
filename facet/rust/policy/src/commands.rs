// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2012 Martin Gräßlin <m.graesslin@kde.org>
// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What clicks and the wheel do to a window, and how the settings file calls that.

/// What a click does. Something restricted keeps the window where people can reach it again.
/// The numbers are those of `Options::MouseCommand`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Raise,
    Lower,
    OperationsMenu,
    ToggleRaiseAndLower,
    ActivateAndRaise,
    ActivateAndLower,
    Activate,
    ActivateRaiseAndPassClick,
    ActivateAndPassClick,
    Move,
    UnrestrictedMove,
    ActivateRaiseAndMove,
    ActivateRaiseAndUnrestrictedMove,
    Resize,
    UnrestrictedResize,
    ActivateRaiseAndResize,
    ActivateRaiseAndUnrestrictedResize,
    Maximize,
    Restore,
    Minimize,
    NextDesktop,
    PreviousDesktop,
    Above,
    Below,
    OpacityMore,
    OpacityLess,
    Close,
    Nothing,
    ActivateRaiseOnReleaseAndPassClick,
}
use Command::*;

/// In small letters, however somebody has written it.
fn small(name: &[u16]) -> String {
    char::decode_utf16(name.iter().copied()).flat_map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER).to_lowercase()).collect()
}

impl Command {
    /// Whether the program doesn't hear of the click.
    pub fn consumes(self, active: bool, focusable: bool, movable: bool) -> bool {
        match self {
            ActivateRaiseAndPassClick | ActivateRaiseOnReleaseAndPassClick | ActivateAndPassClick | Nothing => false,
            ActivateAndLower | ActivateAndRaise | Activate => !active && focusable,
            ActivateRaiseAndMove | ActivateRaiseAndUnrestrictedMove | Move | UnrestrictedMove => movable,
            _ => true,
        }
    }

    /// Titles are restricted, because somebody who has moved one off the screen can't reach it any more.
    pub fn named(name: &[u16], restricted: bool) -> Command {
        let either = |restricts, free| if restricted { restricts } else { free };
        match small(name).as_str() {
            "raise" => Raise,
            "lower" => Lower,
            "operations menu" => OperationsMenu,
            "toggle raise and lower" => ToggleRaiseAndLower,
            "activate and raise" => ActivateAndRaise,
            "activate and lower" => ActivateAndLower,
            "activate" => Activate,
            "activate, pass click and raise on release" => ActivateRaiseOnReleaseAndPassClick,
            "activate, raise and pass click" | "activate, raise and scroll" => ActivateRaiseAndPassClick,
            "activate and pass click" | "activate and scroll" => ActivateAndPassClick,
            "activate, raise and move" => either(ActivateRaiseAndMove, ActivateRaiseAndUnrestrictedMove),
            "activate, raise and resize" => either(ActivateRaiseAndResize, ActivateRaiseAndUnrestrictedResize),
            "move" => either(Move, UnrestrictedMove),
            "resize" => either(Resize, UnrestrictedResize),
            "minimize" => Minimize,
            "close" => Close,
            "increase opacity" => OpacityMore,
            "decrease opacity" => OpacityLess,
            // Also "scroll" and "nothing"
            _ => Nothing,
        }
    }
}

/// What the wheel does, in both directions.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wheel {
    RaiseLower,
    MaximizeRestore,
    AboveBelow,
    PreviousNextDesktop,
    ChangeOpacity,
    Nothing,
}

impl Wheel {
    const ALL: [Wheel; 6] = [Wheel::RaiseLower, Wheel::MaximizeRestore, Wheel::AboveBelow, Wheel::PreviousNextDesktop, Wheel::ChangeOpacity, Wheel::Nothing];

    /// Numbers that mean nothing do nothing.
    pub fn new(number: i32) -> Wheel { Self::ALL.into_iter().find(|wheel| *wheel as i32 == number).unwrap_or(Wheel::Nothing) }

    pub fn named(name: &[u16]) -> Wheel {
        match small(name).as_str() {
            "raise/lower" => Wheel::RaiseLower,
            "maximize/restore" => Wheel::MaximizeRestore,
            "above/below" => Wheel::AboveBelow,
            "previous/next desktop" => Wheel::PreviousNextDesktop,
            "change opacity" => Wheel::ChangeOpacity,
            _ => Wheel::Nothing,
        }
    }

    pub fn turned(self, up: bool) -> Command {
        let (first, second) = match self {
            Wheel::RaiseLower => (Raise, Lower),
            Wheel::MaximizeRestore => (Maximize, Restore),
            Wheel::AboveBelow => (Above, Below),
            Wheel::PreviousNextDesktop => (PreviousDesktop, NextDesktop),
            Wheel::ChangeOpacity => (OpacityMore, OpacityLess),
            Wheel::Nothing => (Nothing, Nothing),
        };
        if up { first } else { second }
    }
}

/// What a double click on the title does, or a click on the button that maximizes. The numbers are the ones that effects and
/// scripts know, and some of the others have no name in the settings file.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Maximize = 5000,
    Minimize = 5002,
    Move,
    UnrestrictedMove,
    Resize,
    UnrestrictedResize,
    Close,
    OnAllDesktops,
    MaximizeAcross = 5012,
    MaximizeUpright,
    Lower,
    Nothing = 5018,
}

impl Operation {
    /// Here, capital letters count.
    pub fn named(name: &[u16], restricted: bool) -> Operation {
        match String::from_utf16_lossy(name).as_str() {
            "Move" => if restricted { Operation::Move } else { Operation::UnrestrictedMove },
            "Resize" => if restricted { Operation::Resize } else { Operation::UnrestrictedResize },
            "Maximize" => Operation::Maximize,
            "Minimize" => Operation::Minimize,
            "Close" => Operation::Close,
            "OnAllDesktops" => Operation::OnAllDesktops,
            "Maximize (vertical only)" => Operation::MaximizeUpright,
            "Maximize (horizontal only)" => Operation::MaximizeAcross,
            "Lower" => Operation::Lower,
            _ => Operation::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(text: &str) -> Vec<u16> { text.encode_utf16().collect() }

    #[test]
    fn names_of_commands() {
        let named = |name, restricted| Command::named(&letters(name), restricted);
        assert_eq!(named("Activate, Raise and Move", true), ActivateRaiseAndMove);
        assert_eq!(named("activate, raise and move", false), ActivateRaiseAndUnrestrictedMove);
        assert_eq!(named("MOVE", false), UnrestrictedMove);
        assert_eq!(named("Activate and Scroll", false), ActivateAndPassClick);
        assert_eq!(named("Activate, pass click and raise on release", false), ActivateRaiseOnReleaseAndPassClick);
        for nothing in ["", "Nothing", "Scroll", "raise ", "Shade", "ra\u{131}se"] {
            assert_eq!(named(nothing, true), Nothing);
        }
        // The sign for Kelvin is a K as well, and half of a letter is none.
        assert_eq!(named("Activate and pass clic\u{212a}", true), ActivateAndPassClick);
        assert_eq!(Command::named(&[0xd800], true), Nothing);
    }

    #[test]
    fn names_of_operations() {
        let named = |name, restricted| Operation::named(&letters(name), restricted);
        assert_eq!(named("Maximize (vertical only)", true) as i32, 5013);
        assert_eq!(named("Lower", true) as i32, 5014);
        assert_eq!(named("OnAllDesktops", true) as i32, 5008);
        assert_eq!(named("Resize", false), Operation::UnrestrictedResize);
        assert_eq!(named("lower", true), Operation::Nothing);
    }

    #[test]
    fn the_wheel() {
        assert_eq!(Wheel::named(&letters("Previous/Next Desktop")).turned(true), PreviousDesktop);
        assert_eq!(Wheel::named(&letters("Change Opacity")).turned(false), OpacityLess);
        assert_eq!(Wheel::named(&letters("Shade/Unshade")).turned(true), Nothing);
        assert_eq!([-1, 0, 4, 6].map(Wheel::new), [Wheel::Nothing, Wheel::RaiseLower, Wheel::ChangeOpacity, Wheel::Nothing]);
    }
}
