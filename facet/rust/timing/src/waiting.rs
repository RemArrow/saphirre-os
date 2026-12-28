// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether to plan a frame now that somebody wants one, or to wait for those that are on their way.
use crate::{Display, Mode, Schedule};

/// What is true at the moment of a call.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Moment {
    pub now: i64,
    /// The timer for the next frame is running.
    pub planned: bool,
    /// The whole program is about to end, so nobody will draw.
    pub ending: bool,
}

/// All that a loop needs to know which draws the frames of one display. Every function that returns a time means that the timer has
/// to start, or to start again, for that time.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Loop {
    pub schedule: Schedule,
    pub display: Display,
    /// How many frames are on their way to the display.
    pub pending: i32,
    /// How many reasons there are to draw nothing.
    inhibited: i32,
    /// A frame is being put together. Whatever changes meanwhile is a part of it.
    pub preparing: bool,
    /// Somebody wants a frame at `wanted` or later, and has to wait for the others.
    waits: bool,
    wanted: i64,
}

impl Loop {
    pub fn new(display: Display) -> Self {
        Self { schedule: Schedule::default(), display, pending: 0, inhibited: 0, preparing: false, waits: false, wanted: 0 }
    }

    /// A new frame, not before this time.
    pub fn ask(&mut self, not_before: i64, moment: Moment) -> Option<i64> {
        if self.preparing {
            return None;
        }
        // A display that takes frames whenever they come shows the last one at once, so there is no point in more.
        let most = if self.display.mode == Mode::VSync { self.display.max_pending_frames } else { 1 };
        if self.pending < most && self.inhibited == 0 {
            return self.next(not_before, moment);
        }
        self.wanted = if self.waits { self.wanted.min(not_before) } else { not_before };
        self.waits = true;
        None
    }

    fn next(&mut self, not_before: i64, moment: Moment) -> Option<i64> {
        // What is already planned may be early enough.
        if moment.ending || self.preparing || (moment.planned && !self.schedule.is_earlier(not_before)) {
            return None;
        }
        self.plan(self.schedule.next_presentation, not_before, moment)
    }

    fn plan(&mut self, after: i64, not_before: i64, moment: Moment) -> Option<i64> {
        self.waits = false;
        self.schedule.plan(&self.display, moment.now, after, not_before, moment.planned)
    }

    fn next_if_waiting(&mut self, moment: Moment) -> Option<i64> { if self.waits && self.inhibited == 0 { self.next(self.wanted, moment) } else { None } }

    /// The display won't get one of the frames after all.
    pub fn dropped(&mut self, moment: Moment) -> Option<i64> {
        self.pending -= 1;
        self.next_if_waiting(moment)
    }

    /// The display has shown a frame. Comes after the schedule was told about it.
    pub fn completed(&mut self, moment: Moment) -> Option<i64> {
        self.pending -= 1;
        if moment.planned && self.schedule.is_past(moment.now) {
            // With what is known now, the next one can be planned better.
            return self.plan(self.schedule.last_presentation, moment.now, moment);
        }
        self.next_if_waiting(moment)
    }

    /// Returns whether anything has changed. If so, a plan for the old rate is a wrong one, and `again` makes the new one.
    pub fn set_refresh_rate(&mut self, rate: i32) -> bool {
        let changed = self.display.refresh_rate != rate;
        self.display.refresh_rate = rate;
        changed
    }

    pub fn again(&mut self, moment: Moment) -> Option<i64> {
        if moment.planned { self.plan(self.schedule.last_presentation, moment.now, moment) } else { None }
    }

    /// Returns whether to stop the timer.
    pub fn inhibit(&mut self) -> bool {
        self.inhibited += 1;
        self.inhibited == 1
    }

    pub fn uninhibit(&mut self, moment: Moment) -> Option<i64> {
        self.inhibited -= 1;
        if self.inhibited == 0 { self.next(moment.now, moment) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MILLISECOND: i64 = 1_000_000;
    const DISPLAY: Display = Display { refresh_rate: 100_000, max_pending_frames: 1, safety_margin: 0, mode: Mode::VSync };

    fn at(now: i64, planned: bool) -> Moment { Moment { now: now * MILLISECOND, planned, ending: false } }

    /// A loop that has shown a frame at 1000 ms.
    fn running(display: Display) -> Loop {
        let mut one = Loop::new(display);
        assert!(one.schedule.presented(1000 * MILLISECOND, 1000 * MILLISECOND));
        one
    }

    #[test]
    fn one_after_the_other() {
        let mut one = running(DISPLAY);
        assert!(one.ask(1001 * MILLISECOND, at(1001, false)).is_some());
        assert_eq!(one.ask(1002 * MILLISECOND, at(1002, true)), None, "it is planned already");
        one.pending += 1;
        assert_eq!(one.ask(1009 * MILLISECOND, at(1009, false)), None, "one is on its way");
        assert_eq!(one.ask(1008 * MILLISECOND, at(1009, false)), None);
        assert_eq!((one.waits, one.wanted), (true, 1008 * MILLISECOND));
        assert!(one.schedule.presented(1010 * MILLISECOND, 1010 * MILLISECOND));
        let start = one.completed(at(1010, false)).unwrap();
        assert!((1010 * MILLISECOND..1020 * MILLISECOND).contains(&start));
        assert_eq!((one.pending, one.waits), (0, false));
        one.pending += 1;
        assert_eq!(one.completed(at(1020, false)), None, "nobody wants one");
    }

    #[test]
    fn several_at_once() {
        let mut one = running(Display { max_pending_frames: 2, ..DISPLAY });
        one.pending = 1;
        assert!(one.ask(0, at(1001, false)).is_some());
        one.pending = 2;
        assert_eq!(one.ask(0, at(1001, false)), None);
        assert!(one.dropped(at(1001, false)).is_some());
        // Only with fixed times
        let mut one = running(Display { max_pending_frames: 2, mode: Mode::AdaptiveSync, ..DISPLAY });
        one.pending = 1;
        assert_eq!(one.ask(0, at(1001, false)), None);
        assert!(one.waits);
    }

    #[test]
    fn nothing_while_it_draws_or_ends() {
        let mut one = running(DISPLAY);
        one.preparing = true;
        assert_eq!(one.ask(0, at(1001, false)), None);
        assert!(!one.waits);
        one.preparing = false;
        assert_eq!(one.ask(0, Moment { ending: true, ..at(1001, false) }), None);
        assert!(one.ask(0, at(1001, false)).is_some());
    }

    #[test]
    fn reasons_to_draw_nothing() {
        let mut one = running(DISPLAY);
        assert!(one.inhibit() && !one.inhibit());
        assert_eq!(one.ask(0, at(1001, false)), None);
        one.pending = 1;
        assert_eq!(one.dropped(at(1001, false)), None, "still not");
        assert_eq!(one.uninhibit(at(1001, false)), None);
        assert!(one.uninhibit(at(1001, false)).is_some(), "even if nobody has asked");
    }

    #[test]
    fn better_plans() {
        let mut one = running(DISPLAY);
        assert_eq!(one.again(at(1001, false)), None, "there is no plan");
        assert!(one.ask(1001 * MILLISECOND, at(1001, false)).is_some());
        assert!(!one.set_refresh_rate(100_000) && one.set_refresh_rate(50_000));
        assert!(one.again(at(1002, true)).is_some());
        assert_eq!(one.schedule.next_presentation, 1020 * MILLISECOND);
    }
}
