// SPDX-FileCopyrightText: 2022 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Movements that end like a mass on a spring with a damper.

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub position: f64,
    pub velocity: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// The movement is computed in steps of this many seconds.
    pub step: f64,
    pub anchor: f64,
    pub strength: f64,
    pub damping: f64,
}

impl Spring {
    /// Goes on from the last two steps. What is shown lies between them, and `part` says how far from the first.
    pub fn advance(&self, last: &mut [State; 2], part: &mut f64, milliseconds: i64) {
        *part += (milliseconds as f64 / 1000.0) / self.step;
        while *part > 1.0 {
            *last = [last[1], self.next(last[1])];
            *part -= 1.0;
        }
    }

    /// Takes one step with the method of Runge and Kutta (RK4).
    fn next(&self, state: State) -> State {
        let first = self.slope(state, 0.0, State::default());
        let second = self.slope(state, 0.5 * self.step, first);
        let third = self.slope(state, 0.5 * self.step, second);
        let fourth = self.slope(state, self.step, third);
        let mean = |of: fn(State) -> f64| 1.0 / 6.0 * (of(first) + 2.0 * of(second) + 2.0 * of(third) + of(fourth));
        State { position: state.position + mean(|slope| slope.position) * self.step, velocity: state.velocity + mean(|slope| slope.velocity) * self.step }
    }

    /// How fast position and velocity change, a bit later on the given slope.
    fn slope(&self, state: State, time: f64, slope: State) -> State {
        let (position, velocity) = (state.position + slope.position * time, state.velocity + slope.velocity * time);
        State { position: velocity, velocity: (self.anchor - position) * self.strength + -velocity * self.damping }
    }
}

/// Something that a spring pulls to its anchor, and that rests once it's closer than one pixel.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pulled {
    last: [State; 2],
    part: f64,
    spring: Spring,
}

impl Pulled {
    pub fn new(strength: f64, ratio: f64) -> Self {
        Pulled { last: [State::default(); 2], part: 1.0, spring: Spring { step: 1.0 / 100.0, anchor: 0.0, strength, damping: 2.0 * strength.sqrt() * ratio } }
    }

    fn between(&self, of: fn(&State) -> f64) -> f64 { of(&self.last[0]) * (1.0 - self.part) + of(&self.last[1]) * self.part }
    pub fn position(&self) -> f64 { self.between(|state| state.position) }
    fn velocity(&self) -> f64 { self.between(|state| state.velocity) }
    pub fn is_moving(&self) -> bool { self.is_off_by(1.0) }
    /// Whether it's further from its anchor than that, or faster
    pub fn is_off_by(&self, least: f64) -> bool { (self.position() - self.spring.anchor).abs() > least || self.velocity().abs() > least }
    pub fn anchor(&self) -> f64 { self.spring.anchor }
    pub fn aim(&mut self, to: f64) { self.spring.anchor = to; }

    /// It keeps its speed.
    pub fn pull(&mut self, from: f64, to: f64) {
        self.last[1] = State { position: from, velocity: self.velocity() };
        (self.part, self.spring.anchor) = (1.0, to);
    }

    pub fn advance(&mut self, milliseconds: i64) { self.advance_until(1.0, milliseconds) }

    /// For numbers that aren't pixels. It rests once it's closer than `least`.
    pub fn advance_until(&mut self, least: f64, milliseconds: i64) {
        if !self.is_off_by(least) { return; }
        if self.spring.strength.is_infinite() {
            // Animations are off.
            self.last[1] = State { position: self.spring.anchor, velocity: 0.0 };
        } else {
            self.spring.advance(&mut self.last, &mut self.part, milliseconds);
        }
    }
}
