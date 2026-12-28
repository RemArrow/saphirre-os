// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a click or a turn of the wheel does to a window, apart from what the program in it does with it.
pub use facet_policy::commands::Command;
use Command::*;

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

/// One thing that a command does with a window.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Nothing,
    Raise,
    /// When the button is let go.
    RaiseLater,
    Lower,
    RaiseOrLower,
    Focus,
    /// The window under the pointer gets the keyboard, because this one has gone to the back.
    FocusBelow,
    /// New windows open on the display with the pointer from now on.
    Display,
    Menu,
    Maximize,
    Minimize,
    KeepAbove,
    KeepBelow,
    PreviousDesktop,
    NextDesktop,
    Opacity,
    Close,
    Move,
    Resize,
}

/// What a command has to know about the window.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Clicked {
    pub above: bool,
    pub below: bool,
    pub desktop: bool,
    pub opacity: f64,
}

/// What to do, in this order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plan {
    pub steps: [Step; 4],
    /// Whether it gets maximized or restored, or is kept above or below others from now on or not any more.
    pub on: bool,
    /// It may be pulled off the screen.
    pub free: bool,
    pub opacity: f64,
}

pub fn plan(command: Command, window: Clicked) -> Plan {
    use Step::*;
    let steps = |first: &[Step]| {
        let mut plan = Plan::default();
        plan.steps.iter_mut().zip(first).for_each(|(step, given)| *step = *given);
        plan
    };
    let switch = |step, on| Plan { on, ..steps(&[step]) };
    let pull = |first: &[Step], free| Plan { free, ..steps(first) };
    // Nobody sees what would be behind the desktop. Written this way, because an opacity that is no number stays none.
    let fade = |opacity| if window.desktop { Plan::default() } else { Plan { opacity, ..steps(&[Opacity]) } };
    let (more, less) = (window.opacity + 0.1, window.opacity - 0.1);
    match command {
        Command::Raise => steps(&[Raise]),
        Command::Lower => steps(&[Lower, FocusBelow]),
        Command::OperationsMenu => steps(&[Menu]),
        Command::ToggleRaiseAndLower => steps(&[RaiseOrLower]),
        Command::ActivateAndRaise | Command::ActivateRaiseAndPassClick => steps(&[Raise, Focus, Display]),
        Command::ActivateAndLower => steps(&[Focus, Lower, Display]),
        Command::Activate | Command::ActivateAndPassClick => steps(&[Focus, Display]),
        Command::ActivateRaiseOnReleaseAndPassClick => steps(&[RaiseLater, Focus, Display]),
        Command::Move | Command::UnrestrictedMove => pull(&[Move], command == Command::UnrestrictedMove),
        Command::ActivateRaiseAndMove | Command::ActivateRaiseAndUnrestrictedMove =>
            pull(&[Raise, Focus, Display, Move], command == Command::ActivateRaiseAndUnrestrictedMove),
        Command::Resize | Command::UnrestrictedResize => pull(&[Resize], command == Command::UnrestrictedResize),
        // KWin's original forgets that this one is unrestricted, so windows kept to the screen although the setting says otherwise.
        Command::ActivateRaiseAndResize | Command::ActivateRaiseAndUnrestrictedResize =>
            pull(&[Raise, Focus, Display, Resize], command == Command::ActivateRaiseAndUnrestrictedResize),
        Command::Maximize => switch(Maximize, true),
        Command::Restore => switch(Maximize, false),
        Command::Minimize => steps(&[Minimize]),
        Command::NextDesktop => steps(&[NextDesktop]),
        Command::PreviousDesktop => steps(&[PreviousDesktop]),
        // The first turn only takes back the opposite.
        Command::Above => if window.below { switch(KeepBelow, false) } else { switch(KeepAbove, true) },
        Command::Below => if window.above { switch(KeepAbove, false) } else { switch(KeepBelow, true) },
        Command::OpacityMore => fade(if 1.0 < more { 1.0 } else { more }),
        Command::OpacityLess => fade(if less < 0.1 { 0.1 } else { less }),
        Command::Close => steps(&[Close]),
        Command::Nothing => Plan::default(),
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
    fn commands_from_settings() {
        let name: Vec<_> = "activate, pass click and raise on release".encode_utf16().collect();
        let command = facet_policy::commands::Command::named(&name, true);
        assert_eq!(frame_press(1, &[command; 3]).command as u32, 28);
        assert_eq!(frame_press(0, &COMMANDS).command as u32, 27);
    }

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
    fn plans() {
        let window = Clicked { opacity: 0.95, ..Clicked::default() };
        let steps = |command| plan(command, window).steps;
        assert_eq!(steps(ActivateAndLower), [Step::Focus, Step::Lower, Step::Display, Step::Nothing]);
        assert_eq!(steps(ActivateRaiseAndMove), [Step::Raise, Step::Focus, Step::Display, Step::Move]);
        assert_eq!(steps(Nothing), [Step::Nothing; 4]);
        let free = [Move, UnrestrictedMove, ActivateRaiseAndMove, ActivateRaiseAndUnrestrictedMove, Resize, UnrestrictedResize, ActivateRaiseAndResize,
            ActivateRaiseAndUnrestrictedResize].map(|command| plan(command, window).free);
        assert_eq!(free, [false, true, false, true, false, true, false, true]);
        assert_eq!([Maximize, Restore].map(|command| plan(command, window).on), [true, false]);
    }

    #[test]
    fn turns() {
        let plan = |command, above, below, desktop, opacity| plan(command, Clicked { above, below, desktop, opacity });
        let layer = |command, above, below| { let plan = plan(command, above, below, false, 1.0); (plan.steps[0], plan.on) };
        assert_eq!([layer(Above, false, false), layer(Above, false, true)], [(Step::KeepAbove, true), (Step::KeepBelow, false)]);
        assert_eq!([layer(Below, false, false), layer(Below, true, false)], [(Step::KeepBelow, true), (Step::KeepAbove, false)]);
        assert_eq!([0.5, 0.95, 1.0].map(|opacity| plan(OpacityMore, false, false, false, opacity).opacity), [0.6, 1.0, 1.0]);
        assert_eq!([0.5, 0.15, 0.0].map(|opacity| plan(OpacityLess, false, false, false, opacity).opacity), [0.4, 0.1, 0.1]);
        assert!(plan(OpacityMore, false, false, false, f64::NAN).opacity.is_nan());
        assert_eq!(plan(OpacityLess, false, false, true, 0.5), Plan::default());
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
