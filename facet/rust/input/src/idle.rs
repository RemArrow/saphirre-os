// SPDX-FileCopyrightText: 2017 Martin Flöser <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When nobody has used the computer for a while, and which windows prevent that, for example with a film.

/// What a window does to the time that passes without input.
#[repr(u8)]
#[derive(Debug, PartialEq)]
pub enum Wish {
    /// It has no say, because it isn't a program's or manages itself.
    Ignore,
    Nothing,
    Awake,
}

/// Only a window that can be seen keeps the computer awake.
pub fn wish(internal: bool, unmanaged: bool, seen: bool, awake: bool) -> Wish {
    if internal || unmanaged { Wish::Ignore } else if seen && awake { Wish::Awake } else { Wish::Nothing }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// The time is up.
    Timeout,
    /// Somebody has touched something.
    Activity,
    /// Something keeps the computer awake from now on.
    Inhibit,
    Release,
}

#[repr(u8)]
#[derive(Debug, PartialEq)]
pub enum Timer {
    Keep,
    Restart,
    Stop,
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Step {
    pub timer: Timer,
    /// `idle` is another one now.
    pub notify: bool,
}

/// Something that prevents idling stops the clock, but only input ends an idle time that has begun. While it is
/// prevented, input does nothing. Whoever ignores inhibitors never gets that far.
pub fn step(event: Event, ignores: bool, inhibited: &mut bool, idle: &mut bool) -> Step {
    let before = *idle;
    let timer = match event {
        Event::Timeout => {
            *idle = true;
            Timer::Stop
        }
        Event::Activity if !*inhibited => {
            *idle = false;
            Timer::Restart
        }
        Event::Inhibit if !ignores && !*inhibited => {
            *inhibited = true;
            Timer::Stop
        }
        Event::Release if !ignores && *inhibited => {
            *inhibited = false;
            Timer::Restart
        }
        _ => Timer::Keep,
    };
    Step { timer, notify: before != *idle }
}

#[cfg(test)]
mod tests {
    use super::{Event::*, *};

    #[test]
    fn a_film_during_a_break() {
        let (mut inhibited, mut idle) = (false, false);
        let mut send = |event| step(event, false, &mut inhibited, &mut idle);
        assert_eq!(send(Timeout), Step { timer: Timer::Stop, notify: true });
        assert_eq!(send(Timeout), Step { timer: Timer::Stop, notify: false });
        assert_eq!(send(Inhibit), Step { timer: Timer::Stop, notify: false });
        assert_eq!(send(Inhibit), Step { timer: Timer::Keep, notify: false });
        assert_eq!(send(Activity), Step { timer: Timer::Keep, notify: false });
        assert_eq!(send(Release), Step { timer: Timer::Restart, notify: false });
        assert_eq!(send(Release), Step { timer: Timer::Keep, notify: false });
        assert_eq!(send(Activity), Step { timer: Timer::Restart, notify: true });
        assert_eq!(send(Activity), Step { timer: Timer::Restart, notify: false });
    }

    #[test]
    fn some_never_listen() {
        let (mut inhibited, mut idle) = (false, false);
        assert_eq!(step(Inhibit, true, &mut inhibited, &mut idle), Step { timer: Timer::Keep, notify: false });
        assert!(!inhibited);
    }

    #[test]
    fn windows() {
        assert_eq!(wish(false, false, true, true), Wish::Awake);
        assert_eq!(wish(false, false, false, true), Wish::Nothing);
        assert_eq!(wish(false, false, true, false), Wish::Nothing);
        assert_eq!(wish(true, false, true, true), Wish::Ignore);
        assert_eq!(wish(false, true, true, true), Wish::Ignore);
    }
}
