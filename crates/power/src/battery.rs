// SPDX-FileCopyrightText: 2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2015 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2023 Natalie Clarius <natalie.clarius@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How long the battery lasts, and when to warn.
use crate::settings::{Deed, Global, Source};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How long the user has to find the cord.
pub const COUNTDOWN: Duration = Duration::from_secs(60);

/// All batteries together, in watt-hours and watts
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Energy {
    pub now: f64,
    pub full: f64,
    /// Less than nothing while it's used up
    pub rate: f64,
    /// In seconds
    pub measured: u64,
}

/// In milliseconds, until it's empty or full. Zero if nobody knows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Remaining {
    pub exact: u64,
    /// Doesn't jump when a program is busy for a moment.
    pub smooth: u64,
    rate: f64,
    measured: u64,
}

impl Remaining {
    pub fn measure(&mut self, energy: Energy) {
        let Energy { now, full, rate, measured } = energy;
        let time = |energy: f64, rate: f64| (3_600_000. * energy / rate) as u64;
        self.exact = if rate > 0. {
            time(full - now, rate)
        } else if rate < 0. {
            time(-now, rate)
        } else {
            0
        };
        if rate > 0. || self.exact == 0 {
            self.smooth = self.exact;
            return;
        }
        // The longer ago the last one was, the more the new one counts.
        let weight = 0.005 * measured.saturating_sub(self.measured).min(60) as f64;
        self.rate = if self.rate == 0. { rate } else { self.rate * (1. - weight) + rate * weight };
        self.measured = measured;
        self.smooth = time(-now, self.rate);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Supply {
    /// Nobody knows if it's below 0.
    pub percent: i32,
    pub full: bool,
}

/// The batteries that the computer runs on. Those in mice and headphones aren't here.
#[derive(Clone, Debug, Default)]
pub struct Supplies(pub BTreeMap<String, Supply>);

impl Supplies {
    /// In percent, if anybody knows. Two half full ones are as good as a full one.
    pub fn charge(&self) -> Option<i32> { self.0.values().map(|b| b.percent).filter(|p| *p >= 0).reduce(|a, b| a + b) }

    pub fn has_more_than(&self, limit: i32) -> bool { self.charge().is_some_and(|c| c > limit) }

    /// Never when nobody knows: then nothing may happen to the computer because of it.
    pub fn is_down_to(&self, limit: i32) -> bool { self.charge().is_some_and(|c| c <= limit) }

    pub fn full(&self) -> bool { self.0.values().all(|b| b.full) }

    pub fn source(&self, plugged: bool, low: i32) -> Source {
        if plugged || self.0.is_empty() {
            Source::Cord
        } else if self.is_down_to(low) {
            Source::LowBattery
        } else {
            Source::Battery
        }
    }
}

/// What becomes of the two warnings on the screen
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    ShowLow { percent: i32, plugged: bool },
    ShowCritical { percent: i32, then: Deed },
    RenameLow(i32),
    RenameCritical(i32),
    CloseLow,
    CloseCritical,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Warnings {
    /// The percentage that each of them shows, while it's open
    low: Option<i32>,
    critical: Option<i32>,
    /// When the computer goes to sleep, or whatever the user chose
    pub until: Option<Instant>,
}

impl Warnings {
    /// The percentage has changed, or everything is looked at again: then `before` is above every limit.
    /// Whether there was a warning, and what to do. `even_plugged` is for a cord that gives too little.
    pub fn check(&mut self, percent: i32, before: i32, plugged: bool, even_plugged: bool, settings: &Global, now: Instant) -> (bool, Vec<Step>) {
        let mut steps = self.update(percent, settings);
        if plugged && !even_plugged {
            return (false, steps);
        }
        let falls_to = |limit| percent <= limit && before > limit;
        if falls_to(settings.critical) {
            // Those that are open go at once, so nobody reads their new percentage.
            steps.retain(|s| !matches!(s, Step::RenameLow(_) | Step::RenameCritical(_)));
            steps.extend(self.close_low());
            if self.critical.replace(percent).is_some() {
                steps.push(Step::CloseCritical);
            }
            // Everything else only asks the user to save their work.
            if matches!(settings.at_critical, Deed::Sleep | Deed::Hibernate | Deed::ShutDown) {
                self.until = Some(now + COUNTDOWN);
            }
            steps.push(Step::ShowCritical { percent, then: settings.at_critical });
        } else if falls_to(settings.low) {
            if self.low.is_none() {
                self.low = Some(percent);
                steps.push(Step::ShowLow { percent, plugged });
            }
        } else {
            return (false, steps);
        }
        (true, steps)
    }

    /// Warnings that stay open show the percentage, and go when it's better.
    pub fn update(&mut self, percent: i32, settings: &Global) -> Vec<Step> {
        let other = |shown: &mut Option<i32>| shown.as_mut().is_some_and(|s| std::mem::replace(s, percent) != percent);
        let low = if percent > settings.low { self.close_low() } else { other(&mut self.low).then_some(Step::RenameLow(percent)) };
        let critical = if percent > settings.critical { self.cancel() } else { other(&mut self.critical).then_some(Step::RenameCritical(percent)) };
        low.into_iter().chain(critical).collect()
    }

    pub fn close_low(&mut self) -> Option<Step> { self.low.take().map(|_| Step::CloseLow) }

    /// The user has pressed Cancel, or the cord is in again.
    pub fn cancel(&mut self) -> Option<Step> {
        self.until = None;
        self.close_critical()
    }

    pub fn close_critical(&mut self) -> Option<Step> { self.critical.take().map(|_| Step::CloseCritical) }

    /// The user has closed one. The countdown goes on.
    pub fn closed(&mut self, critical: bool) { *(if critical { &mut self.critical } else { &mut self.low }) = None; }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: Global = Global { pause_players: true, low: 10, critical: 5, at_critical: Deed::Sleep, low_device: 10, refused: Vec::new() };

    #[test]
    fn time_until_empty_and_full() {
        let mut time = Remaining::default();
        let energy = |now, rate, measured| Energy { now, full: 50., rate, measured };
        time.measure(energy(20., -10., 1000));
        assert_eq!((time.exact, time.smooth), (7_200_000, 7_200_000));
        time.measure(energy(20., -20., 1010));
        time.measure(energy(20., -20., 1010));
        assert_eq!((time.exact, time.smooth), (3_600_000, 6_857_142), "only a little faster");
        time.measure(energy(20., -20., 500));
        assert_eq!(time.smooth, 6_857_142, "somebody has set the clock back");
        time.measure(energy(20., -20., 9000));
        assert_eq!(time.smooth, 5_393_258);
        time.measure(energy(20., 30., 1070));
        assert_eq!((time.exact, time.smooth), (3_600_000, 3_600_000));
        time.measure(energy(50., 0., 1080));
        assert_eq!((time.exact, time.smooth), (0, 0));
        time.measure(energy(51., 1., 1090));
        assert_eq!(time.exact, 0, "fuller than full");
    }

    #[test]
    fn where_the_power_comes_from() {
        let mut all = Supplies::default();
        assert_eq!((all.source(false, 10), all.charge(), all.is_down_to(10)), (Source::Cord, None, false), "no battery at all");
        all.0.insert("a".into(), Supply { percent: -1, full: false });
        assert_eq!((all.source(false, 10), all.charge(), all.is_down_to(10)), (Source::Battery, None, false), "nobody knows how much is left");
        all.0.insert("a".into(), Supply { percent: 6, full: false });
        assert_eq!((all.source(false, 10), all.source(true, 10)), (Source::LowBattery, Source::Cord));
        all.0.insert("b".into(), Supply { percent: 6, full: true });
        assert_eq!((all.source(false, 10), all.full()), (Source::Battery, false));
    }

    #[test]
    fn warns_once_each() {
        let (mut warnings, now) = (Warnings::default(), Instant::now());
        let check = |warnings: &mut Warnings, percent, before| warnings.check(percent, before, false, true, &SETTINGS, now);
        assert_eq!(check(&mut warnings, 11, 12), (false, vec![]));
        assert_eq!(check(&mut warnings, 10, 11), (true, vec![Step::ShowLow { percent: 10, plugged: false }]));
        assert_eq!(check(&mut warnings, 9, 10), (false, vec![Step::RenameLow(9)]));
        // After sleeping, everything is looked at again.
        assert_eq!(check(&mut warnings, 9, 1000), (true, vec![]));
        let critical = Step::ShowCritical { percent: 5, then: Deed::Sleep };
        assert_eq!(check(&mut warnings, 5, 9), (true, vec![Step::CloseLow, critical]));
        assert_eq!(warnings.until, Some(now + COUNTDOWN));
        warnings.closed(true);
        assert_eq!((check(&mut warnings, 4, 5), warnings.until), ((false, vec![]), Some(now + COUNTDOWN)));
        assert_eq!((warnings.update(6, &SETTINGS), warnings.until), (vec![], None));
    }

    #[test]
    fn plugged_in() {
        let (mut warnings, now) = (Warnings::default(), Instant::now());
        assert_eq!(warnings.check(4, 1000, true, false, &SETTINGS, now), (false, vec![]));
        let save = Global { at_critical: Deed::Nothing, ..SETTINGS };
        assert!(warnings.check(4, 6, true, true, &save, now).0);
        assert_eq!((warnings.until, warnings.cancel(), warnings.cancel()), (None, Some(Step::CloseCritical), None));
    }
}
