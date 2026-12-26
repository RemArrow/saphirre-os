// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When the sun rises and sets at a place.
use crate::sun::Place;
use jiff::tz::{Disambiguation, TimeZone};
use jiff::{Timestamp, ToSpan};
use saphirre_kde::daylight::{Cycle, DAYS, Schedule};

/// Nothing if on one of the days the sun doesn't rise or set.
pub fn at(place: Place, now: Timestamp, zone: &TimeZone) -> Option<Schedule> {
    let local = zone.to_datetime(now);
    (-1..DAYS).map(|day| {
        // A time that the clock leaves out counts as the nearest one in the direction of the day.
        let side = if day < 0 { Disambiguation::Earlier } else { Disambiguation::Compatible };
        let time = zone.to_ambiguous_zoned(local.checked_add(day.days()).ok()?).disambiguate(side).ok()?;
        let day = place.day(time.timestamp().as_second())?;
        Some(Cycle { noon: day.noon * 1000, morning: (day.dawn * 1000, day.sunrise * 1000), evening: (day.sunset * 1000, day.dusk * 1000) })
    }).collect::<Option<_>>().map(Schedule)
}

#[cfg(test)]
mod tests;
