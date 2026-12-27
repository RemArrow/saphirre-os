// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a click or a turn of the wheel does to a window, apart from what the program in it does with it.
use Command::*;

/// What people can choose for each button in the settings. The numbers are those of `Options::MouseCommand`.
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

/// Commands for the left, the middle and the right button.
pub type Commands = [Command; 3];

/// What is chosen for a button, which has the number that Qt gives it.
pub fn chosen(button: u32, commands: &Commands) -> Option<Command> {
    match button {
        LEFT => Some(commands[0]),
        4 => Some(commands[1]),
        2 => Some(commands[2]),
        _ => None,
    }
}
const LEFT: u32 = 1;

/// What a click inside a window does. `behind` says that the window is active but not in front, although clicks should
/// bring it there.
pub fn press(button: u32, active: bool, behind: bool, commands: &Commands) -> Option<Command> {
    if button == 0 || active && !behind {
        None
    } else if active {
        Some(ActivateRaiseAndPassClick)
    } else {
        Some(chosen(button, commands).unwrap_or(ActivateAndPassClick))
    }
}

/// Whether the commands for clicks anywhere in a window are the ones that count, because someone holds the key for them.
/// `constrained` says that a program has caught the pointer, and gets everything.
pub fn everywhere(held: u32, wanted: u32, shortcuts_off: bool, constrained: bool) -> bool { held == wanted && !shortcuts_off && !constrained }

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
}

/// A click on a title bar or a border.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FramePress {
    pub command: Command,
    /// Someone may start to pull the window. After some commands nobody would hear that the button is let go.
    pub pulls: bool,
    /// The frame itself has nothing to do with it any more.
    pub handled: bool,
}

pub fn frame_press(button: u32, commands: &Commands) -> FramePress {
    let command = chosen(button, commands).unwrap_or(Nothing);
    FramePress {
        command,
        pulls: button == LEFT && !matches!(command, OperationsMenu | Minimize),
        handled: !matches!(command, Raise | OperationsMenu | ActivateAndRaise | Activate | ActivateRaiseAndPassClick | ActivateAndPassClick | Nothing),
    }
}

/// The parts of a frame, as `Qt::WindowFrameSection` counts them.
const LEFT_SIDE: u32 = 1;
const TOP_LEFT: u32 = 2;
const TOP: u32 = 3;
const TOP_RIGHT: u32 = 4;
const RIGHT_SIDE: u32 = 5;
const BOTTOM_RIGHT: u32 = 6;
const BOTTOM: u32 = 7;
const BOTTOM_LEFT: u32 = 8;
const TITLE_BAR: u32 = 9;

/// Numbers of `Options::WindowOperation`.
const MAXIMIZE: i32 = 5000;
const MAXIMIZE_SIDEWAYS: i32 = 5012;
const MAXIMIZE_VERTICALLY: i32 = 5013;
const NO_OPERATION: i32 = 5018;

/// What a double click on a frame does. `title_bar` is what people chose for the title bar, and `borders` whether
/// borders maximize the window in their direction.
pub fn double_click(section: u32, title_bar: i32, borders: bool) -> i32 {
    match section {
        TITLE_BAR => title_bar,
        _ if !borders => NO_OPERATION,
        LEFT_SIDE | RIGHT_SIDE => MAXIMIZE_SIDEWAYS,
        TOP | BOTTOM => MAXIMIZE_VERTICALLY,
        TOP_LEFT | TOP_RIGHT | BOTTOM_LEFT | BOTTOM_RIGHT => MAXIMIZE,
        _ => NO_OPERATION,
    }
}

/// Whether a part of the frame belongs to the title bar, which is at this edge (as `Qt::Edge`).
pub fn on_title_bar(section: u32, edge: u32) -> bool {
    section == TITLE_BAR
        || match edge {
            1 => matches!(section, TOP_LEFT | TOP | TOP_RIGHT),
            2 => matches!(section, TOP_LEFT | LEFT_SIDE | BOTTOM_LEFT),
            4 => matches!(section, TOP_RIGHT | RIGHT_SIDE | BOTTOM_RIGHT),
            8 => matches!(section, BOTTOM_LEFT | BOTTOM | BOTTOM_RIGHT),
            _ => false,
        }
}

