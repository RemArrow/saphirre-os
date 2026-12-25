// SPDX-FileCopyrightText: 2017 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2024 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Night Light. Temperatures in kelvin, times in milliseconds.
const STEP: i32 = 50;
const DAY: i32 = 6500;

pub fn limit(kelvin: i64) -> i32 { kelvin.clamp(1000, i64::from(DAY)) as i32 }

pub fn step(current: i32, target: i32) -> i32 {
    target.clamp(current.saturating_sub(STEP), current.saturating_add(STEP))
}

/// A difference of one step can be a coincident slow update.
pub fn quick(current: i32, target: i32, preview: bool) -> i32 {
    let difference = current.abs_diff(target);
    if difference <= STEP as u32 { return 0; }
    let duration = if preview { 250 } else { 2000 };
    (duration / (difference as i32 / STEP)).max(1)
}

/// Zero applies the target immediately. A negative interval leaves the timer off.
pub fn slow(current: i32, target: i32, remaining: i64) -> i32 {
    if current == target { return -1; }
    if remaining <= 0 { return 0; }
    (remaining.saturating_mul(i64::from(STEP)) / i64::from(current.abs_diff(target))).clamp(1, i64::from(i32::MAX)) as i32
}

pub fn daylight(started: bool, morning: bool, next_started: bool, next_morning: bool) -> bool {
    (started || next_started) && (!started || morning) && (!next_started || next_morning)
}

pub fn target(day: i32, night: i32, constant: bool, daylight: bool) -> i32 {
    if !constant && daylight { day } else { night }
}

pub fn temperature(day: i32, night: i32, running: bool, constant: bool, daylight: bool, elapsed: i64, duration: i64) -> i32 {
    if !running { return DAY; }
    if constant { return night; }
    let (from, to) = if daylight { (night, day) } else { (day, night) };
    // In this order, because without a transition both are 0.
    if elapsed >= duration { return to; }
    if elapsed <= 0 { return from; }
    (f64::from(from) + elapsed as f64 / duration as f64 * (f64::from(to) - f64::from(from))) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timers() {
        assert_eq!(limit(i64::from(u32::MAX)), DAY);
        assert_eq!(quick(3100, 3150, false), 0);
        assert_eq!(quick(3100, 3251, true), 83);
        assert_eq!(slow(6500, 4500, 1), 1);
        assert_eq!(slow(4500, 4500, 0), -1);
        assert_eq!(step(4501, 4500), 4500);
        assert_eq!(step(4501, 6500), 4551);
    }

    #[test]
    fn transition() {
        assert!(!daylight(true, true, true, false));
        assert_eq!(temperature(5500, 3000, true, false, true, 0, 0), 5500);
        assert_eq!(temperature(5500, 3000, true, false, true, 0, 1), 3000);
        assert_eq!(temperature(5500, 3000, true, false, false, 1, 3), 4666);
        assert_eq!(temperature(5500, 3000, false, false, false, 1, 3), DAY);
        assert_eq!(target(5500, 3000, true, true), 3000);
    }
}
