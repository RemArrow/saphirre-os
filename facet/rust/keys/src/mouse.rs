// SPDX-FileCopyrightText: 2022 Nicolas Fella <nicolas.fella@gmx.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL

use crate::State;

// Linux keypad scan codes and pointer button numbers.
const DIRECTIONS: [(u32, i32, i32); 8] = [
    (71, -5, -5), (72, 0, -5), (73, 5, -5),
    (75, -5, 0),               (77, 5, 0),
    (79, -5, 5),  (80, 0, 5),  (81, 5, 5),
];
const CENTER: u32 = 76;
const SLASH: u32 = 98;
const ASTERISK: u32 = 55;
const MINUS: u32 = 74;
const LEFT: u32 = 0x110;
const RIGHT: u32 = 0x111;
const MIDDLE: u32 = 0x112;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum Action {
    Pass,
    Consume,
    Delay,
    Move,
    Stop,
    Click,
}

#[derive(Default)]
#[repr(C)]
pub struct MouseKeys {
    pub held: u32,
    pub button: u32,
    pub step: i32,
    pub steps_to_max: i32,
    pub curve: i32,
    pub max_speed: i32,
    pub enabled: bool,
}

#[derive(Debug, PartialEq)]
#[repr(C)]
pub struct Motion {
    pub x: f64,
    pub y: f64,
}

impl MouseKeys {
    pub fn configure(&mut self, enabled: bool, steps_to_max: i32, curve: i32, max_speed: i32) {
        self.enabled = enabled;
        self.steps_to_max = steps_to_max;
        self.curve = curve;
        self.max_speed = max_speed;
        if enabled {
            self.held = 0;
            self.button = LEFT;
            self.step = 0;
        }
    }

    pub fn key(&mut self, scan: u32, state: State) -> Action {
        if !self.enabled {
            return Action::Pass;
        }
        if let Some(index) = DIRECTIONS.iter().position(|&(key, ..)| key == scan) {
            let bit = 1 << index;
            match state {
                State::Pressed => {
                    self.held |= bit;
                    return if self.held == bit { Action::Delay } else { Action::Move };
                }
                State::Released if self.held & bit != 0 => {
                    self.held &= !bit;
                    if self.held == 0 {
                        self.step = 0;
                        return Action::Stop;
                    }
                }
                _ => {}
            }
        } else {
            match scan {
                CENTER if state != State::Repeated => return Action::Click,
                CENTER => {}
                SLASH => self.button = LEFT,
                ASTERISK => self.button = MIDDLE,
                MINUS => self.button = RIGHT,
                _ => return Action::Pass,
            }
        }
        Action::Consume
    }

    // Section 10.5 of the XKB library specification. Keep the order of the two powers.
    pub fn factor(&self, step: i32) -> f64 {
        let speed = f64::from(self.max_speed);
        if step > self.steps_to_max {
            return speed;
        }
        let exponent = 1.0 + f64::from(self.curve) / 1000.0;
        (speed / f64::from(self.steps_to_max).powf(exponent)) * f64::from(step).powf(exponent)
    }

    pub fn motion(&mut self, repeat: bool) -> Motion {
        let (mut x, mut y) = (0, 0);
        for (i, &(_, dx, dy)) in DIRECTIONS.iter().enumerate() {
            if self.held & (1 << i) != 0 {
                x += dx;
                y += dy;
            }
        }
        let scale = if repeat {
            self.step = self.step.saturating_add(1);
            self.factor(self.step)
        } else {
            1.0
        };
        Motion { x: f64::from(x) * scale, y: f64::from(y) * scale }
    }
}
