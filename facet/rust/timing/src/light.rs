// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2022, 2025 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a display changes a little with every frame, so that nobody sees steps: how bright it is. And how it takes frames.
use crate::{Mode, SECOND};

/// How bright a display is and should be. Everything is a factor, and 1 is normal.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub wish: f64,
    pub now: f64,
    pub dimming_wish: f64,
    pub dimming: f64,
    /// In thousandths of a hertz.
    pub refresh_rate: i32,
    /// How many steps its backlight has. Below 0 if nobody can change it.
    pub steps: i32,
    /// Whether `now` is known. It isn't before the display got its settings.
    pub known: bool,
    pub hdr: bool,
    /// The one of a laptop, not one with a cable.
    pub internal: bool,
    /// A sensor wants the change, not a person.
    pub automatic: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shine {
    pub brightness: f64,
    pub dimming: f64,
}

/// More light for HDR pictures on a display without HDR.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Headroom {
    /// "Not a number" if this display can't do that.
    pub goal: f64,
    pub next: f64,
}

/// As `std::clamp`, but it accepts that the least is more than the most.
fn between(value: f64, least: f64, most: f64) -> f64 {
    if value < least {
        least
    } else if most < value {
        most
    } else {
        value
    }
}

/// Seeing isn't linear. This describes it roughly.
const GAMMA: f64 = 2.2;
/// Differences below this one are too small to go on for.
const CLOSE: f64 = 0.001;

/// Goes all the way if nobody would go on for the rest.
fn settle(value: f64, wish: f64) -> f64 { if (value - wish).abs() <= CLOSE { wish } else { value } }

impl Light {
    /// How bright the next frame is.
    pub fn next(&self) -> Shine {
        let second = 1000.0 / f64::from(self.refresh_rate);
        // Many displays with a cable have an animation of their own, and with too few steps nobody can make one.
        let at_once = !self.known || (!self.hdr && self.steps >= 0 && (!self.internal || self.steps < 5));
        let brightness = if at_once {
            self.wish
        } else {
            // A sensor makes it darker slowly, because that is annoying, and brighter soon, because then somebody wants to read.
            let speed = match self.automatic {
                true if self.wish < self.now => 0.1,
                true => 0.5,
                false => 3.0,
            };
            let step = speed * 1000.0 / f64::from(self.refresh_rate);
            let now = self.now.powf(1.0 / GAMMA);
            settle(between(self.wish.powf(1.0 / GAMMA), now - step, now + step).powf(GAMMA), self.wish)
        };
        // It gets light again much faster, because then somebody is back.
        let step = 0.5 * second;
        Shine { brightness, dimming: settle(between(self.dimming_wish, self.dimming - step, self.dimming + 6.0 * step), self.dimming_wish) }
    }

    /// Whether the backlight can make room for HDR pictures. Those with a cable would show every change of it.
    pub fn can_boost(&self) -> bool { !self.hdr && self.steps >= 0 && self.known && self.internal }

    /// `wish` is what the pictures want. The faster this goes, the more people see that the backlight changes, and the slower,
    /// the longer they wait for the effect. `frame` is how long one takes.
    pub fn boost(&self, wish: f64, most: f64, now: f64, frame: i64) -> Headroom {
        if !self.can_boost() {
            return Headroom { goal: f64::NAN, next: 1.0 };
        }
        let goal = between(wish, 1.0, most);
        let step = 0.5 * frame as f64 / SECOND as f64;
        Headroom { goal, next: between(goal, now - step, now + step) }
    }

    /// Whether another frame is needed because this one, with `shown`, isn't as bright as it should be.
    pub fn unfinished(&self, shown: Shine, headroom: Headroom) -> bool {
        (shown.brightness - self.wish).abs() > CLOSE || (headroom.next - headroom.goal).abs() > CLOSE || (shown.dimming - self.dimming_wish).abs() > CLOSE
    }
}

/// As `KWin::VrrPolicy`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    Never,
    Always,
    Automatic,
}

impl Policy {
    /// The number can come from a file of KScreen's, where it may be anything. Only the two that are known let the display wait.
    pub fn new(number: i32) -> Policy {
        [Policy::Always, Policy::Automatic].into_iter().find(|policy| *policy as i32 == number).unwrap_or(Policy::Never)
    }
}

impl Mode {
    /// `asked` says whether the window in front wants the display to wait for its frames.
    pub fn choose(can_wait: bool, policy: Policy, asked: bool, tears: bool) -> Mode {
        match can_wait && (policy == Policy::Always || (policy == Policy::Automatic && asked)) {
            true if tears => Mode::AdaptiveAsync,
            true => Mode::AdaptiveSync,
            false if tears => Mode::Async,
            false => Mode::VSync,
        }
    }
}

