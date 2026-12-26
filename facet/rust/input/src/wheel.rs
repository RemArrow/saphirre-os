// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2020 Adrien Faveraux <ad1rie3@hotmail.fr>
// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! High resolution wheels for clients that only understand whole clicks.
#[repr(C)]
#[derive(Default, Debug)]
pub struct Wheel {
    distance: f64,
    time: i64,
    remainder: i32,
    direction: i32,
}

#[repr(C)]
#[derive(Default, Debug, PartialEq)]
pub struct Scroll {
    distance: i32,
    clicks: i32,
}

impl Wheel {
    pub fn turn(&mut self, distance: f64, units: i32, time: i64) -> Scroll {
        let direction = units.signum();
        if time.saturating_sub(self.time) >= 1000 || direction != self.direction {
            self.distance = 0.0;
            self.remainder = 0;
        }
        self.direction = direction;
        self.time = time;
        self.distance += distance;
        let total = i64::from(self.remainder) + i64::from(units);
        // Half a click already counts. Pay it back with the next turn.
        if total.abs() < 60 {
            self.remainder = total as i32;
            return Scroll::default();
        }
        let clicks = if total.abs() < 120 { direction } else { (total / 120) as i32 };
        self.remainder = (total - i64::from(clicks) * 120) as i32;
        Scroll { distance: std::mem::take(&mut self.distance) as i32, clicks }
    }
}

#[test]
fn halves_and_resets() {
    let mut wheel = Wheel::default();
    assert_eq!(wheel.turn(1.75, 30, 0), Scroll::default());
    assert_eq!(wheel.turn(1.75, 30, 999), Scroll { distance: 3, clicks: 1 });
    assert_eq!(wheel.turn(3.0, 60, 1000), Scroll::default());
    assert_eq!(wheel.turn(-3.0, -60, 1001), Scroll { distance: -3, clicks: -1 });
    assert_eq!(wheel.turn(-3.0, -60, 2001).clicks, -1);
    assert_eq!(wheel.turn(-1.0, i32::MIN, 2002).clicks, -17895696);
}
