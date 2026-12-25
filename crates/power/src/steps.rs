// SPDX-FileCopyrightText: 2014 Nikita Skovoroda <chalkerx@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How far one press of a brightness key goes. Every step should look the same, and be a round percentage if possible.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Up,
    Down,
    /// One percent
    UpLittle,
    DownLittle,
}

impl Press {
    pub fn new(number: u32) -> Option<Self> { [Self::Up, Self::Down, Self::UpLittle, Self::DownLittle].get(number as usize).copied() }
}

/// How bright a screen or a keyboard is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Light {
    pub now: i32,
    pub min: i32,
    pub max: i32,
    pub steps: i32,
}

fn screen_steps(max: i32) -> i32 {
    match max {
        ..=20 => max,
        28 | 32 | 34.. => 20,
        _ if max % 5 == 0 => 10,
        // Nothing divides 21, 23, 29 and 31 well. With ten steps they're off by the least.
        _ => (9..=14).find(|s| max % s == 0).unwrap_or(10),
    }
}

fn keyboard_steps(max: i32) -> i32 {
    match max {
        ..=7 => max,
        80.. => 5,
        _ => [5, 4, 6, 3].into_iter().find(|s| max % s == 0).unwrap_or(5),
    }
}

impl Light {
    pub fn screen(now: i32, min: i32, max: i32) -> Self { Self { now, min, max, steps: screen_steps(max) } }

    pub fn keyboard(now: i32, max: i32) -> Self { Self { now, min: 0, max, steps: keyboard_steps(max) } }

    pub fn part(self) -> f64 { self.part_of(self.now) }

    pub fn part_of(self, value: i32) -> f64 { f64::from(value) / f64::from(self.max) }

    pub fn at(self, part: f64) -> i32 { (part.clamp(0., 1.) * f64::from(self.max)).round() as i32 }

    fn at_step(self, step: i32) -> i32 { ((f64::from(step) * f64::from(self.max) / f64::from(self.steps)).round() as i32).min(self.max).max(self.min) }

    fn percent(self, value: i32) -> i32 { (self.part_of(value) * 100.).round() as i32 }

    /// Where a press leads.
    pub fn after(self, press: Press) -> i32 {
        let Self { now, min, max, steps } = self;
        // What's shown are whole percents, so a step has to change them.
        let same = |step, up: bool| {
            let (then, before) = (self.percent(self.at_step(step)), self.percent(now));
            max > 100 && if up { then <= before } else { then >= before }
        };
        let little = |by: f64| (f64::from(max) * (((f64::from(now) * 100. / f64::from(max)).round() + by) / 100.)).round() as i32;
        match press {
            Press::Up if now == max => max,
            Press::Down if now == min => min,
            Press::Up => {
                let step = steps - wide(max - now - 1, steps, max);
                self.at_step(step + i32::from(same(step, true)))
            }
            Press::Down => {
                let step = wide(now - 1, steps, max);
                self.at_step(step - i32::from(same(step, false)))
            }
            Press::UpLittle => little(1.).min(max),
            Press::DownLittle => little(-1.).max(min),
        }
    }
}

/// `a * b / c`. Some screens count so far that the product is too large for 32 bits.
fn wide(a: i32, b: i32, c: i32) -> i32 { (i64::from(a) * i64::from(b) / i64::from(c)) as i32 }

#[cfg(test)]
mod tests {
    use super::*;

    fn all(mut light: Light, press: Press) -> Vec<i32> {
        let mut values = vec![light.now];
        while light.after(press) != light.now {
            light.now = light.after(press);
            values.push(light.now);
        }
        values
    }

    #[test]
    fn steps_that_people_expect() {
        assert_eq!(all(Light::keyboard(0, 3), Press::Up), [0, 1, 2, 3]);
        assert_eq!(all(Light::keyboard(100, 100), Press::Down), [100, 80, 60, 40, 20, 0]);
        assert_eq!(all(Light::screen(0, 0, 10_000), Press::Up).len(), 21);
        assert_eq!(all(Light::screen(6100, 0, 10_000), Press::Up)[..3], [6100, 6500, 7000], "back to round numbers");
        assert_eq!(Light::screen(5000, 0, 10_000).after(Press::UpLittle), 5100);
        assert_eq!(Light::screen(50, 0, 10_000).after(Press::DownLittle), 0);
    }

    /// These are 50 percent already. A press has to change what people see.
    #[test]
    fn almost_on_a_step() {
        let from = |now, press| Light::screen(now, 0, 10_000).after(press);
        assert_eq!([from(5020, Press::Down), from(5060, Press::Down), from(4980, Press::Up), from(4940, Press::Up)], [4500, 5000, 5500, 5000]);
    }

    /// Whatever the hardware can do, every press does something until the end, and it's never more than there is.
    #[test]
    fn always_gets_there() {
        for max in (1..=300).chain([937, 1500, 4095, 19_200, 65_535, 120_000]) {
            for make in [|now, max| Light::screen(now, 0, max), Light::keyboard as fn(i32, i32) -> Light] {
                for (press, from, to) in [(Press::Up, 0, max), (Press::Down, max, 0), (Press::UpLittle, 0, max), (Press::DownLittle, max, 0)] {
                    // One percent of a few levels is nothing. Only screens have these keys, and they always have many.
                    if max < 100 && matches!(press, Press::UpLittle | Press::DownLittle) {
                        continue;
                    }
                    let values = all(make(from, max), press);
                    assert_eq!(values.last(), Some(&to), "{press:?} of {max}: {values:?}");
                    assert!(values.iter().all(|v| (0..=max).contains(v)) && values.len() <= 202, "{press:?} of {max}: {values:?}");
                }
            }
        }
    }
}
