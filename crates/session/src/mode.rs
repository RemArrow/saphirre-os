//! What a session can show, and what comes after it.
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Desktop,
    Console,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Desktop => "the desktop",
            Mode::Console => "console mode",
        }
    }

    /// Steam says "plasma" or "desktop" when it wants to leave.
    pub fn from_name(s: &str) -> Option<Mode> {
        match s {
            "desktop" | "plasma" | "plasma-wayland" | "plasma-wayland-persistent" | "plasma-x11-persistent" => Some(Mode::Desktop),
            "console" | "gamescope" => Some(Mode::Console),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Back to the login screen.
    End,
    Start(Mode),
    /// Console mode keeps failing: show the desktop and say so.
    GiveUp,
}

/// Console mode that ends sooner than this did not really start.
const REAL: Duration = Duration::from_secs(60);

/// What comes after `was` ended by itself or because of `wish`. `short` counts
/// how often in a row console mode ended right after it started.
pub fn next(was: Mode, wish: Option<Mode>, ran: Duration, short: &mut u32) -> Next {
    *short = if was == Mode::Console && ran < REAL { *short + 1 } else { 0 };
    match (was, wish) {
        (_, Some(m)) => {
            *short = 0;
            Next::Start(m)
        }
        // That was the ordinary "Log Out".
        (Mode::Desktop, None) => Next::End,
        // "Restart Steam", or a crash.
        (Mode::Console, None) if *short < 2 => Next::Start(Mode::Console),
        (Mode::Console, None) => Next::GiveUp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LONG: Duration = Duration::from_secs(600);
    const BRIEF: Duration = Duration::from_secs(2);

    #[test]
    fn logging_out_of_the_desktop_ends_the_session() {
        assert_eq!(next(Mode::Desktop, None, LONG, &mut 0), Next::End);
        assert_eq!(next(Mode::Desktop, None, BRIEF, &mut 0), Next::End);
    }

    #[test]
    fn a_wish_is_followed_both_ways() {
        assert_eq!(next(Mode::Desktop, Some(Mode::Console), LONG, &mut 0), Next::Start(Mode::Console));
        let mut short = 1;
        assert_eq!(next(Mode::Console, Some(Mode::Desktop), BRIEF, &mut short), Next::Start(Mode::Desktop));
        assert_eq!(short, 0);
    }

    #[test]
    fn steam_comes_back_after_a_crash_but_not_forever() {
        let mut short = 0;
        assert_eq!(next(Mode::Console, None, LONG, &mut short), Next::Start(Mode::Console));
        assert_eq!(next(Mode::Console, None, BRIEF, &mut short), Next::Start(Mode::Console));
        assert_eq!(next(Mode::Console, None, LONG, &mut short), Next::Start(Mode::Console));
        assert_eq!(next(Mode::Console, None, BRIEF, &mut short), Next::Start(Mode::Console));
        assert_eq!(next(Mode::Console, None, BRIEF, &mut short), Next::GiveUp);
    }

    #[test]
    fn knows_the_names_steam_uses() {
        assert_eq!(Mode::from_name("plasma"), Some(Mode::Desktop));
        assert_eq!(Mode::from_name("gamescope"), Some(Mode::Console));
        assert_eq!(Mode::from_name("windows"), None);
    }
}