/// Adds up small turns of the wheel, and returns the whole steps. Turning around starts again.
pub fn steps(turned: &mut f64, delta: f64, v120: i32) -> f64 {
    let delta = if v120 != 0 { f64::from(v120) / 120.0 } else { delta / 15.0 };
    if turned.is_sign_negative() != delta.is_sign_negative() {
        *turned = 0.0;
    }
    *turned += delta;
    if turned.abs() >= 1.0 {
        let all = *turned;
        *turned %= 1.0;
        all - *turned
    } else {
        0.0
    }
}

/// The numbers are those of `PointerAxisDirection`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

pub fn direction(sideways: bool, delta: f64) -> Direction {
    match sideways {
        true if delta > 0.0 => Direction::Right,
        true if delta < 0.0 => Direction::Left,
        false if delta > 0.0 => Direction::Down,
        _ => Direction::Up,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMANDS: Commands = [ActivateRaiseAndPassClick, Lower, OperationsMenu];

    #[test]
    fn inside() {
        assert_eq!(press(1, false, false, &COMMANDS), Some(ActivateRaiseAndPassClick));
        assert_eq!(press(4, false, false, &COMMANDS), Some(Lower));
        assert_eq!(press(2, false, false, &COMMANDS), Some(OperationsMenu));
        assert_eq!(press(8, false, false, &COMMANDS), Some(ActivateAndPassClick));
        assert_eq!(press(0, false, false, &COMMANDS), None);
        assert_eq!(press(4, true, false, &COMMANDS), None);
        assert_eq!(press(4, true, true, &COMMANDS), Some(ActivateRaiseAndPassClick));
        assert_eq!(chosen(16, &COMMANDS), None);
    }

    #[test]
    fn with_a_key() {
        assert!(everywhere(8, 8, false, false));
        assert!(!everywhere(8 | 2, 8, false, false));
        assert!(!everywhere(8, 8, true, false));
        assert!(!everywhere(8, 8, false, true));
    }

    #[test]
    fn who_hears_of_it() {
        assert!(Lower.consumes(false, false, false));
        assert!(!Nothing.consumes(false, true, true));
        // Only the click that activates the window
        assert!(Activate.consumes(false, true, false));
        assert!(!Activate.consumes(true, true, false));
        assert!(!Activate.consumes(false, false, false));
        assert!(Move.consumes(true, false, true));
        assert!(!Move.consumes(true, false, false));
        assert!(Resize.consumes(true, false, false));
    }

    #[test]
    fn frames() {
        assert_eq!(frame_press(1, &COMMANDS), FramePress { command: ActivateRaiseAndPassClick, pulls: true, handled: false });
        assert_eq!(frame_press(4, &COMMANDS), FramePress { command: Lower, pulls: false, handled: true });
        assert_eq!(frame_press(8, &COMMANDS), FramePress { command: Nothing, pulls: false, handled: false });
        assert!(!frame_press(1, &[Minimize; 3]).pulls);
        assert_eq!(double_click(TITLE_BAR, 5002, false), 5002);
        assert_eq!(double_click(RIGHT_SIDE, 5002, true), MAXIMIZE_SIDEWAYS);
        assert_eq!(double_click(BOTTOM, 5002, true), MAXIMIZE_VERTICALLY);
        assert_eq!(double_click(BOTTOM_LEFT, 5002, true), MAXIMIZE);
        assert_eq!(double_click(BOTTOM, 5002, false), NO_OPERATION);
        assert_eq!(double_click(0, 5002, true), NO_OPERATION);
        assert!(on_title_bar(TITLE_BAR, 8) && on_title_bar(TOP_LEFT, 1) && on_title_bar(TOP_LEFT, 2) && on_title_bar(BOTTOM, 8));
        assert!(!on_title_bar(TOP_LEFT, 4) && !on_title_bar(0, 1) && !on_title_bar(TOP, 0));
    }

    #[test]
    fn wheels() {
        let mut turned = 0.0;
        assert_eq!([60, 60, 60, 240].map(|v120| steps(&mut turned, 0.0, v120)), [0.0, 1.0, 0.0, 2.0]);
        assert_eq!(turned, 0.5);
        // The other way around, it doesn't have to be turned back first
        assert_eq!(steps(&mut turned, -15.0, 0), -1.0);
        assert_eq!(steps(&mut turned, 0.0, 0), 0.0);
        assert_eq!(steps(&mut turned, f64::NAN, 0), 0.0);
        assert_eq!([(false, 1.0), (false, -1.0), (false, 0.0), (true, 1.0), (true, -1.0), (true, 0.0)].map(|(sideways, delta)| direction(sideways, delta)),
            [Direction::Down, Direction::Up, Direction::Up, Direction::Right, Direction::Left, Direction::Up]);
    }
}
