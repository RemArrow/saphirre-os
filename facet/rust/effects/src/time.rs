// SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The time of animations, which goes on with the frames on the screen.

/// Turns the times of frames, in nanoseconds, into steps of an animation, in milliseconds.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clock {
    pub last: i64,
    pub running: bool,
}

impl Clock {
    /// The refresh rate is in thousandths of a hertz, or 0 to take steps of any length.
    pub fn tick(&mut self, now: i64, refresh_rate: u32) -> i64 {
        let mut step = 0;
        if self.running {
            step = (now - self.last) / 1_000_000;
            if step <= 0 {
                // Waits until a whole millisecond is over, or rounding would eat up all time.
                return 0;
            }
        }
        if refresh_rate > 0 {
            // After a missed frame, a smooth motion matters more than being on time.
            step = step.min(1_000_000 / i64::from(refresh_rate.min(60_000)));
        }
        *self = Clock { last: now, running: true };
        step
    }
}

/// How far an animation is. Times are in milliseconds.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timeline {
    pub clock: Clock,
    pub duration: i64,
    pub elapsed: i64,
    pub backward: bool,
    pub done: bool,
    /// Whether it jumps to the other end when it is turned around at the very start.
    pub strict_source: bool,
    /// Whether it stays done when it is turned around at the end.
    pub strict_target: bool,
}

impl Timeline {
    pub fn progress(&self) -> f64 { self.elapsed as f64 / self.duration as f64 }

    /// The progress as seen from the start, whichever way it goes.
    pub fn position(&self) -> f64 { if self.backward { 1.0 - self.progress() } else { self.progress() } }

    pub fn advance(&mut self, now: i64, refresh_rate: u32) {
        if !self.done {
            self.elapsed += self.clock.tick(now, refresh_rate);
            self.finish();
        }
    }

    pub fn reset(&mut self) {
        self.clock = Clock::default();
        self.elapsed = 0;
        self.done = false;
    }

    pub fn set_elapsed(&mut self, elapsed: i64) {
        if elapsed != self.elapsed {
            self.reset();
            self.elapsed = elapsed;
            self.finish();
        }
    }

    /// Keeps the progress.
    pub fn set_duration(&mut self, duration: i64) {
        if duration != self.duration {
            self.elapsed = (self.progress() * duration as f64 + 0.5) as i64;
            self.duration = duration;
            self.finish();
        }
    }

    pub fn set_direction(&mut self, backward: bool) {
        if backward == self.backward {
            return;
        }
        self.backward = backward;
        if self.elapsed > 0 || self.strict_source {
            self.elapsed = self.duration - self.elapsed;
        }
        self.done &= self.strict_target;
        self.finish();
    }

    fn finish(&mut self) {
        if self.elapsed >= self.duration {
            self.elapsed = self.duration;
            self.done = true;
            self.clock = Clock::default();
        }
    }
}
