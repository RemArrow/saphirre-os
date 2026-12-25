// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Yesterday and the next seven days.
use crate::sun::Place;
use jiff::civil::Time;
use jiff::tz::{Disambiguation, TimeZone};
use jiff::{SignedDuration, Timestamp, ToSpan};

const DAYS: i64 = 7;

/// Milliseconds since 1970
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cycle {
    pub noon: i64,
    pub morning: (i64, i64),
    pub evening: (i64, i64),
}

pub type Schedule = Vec<Cycle>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Times {
    pub morning: Time,
    pub evening: Time,
    /// Seconds
    pub transition: u32,
}

impl Default for Times {
    fn default() -> Self { Self { morning: Time::constant(6, 0, 0, 0), evening: Time::constant(18, 0, 0, 0), transition: 1800 } }
}

impl Times {
    pub fn schedule(self, now: Timestamp, zone: &TimeZone) -> Schedule {
        let seconds = |t: Time| i64::from(t.hour()) * 3600 + i64::from(t.minute()) * 60 + i64::from(t.second());
        // The evening may be after midnight.
        let midnight = if self.morning < self.evening { 0 } else { 86400 };
        let half = (midnight + seconds(self.evening) - seconds(self.morning)) / 2;
        let noon = self.morning.wrapping_add(SignedDuration::from_secs(half));
        let today = now.to_zoned(zone.clone()).date();
        (-1..DAYS).filter_map(|day| {
            let noon = zone.to_zoned(today.checked_add(day.days()).ok()?.to_datetime(noon)).ok()?.timestamp().as_millisecond();
            let from = |start: i64| (start, start + i64::from(self.transition) * 1000);
            Some(Cycle { noon, morning: from(noon - half * 1000), evening: from(noon + half * 1000) })
        }).collect()
    }
}

/// Nothing if on one of the days the sun doesn't rise or set.
pub fn at(place: Place, now: Timestamp, zone: &TimeZone) -> Option<Schedule> {
    let local = zone.to_datetime(now);
    (-1..DAYS).map(|day| {
        // A time that the clock leaves out counts as the nearest one in the direction of the day.
        let side = if day < 0 { Disambiguation::Earlier } else { Disambiguation::Compatible };
        let time = zone.to_ambiguous_zoned(local.checked_add(day.days()).ok()?).disambiguate(side).ok()?;
        let day = place.day(time.timestamp().as_second())?;
        Some(Cycle { noon: day.noon * 1000, morning: (day.dawn * 1000, day.sunrise * 1000), evening: (day.sunset * 1000, day.dusk * 1000) })
    }).collect()
}

#[cfg(test)]
mod tests;
