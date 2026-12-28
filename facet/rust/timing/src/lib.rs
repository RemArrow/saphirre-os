// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Decides when to start drawing the next frame: as late as possible, so that it shows the latest mouse position,
//! but early enough to be done when the display takes it. All times are nanoseconds of the monotonic clock.
#![forbid(unsafe_code)]
pub mod light;
#[cfg(test)]
mod tests;
pub mod waiting;

const MICROSECOND: i64 = 1000;
const MILLISECOND: i64 = 1000 * MICROSECOND;
const SECOND: i64 = 1000 * MILLISECOND;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The display takes a new picture at fixed times.
    VSync,
    /// The display waits for the picture (FreeSync, G-Sync).
    AdaptiveSync,
    /// The display changes to the new picture in the middle of the old one, which tears it apart.
    Async,
    AdaptiveAsync,
}

/// Remembers how long drawing took.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Journal {
    average: i64,
    variance: i64,
    last_add: i64,
    started: bool,
}

/// `weight` of the new value and the rest of the old one.
fn mix(new: i64, old: i64, weight: f64) -> i64 { (new as f64 * weight + old as f64 * (1.0 - weight)).round() as i64 }

impl Journal {
    fn add(&mut self, render_time: i64, presented: i64) {
        let elapsed = if self.started { presented - self.last_add } else { 10 * SECOND };
        (self.last_add, self.started) = (presented, true);
        // Frames that took longer than usual count at once, and are forgotten slowly.
        let excess = (render_time - self.average).max(0);
        let weight = (elapsed as f64 / (6 * SECOND) as f64).clamp(0.001, 0.1);
        self.variance = mix(excess, self.variance, weight).max(excess);
        let weight = (elapsed as f64 / (500 * MILLISECOND) as f64).clamp(0.01, 1.0);
        self.average = mix(render_time, self.average, weight);
    }

    fn prediction(&self) -> i64 { self.average + 2 * self.variance }
}

/// What the display and its driver need.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Display {
    /// In thousandths of a hertz.
    pub refresh_rate: i32,
    /// How many frames may be waiting at the same time.
    pub max_pending_frames: i32,
    /// How long before the display takes a picture it has to be ready.
    pub safety_margin: i64,
    pub mode: Mode,
}

impl Display {
    pub fn interval(&self) -> i64 { 1000 * SECOND / i64::from(self.refresh_rate.max(1)) }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Schedule {
    /// When the display took the last frame, and when it should take the next one.
    pub last_presentation: i64,
    pub next_presentation: i64,
    /// The next frame was asked for this time or later.
    not_before: i64,
    journal: Journal,
    /// Whether frames are started more than one refresh ahead, and for how many frames that hasn't been necessary.
    triple_buffering: bool,
    calm_frames: i32,
}

/// How many times `interval` fits into `time`, at least 0.
fn whole(time: i64, interval: i64) -> i64 { (time / interval).max(0) }
fn nearest(time: i64, interval: i64) -> i64 { (time as f64 / interval as f64).round().max(0.0) as i64 }

impl Schedule {
    /// How long the next frame will probably take.
    pub fn predicted_render_time(&self) -> i64 { self.journal.prediction() }

    pub fn rendered(&mut self, took: i64, presented: i64) {
        // Below that, times say little: when the processor or the graphics card wakes up, everything takes longer.
        self.journal.add(took.max(2 * MILLISECOND), presented);
    }

    /// Whether a frame that is already planned comes too late for this request.
    pub fn is_earlier(&self, not_before: i64) -> bool { not_before < self.not_before }

    /// Whether that time has come for the frame that is planned.
    pub fn is_past(&self, now: i64) -> bool { now > self.not_before }

    /// A frame was presented. Returns whether the time makes sense: some drivers report nonsense.
    pub fn presented(&mut self, time: i64, now: i64) -> bool {
        let plausible = self.last_presentation <= time;
        self.last_presentation = if plausible { time } else { now };
        plausible
    }

    /// Plans the next frame, for the first refresh after the one at `after` and after `not_before`. `planned` says
    /// whether there already is a plan, which this may correct. Returns when to start, or nothing if the plan stays.
    pub fn plan(&mut self, display: &Display, now: i64, after: i64, not_before: i64, planned: bool) -> Option<i64> {
        let interval = display.interval();
        let last = self.last_presentation;
        let not_before = not_before.max(now);
        // The millisecond is for timers and the scheduler, which are never quite on time.
        let mut duration = (self.journal.prediction() + display.safety_margin + MILLISECOND).min(2 * interval);

        let target = match display.mode {
            Mode::VSync => {
                // Refreshes are counted from the last presentation.
                let requested = whole(not_before - last, interval) + 1;
                if requested > 100 {
                    // After a longer pause the graphics card is asleep, and the first frame takes longer.
                    duration = duration.max(interval - MICROSECOND);
                }
                let ahead = self.refreshes_ahead(display, interval, &mut duration);
                let refresh = if planned && not_before >= self.not_before {
                    // The same frame, with better numbers. Keep the refresh it was planned for, or a pessimistic
                    // guess would drop a frame for nothing.
                    nearest(self.next_presentation - last, interval)
                } else {
                    (whole(now - last, interval) + ahead).max(nearest(after - last, interval) + 1).max(requested)
                };
                last + refresh * interval
            }
            Mode::AdaptiveSync => {
                self.stop_triple_buffering();
                not_before.max(last + interval)
            }
            Mode::Async | Mode::AdaptiveAsync => {
                self.stop_triple_buffering();
                not_before
            }
        };

        let corrects = !planned || not_before >= self.not_before || target < self.next_presentation;
        self.not_before = not_before;
        if !corrects {
            return None;
        }
        self.next_presentation = target;
        Some(target - duration)
    }

    fn stop_triple_buffering(&mut self) { (self.triple_buffering, self.calm_frames) = (false, 0); }

    /// How many refreshes ahead to start. Going from two frames ahead to one drops a frame, so this waits until it is
    /// sure to be worth it.
    fn refreshes_ahead(&mut self, display: &Display, interval: i64, duration: &mut i64) -> i64 {
        let ahead = (*duration / interval + 1).min(display.max_pending_frames.into());
        if ahead > 1 {
            (self.triple_buffering, self.calm_frames) = (true, 0);
            return ahead;
        } else if !self.triple_buffering {
            return ahead;
        } else if self.calm_frames >= 10 {
            self.triple_buffering = false;
            return ahead;
        }
        let barely = *duration as f64 >= interval as f64 * 0.95;
        self.calm_frames = if barely { 0 } else { self.calm_frames + 1 };
        *duration = interval;
        2
    }
}
