// SPDX-FileCopyrightText: 1999 Martin R. Jones <mjones@kde.org>
// SPDX-FileCopyrightText: 2003 Oswald Buddenhagen <ossi@kde.org>
// SPDX-FileCopyrightText: 2008 Chani Armitage <chanika@gmail.com>
// SPDX-FileCopyrightText: 2011, 2014, 2016 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Screen lock policy. Times are monotonic milliseconds. Acquisition already blocks
//! input and hides the desktop. Only frames submitted after that can finish it.
#![forbid(unsafe_code)]
mod shortcuts;
pub use shortcuts::*;
use std::collections::{BTreeMap, BTreeSet};

/// So long may the window take to appear, in milliseconds. A busy computer needs a while.
const PATIENCE: u64 = 30_000;
/// Each try after a failed one gets twice the time: a computer that swaps after hibernation is slow for minutes, and the text at the end is final.
fn patience(failures: u32) -> u64 { PATIENCE << failures.min(3) }

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Settings {
    pub minutes: f64,
    pub grace_seconds: i32,
    pub automatic: bool,
    pub lock: bool,
    pub password: bool,
    pub resume: bool,
    pub start: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Startup, Immediate, Delayed, Shortcut, Idle, Activity, Sleep, Wake, SolidSuspend,
    Connected, Disconnected, Unlock, Success, Failure, Window, Timer,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Plan {
    pub lock: bool,
    pub unlock: bool,
    pub terminate: bool,
    pub kill: bool,
    pub signal: bool,
    pub emergency: bool,
    pub launch: bool,
    pub ours: bool,
    pub immediate: bool,
    pub no_lock: bool,
    pub software: bool,
    pub grace: i32,
}

#[derive(Default, PartialEq)]
enum State {
    #[default]
    Unlocked,
    Acquiring,
    Locked,
}

#[derive(Default)]
pub struct Locker {
    settings: Settings,
    state: State,
    since: u64,
    generation: u64,
    /// Screens that may still show the desktop. None until we know which ones are on.
    pending: Option<BTreeSet<usize>>,
    dark: bool,
    grace: i32,
    grace_until: u64,
    connected: bool,
    sleeping: bool,
    release_at: Option<u64>,
    launched: u64,
    watchdog: Option<u64>,
    shown: bool,
    tell: bool,
    stopping: bool,
    ours: bool,
    early: u8,
    failures: u8,
    power: bool,
    next: u32,
    requests: BTreeMap<u32, String>,
    power_cookies: BTreeMap<u32, u32>,
}

impl Locker {
    pub fn new(seed: u32) -> Self { Self { next: seed, ..Self::default() } }

    pub fn configure(&mut self, settings: Settings) {
        self.settings = settings;
        self.grace = if settings.lock { settings.grace_seconds.max(0).saturating_mul(1000) } else { -1 };
    }

    pub fn idle(&self) -> i32 {
        if !self.settings.automatic || self.power || !self.requests.is_empty() { return 0; }
        ((self.settings.minutes * 60000.) as i32).max(0)
    }

    pub fn power(&mut self, inhibited: bool) { self.power = inhibited; }

    pub fn inhibit(&mut self, client: &str) -> u32 {
        while self.requests.contains_key(&self.next) { self.next = self.next.wrapping_add(1); }
        let cookie = self.next;
        self.next = cookie.wrapping_add(1);
        self.requests.insert(cookie, client.into());
        cookie
    }

    pub fn count(&self) -> usize { self.requests.len() }

    /// The bus can answer after the client has gone. In that case release
    /// the service's cookie at once. Zero is a valid cookie.
    pub fn power_reply(&mut self, cookie: u32, power_cookie: u32) -> bool {
        if !self.requests.contains_key(&cookie) { return false; }
        self.power_cookies.insert(cookie, power_cookie);
        true
    }

    pub fn take_power(&mut self, cookie: u32) -> Option<u32> { self.power_cookies.remove(&cookie) }

    pub fn release(&mut self, cookie: u32) -> bool { self.requests.remove(&cookie).is_some() }

    pub fn vanished(&mut self, client: &str) -> Vec<u32> {
        self.requests.extract_if(.., |_, owner| owner == client).map(|(cookie, _)| cookie).collect()
    }

    pub fn active(&self) -> bool { self.state != State::Unlocked }
    pub fn active_time(&self, now: u64) -> u32 {
        if self.active() { now.saturating_sub(self.since) as u32 } else { 0 }
    }

    pub fn acquiring(&self) -> u64 {
        if self.state == State::Acquiring { self.generation } else { 0 }
    }

    /// The screens that are on. Comes when the lock begins and whenever that changes.
    /// A screen that goes off has nothing to cover any more, and one that comes on starts with a new picture.
    pub fn outputs(&mut self, now: u64, on: &[usize]) {
        let dark = on.is_empty();
        // Without a screen the program may have no window, and that isn't its fault. It gets its time once there is one.
        if self.dark != dark && self.active() && !self.shown && !self.stopping && self.failures < 4 {
            self.watchdog = (!dark).then(|| now.saturating_add(patience(self.failures as u32)));
        }
        self.dark = dark;
        if self.state != State::Acquiring { return; }
        let before = self.pending.take();
        self.wait_for(on.iter().copied().filter(|o| before.as_ref().is_none_or(|b| b.contains(o))).collect());
    }

    pub fn presented(&mut self, generation: u64, output: usize) {
        if generation == 0 || self.acquiring() != generation { return; }
        if let Some(mut pending) = self.pending.take() {
            pending.remove(&output);
            self.wait_for(pending);
        }
    }

    fn wait_for(&mut self, pending: BTreeSet<usize>) {
        if !pending.is_empty() { self.pending = Some(pending); return; }
        self.state = State::Locked;
        self.release_at = None;
    }

    pub fn delay_sleep(&self) -> bool {
        self.connected && if self.sleeping { self.release_at.is_some() } else { self.settings.resume }
    }

    pub fn timer(&self, now: u64) -> i32 {
        self.watchdog.into_iter().chain(self.release_at).min()
            .map_or(-1, |end| end.saturating_sub(now).min(i32::MAX as u64) as i32)
    }

    fn launch(&mut self, now: u64, immediate: bool, installed: bool) -> Plan {
        self.ours = installed && self.early < 2;
        self.launched = now;
        self.shown = false;
        self.tell = false;
        self.watchdog = (!self.dark).then(|| now.saturating_add(patience(self.failures as u32)));
        Plan { launch: true, ours: self.ours, immediate, grace: self.grace.max(0),
            no_lock: self.grace == -1 || !self.settings.password, software: self.failures > 0, ..Plan::default() }
    }

    fn lock(&mut self, now: u64, immediate: bool, installed: bool) -> Plan {
        if self.active() {
            self.grace_until = 0;
            // An unlock already sent to the old child must never affect a new lock.
            if self.stopping {
                self.stopping = false;
                return Plan { kill: true, ..self.launch(now, true, installed) };
            }
            // The signal would end a program that is just starting. It gets it with its window.
            if !self.shown { self.tell |= immediate; }
            return Plan { signal: immediate && self.shown && self.failures < 4, ..Plan::default() };
        }
        self.state = State::Acquiring;
        self.generation = self.generation.wrapping_add(1).max(1);
        self.since = now;
        Plan { lock: true, ..self.launch(now, immediate, installed) }
    }

    fn unlock(&mut self) -> Plan {
        self.state = State::Unlocked;
        self.pending = None;
        self.stopping = false;
        self.watchdog = None;
        self.grace_until = 0;
        self.failures = 0;
        self.early = 0;
        Plan { unlock: true, ..Plan::default() }
    }

    fn failed(&mut self, now: u64, installed: bool) -> Plan {
        self.watchdog = None;
        self.failures += 1;
        if self.ours {
            // Never showing a window is as bad as ending in the first seconds.
            self.early = if !self.shown || now.saturating_sub(self.launched) < 5000 { self.early + 1 } else { 0 };
            // KDE's gets two tries before nobody can type a password any more.
            if self.early == 2 || self.failures == 4 { (self.early, self.failures) = (2, 2); }
        }
        if self.failures == 4 {
            Plan { emergency: true, ..Plan::default() }
        } else {
            self.launch(now, true, installed)
        }
    }

    pub fn event(&mut self, event: Event, now: u64, installed: bool) -> Plan {
        use Event::*;
        let none = Plan::default();
        match event {
            Connected => self.connected = true,
            Disconnected | Wake => {
                if matches!(event, Disconnected) { self.connected = false; }
                self.sleeping = false;
                self.release_at = None;
                // Four failures may have come in one moment without memory. Whoever opens the lid gets one more try.
                if matches!(event, Wake) && self.active() && self.failures >= 4 {
                    self.failures = 3;
                    return self.launch(now, true, installed);
                }
            }
            Sleep if self.settings.resume && !self.sleeping => {
                self.sleeping = true;
                let plan = self.lock(now, true, installed);
                if self.state == State::Acquiring { self.release_at = Some(now.saturating_add(3000)); }
                return plan;
            }
            SolidSuspend if !self.connected && self.settings.resume => return self.lock(now, true, installed),
            Startup if self.settings.start => return self.lock(now, true, installed),
            Shortcut => {
                if !self.settings.password {
                    self.grace = -1;
                    self.grace_until = u64::MAX;
                }
                return self.lock(now, self.settings.password, installed);
            }
            Idle if !self.active() && self.idle() > 0 => {
                self.grace_until = if self.grace < 0 { u64::MAX } else { now.saturating_add(self.grace as u64) };
                return self.lock(now, false, installed);
            }
            Immediate | Delayed => return self.lock(now, matches!(event, Immediate), installed),
            Activity if self.active() && !self.sleeping && (now < self.grace_until || !self.settings.password) => {
                return Plan { terminate: self.failures < 4, ..self.unlock() };
            }
            Unlock if self.active() && !self.sleeping && !self.stopping => {
                if self.failures == 4 { return self.unlock(); }
                self.stopping = true;
                self.watchdog = Some(now.saturating_add(2000));
                return Plan { terminate: true, ..none };
            }
            Success | Failure if self.active() && self.failures < 4 => {
                if !self.sleeping && (matches!(event, Success) || self.stopping) { return self.unlock(); }
                // The right password while the lid closes. It stays locked, but nothing crashed.
                if matches!(event, Success) { return self.launch(now, true, installed); }
                return self.failed(now, installed);
            }
            Window if self.active() && !self.stopping => {
                self.shown = true;
                self.watchdog = None;
                return Plan { signal: std::mem::take(&mut self.tell), ..none };
            }
            Timer => {
                if self.release_at.is_some_and(|t| now >= t) { self.release_at = None; }
                if self.watchdog.is_some_and(|t| now >= t) {
                    let plan = if self.stopping { self.unlock() } else { self.failed(now, installed) };
                    return Plan { kill: true, ..plan };
                }
            }
            _ => {}
        }
        none
    }
}

pub fn exited(code: i32, normal: bool) -> Event {
    if normal && code == 0 { Event::Success } else { Event::Failure }
}

#[cfg(test)]
mod tests;
