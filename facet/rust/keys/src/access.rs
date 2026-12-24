// SPDX-FileCopyrightText: 2022 Nicolas Fella <nicolas.fella@gmx.de>
// SPDX-FileCopyrightText: 2023 Nicolas Fella <nicolas.fella@gmx.de>
// SPDX-FileCopyrightText: 2025 Martin Riethmayer <ripper@freakmail.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL

use crate::{ALT, ALT_GR, CONTROL, META, SHIFT, State};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

#[derive(Default)]
pub struct BounceKeys {
    // Event timestamps are in microseconds. Even rejected presses restart the delay.
    last: HashMap<i32, (i64, bool)>,
}

impl BounceKeys {
    pub fn clear(&mut self) { self.last.clear(); }

    pub fn filter(&mut self, key: i32, state: State, time: i64, delay: i32) -> bool {
        match state {
            State::Pressed => {
                let rejected = self.last.get(&key).is_some_and(|&(last, _)| time.saturating_sub(last) < i64::from(delay) * 1000);
                self.last.insert(key, (time, rejected));
                rejected
            }
            State::Repeated => self.last.get(&key).is_some_and(|&(_, rejected)| rejected),
            State::Released => false,
        }
    }
}

#[derive(Default)]
pub struct SlowKeys {
    // Use a monotonic clock in nanoseconds. Repeated events can have the original timestamp.
    held: HashMap<i32, (i64, u32)>,
}

#[derive(Default, Clone, Copy)]
#[repr(C)]
pub struct Bells {
    pub press: bool,
    pub reject: bool,
    pub accept: bool,
}

#[derive(Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Filtered {
    pub state: State,
    pub consumed: bool,
    pub bell: bool,
}

impl SlowKeys {
    pub fn clear(&mut self) { self.held.clear(); }

    pub fn filter(&mut self, key: i32, state: State, now: i64, delay: i32, bells: Bells) -> Filtered {
        if state == State::Released {
            let consumed = self.held.remove(&key).is_some_and(|(_, sent)| sent == 0);
            return Filtered { state, consumed, bell: false };
        }
        match self.held.entry(key) {
            Entry::Vacant(entry) => {
                entry.insert((now, 0));
                Filtered { state, consumed: true, bell: bells.press }
            }
            Entry::Occupied(mut entry) => {
                let (last, sent) = entry.get_mut();
                if now.saturating_sub(*last) < i64::from(delay) * 1_000_000 {
                    return Filtered { state, consumed: true, bell: bells.reject };
                }
                let state = if *sent == 0 { State::Pressed } else { State::Repeated };
                *last = now;
                *sent = sent.wrapping_add(1);
                Filtered { state, consumed: false, bell: bells.accept }
            }
        }
    }
}

const MODIFIERS: u32 = SHIFT | CONTROL | META | ALT | ALT_GR;

#[derive(Default, Clone, Copy)]
#[repr(C)]
pub struct StickyConfig {
    pub lock: bool,
    pub notify: bool,
    pub auto_off: bool,
    pub bell: bool,
}

#[derive(Default)]
#[repr(C)]
pub struct StickyKeys {
    pub pressed: u32,
    pub latched: u32,
    pub locked: u32,
    pub config: StickyConfig,
}

#[derive(Default, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Changes {
    pub latch: u32,
    pub unlatch: u32,
    pub lock: u32,
    pub unlock: u32,
    pub bell: bool,
    pub notify: bool,
    pub disable: bool,
}

impl StickyKeys {
    pub fn configure(&mut self, config: StickyConfig, enabled: bool) -> Changes {
        self.config = config;
        let mut changes = Changes::default();
        if !config.lock {
            changes.unlock = self.locked;
            self.locked = 0;
        }
        if !enabled {
            // With locking still configured, KWin only clears the latch on a locked key.
            changes.unlatch = self.latched | self.locked;
            self.latched = 0;
            self.locked = 0;
        }
        changes
    }

    pub fn key(&mut self, modifier: u32, state: State) -> Changes {
        let mut changes = Changes::default();
        if modifier & MODIFIERS == 0 {
            if state != State::Released {
                if self.config.auto_off && self.pressed != 0 {
                    changes.disable = true;
                    changes.unlock = MODIFIERS;
                    self.locked = 0;
                }
                changes.unlatch = self.unlatch();
            }
        } else if state != State::Released {
            self.pressed |= modifier;
        } else if self.pressed & modifier != 0 {
            self.pressed &= !modifier;
            changes.bell = self.config.bell;
            if self.locked & modifier != 0 {
                self.locked &= !modifier;
                changes.unlock = modifier;
            } else if self.latched & modifier == 0 {
                self.latched |= modifier;
                changes.latch = modifier;
            } else if self.config.lock {
                self.latched &= !modifier;
                self.locked |= modifier;
                changes.unlatch = modifier;
                changes.lock = modifier;
                changes.notify = self.config.notify;
            }
        }
        changes
    }

    /// A click or ordinary key consumes all unlocked modifiers, including ones still held.
    pub fn unlatch(&mut self) -> u32 {
        self.latched = 0;
        self.pressed &= self.locked;
        MODIFIERS & !self.locked
    }
}
