// SPDX-FileCopyrightText: 2012 Allen Winter <winter@kde.org>
// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When the sun is how high, after NOAA's solar calculator. Angles are radians, days are Julian, `t` is centuries since 2000.
use std::f64::consts::TAU;

const DAY: f64 = 86400.;
const EPOCH: f64 = 2_440_587.5;
/// The sun is a disk and the air bends its light, so it rises before its middle does.
const RISE: f64 = -0.833;
/// Between this and sunrise it's bright enough to see without a lamp.
const CIVIL: f64 = -6.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub latitude: f64,
    pub longitude: f64,
}

/// Seconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Day {
    pub noon: i64,
    pub dawn: i64,
    pub sunrise: i64,
    pub sunset: i64,
    pub dusk: i64,
}

impl Place {
    pub fn new(latitude: f64, longitude: f64) -> Option<Self> {
        ((-90.0..=90.).contains(&latitude) && (-180.0..=180.).contains(&longitude)).then_some(Self { latitude, longitude })
    }

    /// Metres, on a ball.
    pub fn distance(self, other: Self) -> f64 {
        let half = |a: f64, b: f64| ((b - a).to_radians() / 2.).sin().powi(2);
        let y = half(self.latitude, other.latitude)
            + self.latitude.to_radians().cos() * other.latitude.to_radians().cos() * half(self.longitude, other.longitude);
        2. * y.sqrt().asin() * 6_371_007.2
    }

    /// The day whose noon is the nearest to `time`. Nothing if the sun doesn't rise or set.
    pub fn day(self, time: i64) -> Option<Day> {
        let turn = self.longitude.to_radians() / TAU;
        let mean = (time as f64 / DAY + EPOCH + turn).round() - turn;
        let noon = mean - equation_of_time(centuries(mean)) / TAU;
        let declination = declination(centuries(noon));
        let latitude = self.latitude.to_radians();
        let at = |height: f64, side: f64| {
            let cos = (90. - height).to_radians().cos() / (latitude.cos() * declination.cos()) - latitude.tan() * declination.tan();
            let part = cos.acos() / TAU;
            // Near the poles minutes become hours, and the result means nothing.
            (0.05..=0.45).contains(&part).then(|| seconds(noon + side * part))
        };
        Some(Day { noon: seconds(noon), dawn: at(CIVIL, -1.)?, sunrise: at(RISE, -1.)?, sunset: at(RISE, 1.)?, dusk: at(CIVIL, 1.)? })
    }
}

fn seconds(day: f64) -> i64 { ((day - EPOCH) * DAY).round() as i64 }

fn centuries(day: f64) -> f64 { (day - 2_451_545.) / 36525. }

fn mean_longitude(t: f64) -> f64 { ((280.46646 + t * (36000.76983 + t * 0.0003032)) % 360.).to_radians() }

fn mean_anomaly(t: f64) -> f64 { (357.52911 + t * (35999.05029 - 0.0001537 * t)).to_radians() }

fn node(t: f64) -> f64 { (125.04 - 1934.136 * t).to_radians() }

fn obliquity(t: f64) -> f64 {
    let mean = 23. + (26. + (21.448 - t * (46.815 + t * (0.00059 - t * 0.001813))) / 60.) / 60.;
    (mean + 0.00256 * node(t).cos()).to_radians()
}

fn declination(t: f64) -> f64 {
    let a = mean_anomaly(t);
    let center = a.sin() * (1.914602 - t * (0.004817 + 0.000014 * t)) + (2. * a).sin() * (0.019993 - 0.000101 * t) + (3. * a).sin() * 0.000289;
    let longitude = (mean_longitude(t) + center.to_radians()).to_degrees() - 0.00569 - 0.00478 * node(t).sin();
    (obliquity(t).sin() * longitude.to_radians().sin()).asin()
}

/// How much later than the mean sun the real one is.
fn equation_of_time(t: f64) -> f64 {
    let e = 0.016708634 - t * (0.000042037 + 0.0000001267 * t);
    let (l, a, y) = (mean_longitude(t), mean_anomaly(t), (obliquity(t) / 2.).tan().powi(2));
    y * (2. * l).sin() - 2. * e * a.sin() + 4. * e * y * a.sin() * (2. * l).cos() - 0.5 * y * y * (4. * l).sin() - 1.25 * e * e * (2. * a).sin()
}
