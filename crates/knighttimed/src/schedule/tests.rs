// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn when(text: &str, zone: &TimeZone) -> Timestamp { text.parse::<jiff::civil::DateTime>().unwrap().to_zoned(zone.clone()).unwrap().timestamp() }

fn clock(ms: i64, zone: &TimeZone) -> String { Timestamp::from_millisecond(ms).unwrap().to_zoned(zone.clone()).strftime("%d %H:%M").to_string() }

#[test]
fn by_the_clock() {
    let zone = TimeZone::get("Europe/Berlin").unwrap();
    let days = Times::default().schedule(when("2026-12-24T20:00", &zone), &zone);
    assert_eq!(days.len(), 8);
    let show = |c: &Cycle| [c.morning.0, c.morning.1, c.noon, c.evening.0, c.evening.1].map(|t| clock(t, &zone)).join(", ");
    assert_eq!(show(&days[0]), "23 06:00, 23 06:30, 23 12:00, 23 18:00, 23 18:30");
    assert_eq!(show(&days[7]), "30 06:00, 30 06:30, 30 12:00, 30 18:00, 30 18:30");
}

#[test]
fn evening_after_midnight() {
    let zone = TimeZone::UTC;
    let times = Times { morning: Time::constant(10, 0, 0, 0), evening: Time::constant(2, 0, 0, 0), transition: 0 };
    let day = times.schedule(when("2026-06-10T12:00", &zone), &zone)[1];
    assert_eq!([day.morning.0, day.noon, day.evening.0].map(|t| clock(t, &zone)), ["10 10:00", "10 18:00", "11 02:00"]);
}

#[test]
fn the_day_that_the_clocks_change() {
    let zone = TimeZone::get("Europe/Berlin").unwrap();
    // The sun doesn't care, and at noon the clock is right again.
    let days = Times::default().schedule(when("2026-03-28T12:00", &zone), &zone);
    assert_eq!(days[2].noon - days[1].noon, 23 * 3_600_000);
    assert_eq!(clock(days[2].morning.0, &zone), "29 06:00");
}

#[test]
fn by_the_sun() {
    let zone = TimeZone::get("Europe/Berlin").unwrap();
    let berlin = Place::new(52.52, 13.405).unwrap();
    let day = at(berlin, when("2026-06-21T12:00", &zone), &zone).unwrap()[1];
    // KDE's program says the same.
    assert_eq!([day.morning.0, day.morning.1, day.noon, day.evening.0, day.evening.1].map(|t| clock(t, &zone)), ["21 03:52", "21 04:43", "21 13:08", "21 21:33", "21 22:23"]);
    assert!(at(Place::new(69.65, 18.96).unwrap(), when("2026-06-21T12:00", &zone), &zone).is_none(), "midnight sun");
}

#[test]
fn distances() {
    let (berlin, munich) = (Place::new(52.52, 13.405).unwrap(), Place::new(48.137, 11.575).unwrap());
    assert!((berlin.distance(munich) - 504_000.).abs() < 1000.);
    assert_eq!(berlin.distance(berlin), 0.);
    assert!(Place::new(91., 0.).is_none() && Place::new(f64::NAN, 0.).is_none());
}
