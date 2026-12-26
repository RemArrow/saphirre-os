// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn when(text: &str, zone: &TimeZone) -> Timestamp { text.parse::<jiff::civil::DateTime>().unwrap().to_zoned(zone.clone()).unwrap().timestamp() }

fn clock(ms: i64, zone: &TimeZone) -> String { Timestamp::from_millisecond(ms).unwrap().to_zoned(zone.clone()).strftime("%d %H:%M").to_string() }

#[test]
fn by_the_sun() {
    let zone = TimeZone::get("Europe/Berlin").unwrap();
    let berlin = Place::new(52.52, 13.405).unwrap();
    let day = at(berlin, when("2026-06-21T12:00", &zone), &zone).unwrap().0[1];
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