/// How long a moved mouse pointer may wait for the next frame of a display that waits for frames. `slowest` is the lowest
/// refresh rate of the display in hertz, or 0. Slightly more than that keeps the display from falling below it.
pub fn cursor_delay(slowest: u32) -> i64 { SECOND / i64::from(slowest.wrapping_add(2).max(30)) }

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Light = Light { wish: 1.0, now: 0.5, dimming_wish: 1.0, dimming: 1.0, refresh_rate: 60000, steps: 100, known: true, hdr: false, internal: true, automatic: false };

    #[test]
    fn brightness_goes_step_by_step() {
        let next = LAPTOP.next().brightness;
        assert!(next > 0.5 && next < 0.6, "{next}");
        // Until it is there.
        assert_eq!(Light { now: 0.99, ..LAPTOP }.next().brightness, 1.0);
        let slower = Light { automatic: true, ..LAPTOP }.next().brightness;
        assert!(slower > 0.5 && slower < next);
        let darker = Light { automatic: true, wish: 0.1, ..LAPTOP }.next().brightness;
        assert!(darker < 0.5 && 0.5 - darker < slower - 0.5);
    }

    #[test]
    fn some_displays_change_at_once() {
        for light in [Light { known: false, ..LAPTOP }, Light { internal: false, ..LAPTOP }, Light { steps: 4, ..LAPTOP }] {
            assert_eq!(light.next().brightness, 1.0);
        }
        // Without a backlight or with HDR, we change the picture.
        for light in [Light { steps: -1, internal: false, ..LAPTOP }, Light { hdr: true, internal: false, steps: 2, ..LAPTOP }] {
            assert!(light.next().brightness < 0.6);
        }
    }

    #[test]
    fn dimming_is_slow_and_ends_fast() {
        let step = 0.5 / 60.0;
        assert_eq!(Light { dimming_wish: 0.3, ..LAPTOP }.next().dimming, 1.0 - step);
        assert_eq!(Light { dimming: 0.3, ..LAPTOP }.next().dimming, 0.3 + 6.0 * step);
        assert_eq!(Light { dimming: 0.99, ..LAPTOP }.next().dimming, 1.0);
        // A display that says it has no refresh rate.
        assert_eq!(Light { dimming_wish: 0.3, refresh_rate: 0, ..LAPTOP }.next().dimming, 0.3);
    }

    /// Frame after frame, and with what a display knows after it has shown each one.
    fn play(mut light: Light) -> (Light, usize) {
        let none = Headroom { goal: f64::NAN, next: 1.0 };
        for frames in 1..1000 {
            let shown = light.next();
            (light.now, light.dimming) = (shown.brightness, shown.dimming);
            if !light.unfinished(shown, none) {
                return (light, frames);
            }
        }
        panic!("it never ends")
    }

    #[test]
    fn changes_go_all_the_way() {
        let (dimmed, frames) = play(Light { now: 1.0, dimming_wish: 0.3, ..LAPTOP });
        assert_eq!((dimmed.dimming, frames), (0.3, 84));
        assert_eq!(play(Light { now: 1.0, dimming: 0.3, ..LAPTOP }).0.dimming, 1.0);
        // The last steps in the dark are too small to see, but not for a backlight with many levels.
        for wish in [0.0, 0.0001, 0.02, 0.999] {
            for automatic in [false, true] {
                assert_eq!(play(Light { wish, automatic, ..LAPTOP }).0.now, wish);
            }
        }
    }

    #[test]
    fn room_for_bright_pictures() {
        let frame = SECOND / 50;
        assert_eq!(LAPTOP.boost(4.0, 2.0, 1.0, frame), Headroom { goal: 2.0, next: 1.01 });
        assert_eq!(LAPTOP.boost(1.0, 2.0, 1.005, frame), Headroom { goal: 1.0, next: 1.0 });
        // A display that contradicts itself.
        assert_eq!(LAPTOP.boost(1.0, 0.5, 0.5, frame).goal, 0.5);
        for light in [Light { hdr: true, ..LAPTOP }, Light { internal: false, ..LAPTOP }, Light { steps: -1, ..LAPTOP }, Light { known: false, ..LAPTOP }] {
            let headroom = light.boost(4.0, 2.0, 1.5, frame);
            assert!(headroom.goal.is_nan() && headroom.next == 1.0);
        }
    }

    #[test]
    fn another_frame() {
        let (shown, none) = (Shine { brightness: 1.0, dimming: 1.0 }, Headroom { goal: f64::NAN, next: 1.0 });
        assert!(!LAPTOP.unfinished(shown, none));
        assert!(LAPTOP.unfinished(Shine { brightness: 0.9, ..shown }, none));
        assert!(LAPTOP.unfinished(Shine { dimming: 0.9, ..shown }, none));
        assert!(LAPTOP.unfinished(shown, Headroom { goal: 1.5, next: 1.2 }));
        assert!(!LAPTOP.unfinished(shown, Headroom { goal: 1.2005, next: 1.2 }));
    }

    #[test]
    fn who_waits_for_whom() {
        assert_eq!(Mode::choose(false, Policy::Always, true, false), Mode::VSync);
        assert_eq!(Mode::choose(true, Policy::Never, true, true), Mode::Async);
        assert_eq!(Mode::choose(true, Policy::Automatic, false, false), Mode::VSync);
        assert_eq!(Mode::choose(true, Policy::Automatic, true, false), Mode::AdaptiveSync);
        assert_eq!(Mode::choose(true, Policy::Always, false, true), Mode::AdaptiveAsync);
        assert_eq!([-1, 0, 1, 2, 3].map(Policy::new), [Policy::Never, Policy::Never, Policy::Always, Policy::Automatic, Policy::Never]);
        assert_eq!([0, 10, 28, 48, u32::MAX].map(cursor_delay), [33333333, 33333333, 33333333, 20000000, 33333333]);
    }
}
