// SPDX-FileCopyrightText: 2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2015 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2023-2024 Jakob Petsovits <jpetso@petsovits.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decides what happens when the user goes away, closes the lid or runs out of power. It only knows what it's told, and
//! only says what to do.
use crate::battery::{Step, Supplies, Supply, Warnings};
use crate::compositor::{Screen, Turn};
use crate::holds::{self, Holds, What};
use crate::screens::{self, By, Screens};
use crate::settings::{Deed, Global, Profile, Sleep, Source};
use crate::steps::{Light, Press};
use std::collections::{BTreeMap, BTreeSet};
use std::mem::{replace, take};
use std::time::{Duration, Instant};

/// Of the brightness, while the user is away: dark enough to be noticed, bright enough to read.
const DIMMED: f64 = 0.3;
/// Nobody can type a password on a screen that goes off at once.
const LEAST_UNLOCKED: Duration = Duration::from_secs(30);
const LEAST_LOCKED: Duration = Duration::from_secs(10);
const LEAST_LOCKING: Duration = Duration::from_millis(100);
/// If a timer or the network wakes the computer, and not the user, it sleeps again after this.
const NOBODY: Duration = Duration::from_secs(30);
/// Docks let go of their screens for a moment.
const UNPLUGGED: Duration = Duration::from_secs(2);
/// Until every screen is found after waking up
const STILL_CLOSED: Duration = Duration::from_secs(10);
/// Every limit is below this.
const ANYTHING: i32 = 1000;

/// What waits for the user to be away
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Wait {
    Dim,
    ScreenOff,
    Sleep,
    Script,
    Nobody,
}

/// What happens a little later
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Later {
    Lock,
    Unplugged,
    StillClosed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Whether the computer was about to go to sleep
    PluggedIn { saved: bool },
    Unplugged,
    Full,
    AnotherBattery,
}

/// What others have to do, in this order
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Holds(holds::News),
    Screens(screens::News),
    /// The power comes from here now, or the settings are new.
    Profile(Source),
    Turn(Turn),
    Keyboard(i32),
    /// Which one the settings ask for, if any
    Performance(String),
    SetPerformance(String),
    Run(String),
    Sleep(Sleep, Why),
    Hibernate(Why),
    ShutDown,
    AskToLeave,
    Lock,
    /// Whether closing the lid does something now
    LidMatters(bool),
    /// Others may want to know as well.
    Lid(bool),
    Warn(Step),
    Tell(Notice),
}

/// Why the computer should sleep. By the time that it can, that may be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The user wants it.
    User,
    Lid,
    /// Nobody is there.
    Idle,
    Battery,
}

/// The keyboard's light
#[derive(Clone, Copy, Debug, Default)]
struct Keyboard {
    light: Light,
    /// Before it was off, for the key that toggles it
    before: i32,
    /// While the lid is open
    open: Option<i32>,
    /// Before the screens were dimmed, and before they were off
    undimmed: i32,
    screen_on: i32,
}

pub struct Mind {
    pub global: Global,
    /// What to do on the cord, on the battery and on a low battery
    pub profiles: BTreeMap<Source, Profile>,
    /// These count from the next time that the power comes from somewhere else. A tablet has other defaults, and folding
    /// the computer shouldn't change the brightness.
    pub next_profiles: Option<BTreeMap<Source, Profile>>,
    pub holds: Holds,
    pub screens: Screens,
    pub supplies: Supplies,
    pub plugged: bool,
    pub lid_closed: bool,
    /// How long the compositor takes to make the screens dark
    pub fade: Duration,
    /// For an activity that keeps the computer awake: its name, and why
    pub words: [String; 3],
    warnings: Warnings,
    source: Option<Source>,
    active: bool,
    waits: BTreeMap<Wait, Duration>,
    /// Those that have happened since the user went away
    happened: BTreeSet<Wait>,
    /// All of them start counting again.
    restart: bool,
    later: BTreeMap<Later, Instant>,
    keyboard: Option<Keyboard>,
    dimmed: bool,
    /// The lock has just come, and nobody has touched anything since.
    locking: bool,
    asleep: bool,
    performance: String,
    activity: [Option<u32>; 2],
    /// Nothing until the screens are known
    external: Option<bool>,
    /// Brightness of the built-in screen, if the profile has one
    brightness: Option<f64>,
}

impl Mind {
    pub fn new(global: Global, profiles: BTreeMap<Source, Profile>) -> Self {
        Self {
            holds: Holds::new(global.refused.clone()), global, profiles, next_profiles: None, screens: Screens::default(), supplies: Supplies::default(), plugged: true,
            lid_closed: false, fade: Duration::from_millis(250), words: Default::default(), warnings: Warnings::default(), source: None, active: true,
            waits: BTreeMap::new(), happened: BTreeSet::new(), restart: false, later: BTreeMap::new(), keyboard: None, dimmed: false, locking: false,
            asleep: false, performance: String::new(), activity: [None; 2], external: None, brightness: None,
        }
    }

    /// The user has changed the settings. `load` follows them.
    pub fn configure(&mut self, global: Global, profiles: BTreeMap<Source, Profile>) -> Vec<Do> {
        (self.global, self.next_profiles) = (global, Some(profiles));
        self.warn_less()
    }

    pub fn source(&self) -> Source { self.source.unwrap_or(Source::Cord) }

    fn profile(&self) -> Option<&Profile> { self.profiles.get(&self.source?) }

    /// How long the user may be away before something happens, and whether all of that starts again now.
    pub fn waits(&mut self) -> (BTreeSet<Duration>, bool) {
        let dims = !self.screens.all().is_empty();
        (self.waits.iter().filter(|(w, _)| dims || **w != Wait::Dim).map(|(_, t)| *t).collect(), take(&mut self.restart))
    }

    /// Whether anybody has to know when the user comes back
    pub fn wants_back(&self) -> bool { !self.happened.is_empty() }

    pub fn due(&self) -> Option<Instant> { self.later.values().copied().chain(self.warnings.until).chain(self.holds.due()).min() }

    pub fn tick(&mut self, now: Instant) -> Vec<Do> {
        let mut all = Vec::new();
        let news = self.holds.start(now);
        self.held(news, &mut all);
        for (later, _) in self.later.extract_if(.., |_, at| *at <= now).collect::<Vec<_>>() {
            match later {
                Later::Lock => all.push(Do::Lock),
                Later::Unplugged if self.lid_closed && self.lid_matters() => self.close(now, &mut all),
                Later::StillClosed if self.lid_closed && self.lid_matters() => {
                    // Something else than the user has woken it.
                    if matches!(self.lid_deed(), Deed::Sleep | Deed::Hibernate) {
                        self.close(now, &mut all);
                    }
                }
                Later::Unplugged | Later::StillClosed => {}
            }
        }
        if self.warnings.until.is_some_and(|at| at <= now) {
            all.extend(self.warnings.cancel().map(Do::Warn));
            if self.is_critical() {
                self.act(self.global.at_critical, None, Why::Battery, now, &mut all);
            }
        }
        all
    }

    // Programs that keep the computer awake

    /// Whoever wants it awake now wants the full time from now on.
    fn held(&mut self, news: Vec<holds::News>, all: &mut Vec<Do>) {
        self.restart |= news.iter().any(|n| matches!(n, holds::News::Added { .. } | holds::News::Removed { .. }));
        all.extend(news.into_iter().map(Do::Holds));
    }

    /// Nothing may happen to the computer while somebody else's session is in front.
    pub fn forbids(&self, what: What) -> What { if self.active { self.holds.forbids(what) } else { what } }

    pub fn release(&mut self, id: u32) -> Vec<Do> { self.change_holds(|h| h.release(id)) }

    pub fn change_holds(&mut self, change: impl FnOnce(&mut Holds) -> Vec<holds::News>) -> Vec<Do> {
        let (news, mut all) = (change(&mut self.holds), Vec::new());
        self.held(news, &mut all);
        all
    }

    /// Whether the activity that somebody has just changed to keeps the screens on and the computer awake. If the one
    /// before did that too, it simply goes on.
    pub fn activity(&mut self, wants: [bool; 2], now: Instant) -> Vec<Do> {
        let mut all = Vec::new();
        // Sleep first. Otherwise others hear in between that the computer still stays awake.
        for (i, what) in [(1, What::SLEEP), (0, What::SCREENS)] {
            match (wants[i], self.activity[i]) {
                (true, None) => self.activity[i] = Some(self.holds.add(what, &self.words[0], &self.words[1 + i], None, now)),
                (false, Some(id)) => {
                    self.activity[i] = None;
                    all.extend(self.release(id));
                }
                _ => {}
            }
        }
        all
    }

    // Where the power comes from

    /// Follow the settings for this kind of power. If they are the same as before, only when they are new (`again`).
    pub fn load(&mut self, again: bool, now: Instant) -> Vec<Do> {
        let mut all = Vec::new();
        let source = self.supplies.source(self.plugged, self.global.low);
        let before = self.source;
        if before == Some(source) && !again {
            return all;
        }
        let ends = |p: &Profile| Some(p.at_end.clone()).filter(|c| !c.is_empty());
        all.extend(self.profile().and_then(ends).map(Do::Run));
        (self.source, self.restart) = (Some(source), true);
        self.profiles = self.next_profiles.take().unwrap_or_else(|| take(&mut self.profiles));
        self.waits.retain(|w, _| *w == Wait::Nobody);
        let Some(profile) = self.profile().cloned() else { return all };
        // On the battery, nothing gets brighter by itself.
        let saves = before.is_some_and(|b| b < source);

        if let Some(percent) = profile.keyboard && let Some(keyboard) = &self.keyboard {
            let value = keyboard.light.at(f64::from(percent) / 100.);
            if !(saves && value > keyboard.light.now) {
                self.set_keyboard(value, &mut all);
            }
        }
        self.brightness = profile.screen.filter(|_| !self.supplies.0.is_empty());
        for (id, light) in self.built_in() {
            if let Some(value) = self.brightness.map(|b| light.at(b)) && !(saves && light.now < value) {
                all.extend(self.screens.set(&id, value, &by("profile_brightness"), false).map(Do::Screens));
            }
        }
        match profile.dim {
            None => self.undim(profile.keyboard.is_none(), &mut all),
            Some(time) => {
                if let (true, Some(percent), Some(keyboard)) = (self.dimmed, profile.keyboard, &mut self.keyboard) {
                    keyboard.undimmed = keyboard.light.at(f64::from(percent) / 100.);
                }
                self.waits.insert(Wait::Dim, time);
            }
        }
        self.wait_for_screen(false);
        if profile.idle != Deed::Nothing && !profile.idle_after.is_zero() {
            self.waits.insert(Wait::Sleep, profile.idle_after);
        }
        if let Some((_, time)) = &profile.when_idle {
            self.waits.insert(Wait::Script, *time);
        }
        if replace(&mut self.performance, profile.performance.clone()) != profile.performance {
            all.push(Do::Performance(profile.performance.clone()));
        }
        if !profile.performance.is_empty() {
            all.push(Do::SetPerformance(profile.performance));
        }
        if !profile.at_start.is_empty() {
            all.push(Do::Run(profile.at_start));
        }
        if !self.active {
            self.waits.clear();
        }
        all.push(Do::Profile(source));
        // Closing the lid first and then changing the settings is the same as the other way around.
        if self.lid_closed && again {
            self.lid(true, now, &mut all);
        }
        all
    }

    fn built_in(&self) -> Vec<(String, Light)> { self.screens.all().iter().filter(|d| d.built_in).map(|d| (d.id.clone(), d.light)).collect() }

    pub fn plug(&mut self, plugged: bool, now: Instant) -> Vec<Do> {
        self.plugged = plugged;
        // The user is there: cords don't plug themselves in.
        let mut all = self.back();
        all.extend(self.load(false, now));
        if plugged {
            let saved = self.warnings.until.is_some();
            all.extend(self.warnings.close_low().into_iter().chain(self.warnings.cancel()).map(Do::Warn));
            all.push(Do::Tell(Notice::PluggedIn { saved }));
        } else {
            all.push(Do::Tell(Notice::Unplugged));
            // It may be almost empty already.
            all.extend(self.check_battery(now));
        }
        all
    }

    fn is_critical(&self) -> bool { !self.plugged && self.supplies.is_down_to(self.global.critical) }

    /// Warnings show the new percentage, or go.
    fn warn_less(&mut self) -> Vec<Do> { self.supplies.charge().map(|c| self.warnings.update(c, &self.global)).unwrap_or_default().into_iter().map(Do::Warn).collect() }

    /// Everybody has to hear about a low battery at the start, after sleeping, and when they unlock the screen.
    pub fn check_battery(&mut self, now: Instant) -> Vec<Do> { self.check(ANYTHING, false, now).1 }

    fn check(&mut self, before: i32, even_plugged: bool, now: Instant) -> (bool, Vec<Do>) {
        let Some(charge) = self.supplies.charge() else { return (false, Vec::new()) };
        let (warned, steps) = self.warnings.check(charge, before, self.plugged, even_plugged, &self.global, now);
        (warned, steps.into_iter().map(Do::Warn).collect())
    }

    /// A battery has changed.
    pub fn supply(&mut self, id: &str, supply: Supply, now: Instant) -> Vec<Do> {
        let (before, was_full) = (self.supplies.charge(), self.supplies.full());
        let new = self.supplies.0.insert(id.into(), supply).is_none();
        let mut all = Vec::new();
        if new && self.warnings.until.is_some() && self.supplies.has_more_than(self.global.critical) {
            all.push(Do::Tell(Notice::AnotherBattery));
        }
        match before {
            // It may be plugged in and still run out.
            Some(before) if self.supplies.charge() < Some(before) => {
                let (warned, steps) = self.check(before, true, now);
                all.extend(steps);
                if warned {
                    all.extend(self.load(false, now));
                }
            }
            // The first one that says how full it is
            None if self.warnings.until.is_none() => {
                all.extend(self.check_battery(now));
                all.extend(self.load(false, now));
            }
            _ => all.extend(self.warn_less()),
        }
        if new {
            all.extend(self.load(false, now));
        } else if self.plugged && !was_full && self.supplies.full() {
            all.push(Do::Tell(Notice::Full));
        }
        all
    }

    /// Somebody has taken out a battery. The others may be almost empty.
    pub fn no_supply(&mut self, id: &str, now: Instant) -> Vec<Do> {
        let before = self.supplies.charge();
        // No computer runs on nothing: the last one comes back, or the cord comes.
        if self.supplies.0.remove(id).is_none() || !self.plugged && self.supplies.0.is_empty() {
            return Vec::new();
        }
        let (_, mut all) = self.check(before.unwrap_or(ANYTHING), false, now);
        all.extend(self.load(false, now));
        all
    }

    /// The user has closed a warning.
    pub fn closed(&mut self, critical: bool) { self.warnings.closed(critical); }

    /// The user has pressed a button on the warning.
    pub fn answered(&mut self, at_once: bool, now: Instant) -> Vec<Do> {
        // The countdown goes on if the computer should sleep now. If it can't, it tries again before the battery is empty.
        let gone = if at_once { self.warnings.close_critical() } else { self.warnings.cancel() };
        let mut all: Vec<_> = gone.map(Do::Warn).into_iter().collect();
        if at_once {
            self.act(self.global.at_critical, None, Why::User, now, &mut all);
        }
        all
    }

    // The user goes and comes back

    pub fn away(&mut self, time: Duration, now: Instant) -> Vec<Do> {
        let mut all = Vec::new();
        let screens_stay = self.holds.now().has(What::SCREENS);
        for wait in self.waits.iter().filter(|(_, t)| **t == time).map(|(w, _)| *w).collect::<Vec<_>>() {
            self.happened.insert(wait);
            match wait {
                Wait::Dim if !self.dimmed && !screens_stay => {
                    self.screens.dim(Some(DIMMED));
                    self.dimmed = true;
                    if let Some(keyboard) = &mut self.keyboard {
                        keyboard.undimmed = keyboard.light.now;
                    }
                    self.keyboard_off(&mut all);
                }
                Wait::ScreenOff if !screens_stay => {
                    if let Some(keyboard) = &mut self.keyboard && keyboard.light.now > 0 {
                        keyboard.screen_on = keyboard.light.now;
                    }
                    self.keyboard_off(&mut all);
                    all.push(Do::Turn(Turn::Off));
                }
                Wait::Sleep if self.forbids(What::SLEEP) == What::NOTHING => {
                    let deed = self.profile().map(|p| p.idle).unwrap_or_default();
                    // The screens have a time of their own.
                    if !matches!(deed, Deed::ScreenOff | Deed::ToggleScreen) {
                        self.act(deed, None, Why::Idle, now, &mut all);
                    }
                }
                Wait::Script => all.extend(self.profile().and_then(|p| Some(Do::Run(p.when_idle.clone()?.0)))),
                Wait::Nobody => self.act(Deed::Sleep, None, Why::Idle, now, &mut all),
                _ => {}
            }
        }
        all
    }

    pub fn back(&mut self) -> Vec<Do> {
        let mut all = Vec::new();
        let happened = take(&mut self.happened);
        if happened.contains(&Wait::ScreenOff) {
            if self.locking {
                self.wait_for_screen(false);
            }
            let before = self.keyboard.as_mut().map(|k| take(&mut k.screen_on)).unwrap_or_default();
            if before > 0 {
                self.set_keyboard(before, &mut all);
            }
        }
        if happened.contains(&Wait::Dim) {
            self.undim(true, &mut all);
        }
        if happened.contains(&Wait::Nobody) {
            self.waits.remove(&Wait::Nobody);
            self.keyboard_as_open(&mut all);
            self.wait_for_screen(false);
        }
        all
    }

    /// Many laptops forget the keyboard's light while they sleep.
    fn keyboard_as_open(&mut self, all: &mut Vec<Do>) {
        if let Some(value) = self.keyboard.and_then(|k| k.open).filter(|v| *v > 0 && !self.lid_closed) {
            self.set_keyboard(value, all);
        }
    }

    fn undim(&mut self, keyboard_too: bool, all: &mut Vec<Do>) {
        if !take(&mut self.dimmed) {
            return;
        }
        self.screens.dim(None);
        let before = self.keyboard.map(|k| k.undimmed).unwrap_or_default();
        if keyboard_too && before > 0 {
            self.set_keyboard(before, all);
        }
    }

    /// When the screens go off depends on whether they're locked, or just being locked.
    fn wait_for_screen(&mut self, locking: bool) {
        self.locking = locking;
        self.waits.remove(&Wait::ScreenOff);
        let Some((time, locked)) = self.profile().and_then(|p| Some((p.screen_off?.max(LEAST_UNLOCKED), p.screen_off_locked))) else { return };
        let locked = locked.unwrap_or(time);
        let time = match (locking, self.holds.locked()) {
            (true, _) => locked.max(LEAST_LOCKING),
            (_, true) => locked.max(LEAST_LOCKED),
            _ => time,
        };
        if self.active {
            self.waits.insert(Wait::ScreenOff, time);
        }
    }

    pub fn lock(&mut self, locked: bool, now: Instant) -> Vec<Do> {
        let mut all: Vec<_> = self.holds.lock(locked).map(Do::Holds).into_iter().collect();
        if self.asleep {
            // The time starts when it wakes up.
            self.waits.remove(&Wait::ScreenOff);
        } else {
            self.wait_for_screen(locked);
        }
        if !locked {
            all.extend(self.check_battery(now));
        }
        all
    }

    /// Somebody else may sit here now. Their session looks after the computer.
    pub fn activate(&mut self, active: bool, now: Instant) -> Vec<Do> {
        self.active = active;
        if active {
            return self.load(true, now);
        }
        self.waits.clear();
        Vec::new()
    }

    // Sleeping

    pub fn falls_asleep(&mut self) -> Vec<Do> {
        self.asleep = true;
        self.waits.remove(&Wait::ScreenOff);
        vec![Do::Turn(Turn::Off)]
    }

    /// `quiet` if a timer or the network has woken it: then it stays dark.
    pub fn wakes_up(&mut self, quiet: bool, now: Instant) -> Vec<Do> {
        self.asleep = false;
        let mut all = Vec::new();
        if quiet {
            // Otherwise the session in front does that.
            if self.active {
                self.waits.insert(Wait::Nobody, NOBODY);
                // So that the user can stop it by touching something.
                self.happened.insert(Wait::Nobody);
            }
        } else {
            self.keyboard_as_open(&mut all);
            all.push(Do::Turn(Turn::On));
            self.wait_for_screen(false);
            self.later.insert(Later::StillClosed, now + STILL_CLOSED);
        }
        all.extend(self.check_battery(now));
        all
    }

    /// Whether the computer should still sleep. Somebody may have opened the lid or touched something meanwhile.
    pub fn still(&self, why: Why) -> bool {
        match why {
            Why::User => true,
            Why::Lid => self.active && self.lid_closed && self.lid_matters(),
            Why::Idle => self.wants_back(),
            Why::Battery => self.is_critical(),
        }
    }

    /// The user wants it, or it's time.
    pub fn act(&mut self, deed: Deed, sleep: Option<Sleep>, why: Why, now: Instant, all: &mut Vec<Do>) {
        match deed {
            Deed::Nothing => {}
            Deed::Sleep if !self.asleep => all.push(Do::Sleep(sleep.or_else(|| Some(self.profile()?.sleep)).unwrap_or_default(), why)),
            Deed::Hibernate if !self.asleep => all.push(Do::Hibernate(why)),
            Deed::Sleep | Deed::Hibernate => {}
            Deed::ShutDown => all.push(Do::ShutDown),
            Deed::AskToLeave => all.push(Do::AskToLeave),
            Deed::Lock => all.push(Do::Lock),
            Deed::ScreenOff => self.turn(Turn::Off, now, all),
            Deed::ToggleScreen => self.turn(Turn::Toggle, now, all),
        }
    }

    pub fn turn(&mut self, turn: Turn, now: Instant, all: &mut Vec<Do>) {
        if matches!(turn, Turn::Off | Turn::Toggle) && self.profile().is_some_and(|p| p.lock_first) {
            self.later.insert(Later::Lock, now + self.fade);
        }
        all.push(Do::Turn(turn));
    }

    /// Short, or long
    pub fn power_button(&mut self, long: bool, now: Instant) -> Vec<Do> {
        let mut all = Vec::new();
        let deed = self.profile().map(|p| if long { p.power_button_long } else { p.power_button }).unwrap_or_default();
        self.act(deed, None, Why::User, now, &mut all);
        all
    }

    // The lid

    pub fn lid_deed(&self) -> Deed { self.profile().map(|p| p.lid).unwrap_or_default() }

    /// With a screen next to it, people close the laptop and go on working.
    pub fn lid_matters(&self) -> bool { self.profile().is_some_and(|p| p.lid_always) || !self.external.unwrap_or_default() }

    /// logind doesn't ask a session that nobody sees, so the one in front does something, or logind itself.
    fn close(&mut self, now: Instant, all: &mut Vec<Do>) {
        if self.active {
            self.act(self.lid_deed(), None, Why::Lid, now, all);
        }
    }

    fn lid(&mut self, closed: bool, now: Instant, all: &mut Vec<Do>) {
        self.lid_closed = closed;
        all.push(Do::Lid(closed));
        let open = self.keyboard.and_then(|k| k.open);
        if !closed {
            if let Some(value) = open.filter(|v| *v > 0) {
                self.set_keyboard(value, all);
            }
        } else {
            if open.is_some() {
                self.set_keyboard(0, all);
            }
            // Before the screens are known, the computer has only just started. `see` comes back to it.
            if self.external.is_some() && self.lid_matters() {
                self.close(now, all);
            }
        }
    }

    pub fn move_lid(&mut self, closed: bool, now: Instant) -> Vec<Do> {
        let mut all = Vec::new();
        self.lid(closed, now, &mut all);
        all
    }

    // Screens and the keyboard's light

    /// These are the screens now. `under_way` if a change of ours isn't done yet.
    pub fn see(&mut self, seen: &[&Screen], built_in: &str, under_way: bool, now: Instant) -> Vec<Do> {
        let news = self.screens.update(seen, built_in, under_way);
        let added: Vec<_> = news.iter().filter_map(|n| if let screens::News::Added(id) = n { Some(id.clone()) } else { None }).collect();
        let mut all: Vec<_> = news.into_iter().map(Do::Screens).collect();
        if let Some(part) = self.brightness {
            for (id, light) in self.built_in().into_iter().filter(|(id, _)| added.contains(id)) {
                all.extend(self.screens.set(&id, light.at(part), &by("profile_brightness"), false).map(Do::Screens));
            }
        }
        if self.screens.all().is_empty() {
            self.undim(true, &mut all);
        }
        let (before, known) = (self.lid_matters(), self.external.is_some());
        self.external = Some(seen.iter().any(|s| s.enabled && s.external()));
        if !known || before != self.lid_matters() {
            all.push(Do::LidMatters(self.lid_matters()));
            self.later.insert(Later::Unplugged, now + UNPLUGGED);
        }
        all
    }

    pub fn press_brightness(&mut self, press: Press) -> Vec<Do> { self.screens.press(press, &by("brightness_key"), true).into_iter().map(Do::Screens).collect() }

    pub fn keyboard(&self) -> Option<Light> { self.keyboard.map(|k| k.light) }

    /// The light has changed, or it's there for the first time.
    pub fn keyboard_is(&mut self, now: i32, max: i32) -> Vec<Do> {
        let (light, mut all, new) = (Light::keyboard(now, max), Vec::new(), self.keyboard.is_none());
        let keyboard = self.keyboard.get_or_insert_default();
        keyboard.light = light;
        if !self.lid_closed {
            keyboard.open = Some(now);
        }
        if new && let Some(percent) = self.profile().and_then(|p| p.keyboard) {
            self.set_keyboard(light.at(f64::from(percent) / 100.), &mut all);
        }
        all
    }

    /// How it's before anything has happened. How bright the keyboard was while the lid was open, nobody knows.
    pub fn begin(&mut self, plugged: bool, lid_closed: bool, supplies: BTreeMap<String, Supply>) {
        (self.plugged, self.lid_closed, self.supplies.0) = (plugged, lid_closed, supplies);
        if let Some(keyboard) = self.keyboard.as_mut().filter(|_| lid_closed) {
            keyboard.open = None;
        }
    }

    fn keyboard_off(&mut self, all: &mut Vec<Do>) {
        if self.keyboard.is_some_and(|k| k.light.now > 0) {
            self.set_keyboard(0, all);
        }
    }

    pub fn set_keyboard(&mut self, value: i32, all: &mut Vec<Do>) {
        let Some(keyboard) = &mut self.keyboard else { return };
        let value = value.clamp(0, keyboard.light.max);
        keyboard.before = if value > 0 { value } else { keyboard.light.now };
        keyboard.light.now = value;
        all.push(Do::Keyboard(value));
    }

    /// Up, down, or off and on again. `now` is how bright it is: some keyboards have already done it by themselves.
    pub fn press_keyboard(&mut self, press: Option<Press>, now: i32) -> Vec<Do> {
        let mut all = Vec::new();
        let Some(keyboard) = &mut self.keyboard else { return all };
        if keyboard.light.now != now {
            keyboard.light.now = now;
            return all;
        }
        let value = match press {
            Some(press) => keyboard.light.after(press),
            None if now > 0 => 0,
            None if keyboard.before > 0 => keyboard.before,
            None => keyboard.light.max,
        };
        self.set_keyboard(value, &mut all);
        all
    }
}

/// This program itself changes the brightness.
fn by(why: &str) -> By { ("(internal)".into(), why.into()) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::COUNTDOWN;
    use crate::compositor::FULL;
    use crate::settings::Computer;
    use saphirre_kde::config::Config;

    const S: Duration = Duration::from_secs(1);
    const LAPTOP: Computer = Computer { tablet: false, virtual_machine: false, sleeps: true, hibernates: false };

    fn screen(name: &str, brightness: u32) -> Screen { Screen { name: name.into(), enabled: true, adjustable: true, brightness, dimming: FULL, ..Screen::default() } }

    /// With the settings that everybody has at first, or with these in the file.
    fn mind_with(file: &str, now: Instant) -> Mind {
        let folder = std::env::temp_dir().join(format!("power-{:?}", std::thread::current().id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("powerdevilrc"), file).unwrap();
        let config = Config::at("powerdevilrc", folder.clone(), Vec::new(), false);
        std::fs::remove_dir_all(folder).unwrap();
        let profiles = [Source::Cord, Source::Battery, Source::LowBattery].map(|s| (s, Profile::read(&config, s, LAPTOP)));
        let mut mind = Mind::new(Global::read(&config, LAPTOP), profiles.into());
        mind.keyboard_is(2, 3);
        assert_eq!(mind.see(&[&screen("eDP-1", 8000)], "", false, now).last(), Some(&Do::LidMatters(true)));
        mind.supply("BAT0", Supply { percent: 80, full: false }, now);
        assert!(mind.load(true, now).contains(&Do::Profile(Source::Cord)));
        mind.tick(now + UNPLUGGED);
        mind
    }

    fn mind(now: Instant) -> Mind { mind_with("", now) }

    fn waits(mind: &mut Mind) -> Vec<u64> { mind.waits().0.into_iter().map(|t| t.as_secs()).collect() }

    /// A weak cord doesn't stop the battery from running out. But then the computer doesn't have to sleep.
    #[test]
    fn the_last_minute() {
        let now = Instant::now();
        let runs_out = |plugged| {
            let mut mind = mind_with("[BatteryManagement]\nBatteryCriticalAction=1\n", now);
            mind.plug(plugged, now);
            let warned = mind.supply("BAT0", Supply { percent: 4, full: false }, now);
            assert!(warned.iter().any(|d| matches!(d, Do::Warn(Step::ShowCritical { .. }))), "{warned:?}");
            assert_eq!(mind.tick(now + COUNTDOWN - S), []);
            mind.tick(now + COUNTDOWN)
        };
        assert!(runs_out(false).contains(&Do::Sleep(Sleep::Memory, Why::Battery)));

        let mut mind = mind_with("[BatteryManagement]\nBatteryCriticalAction=1\n", now);
        mind.plug(false, now);
        mind.supply("BAT0", Supply { percent: 4, full: false }, now);
        assert_eq!(mind.answered(true, now), [Do::Warn(Step::CloseCritical), Do::Sleep(Sleep::Memory, Why::User)]);
        assert_eq!(mind.tick(now + COUNTDOWN), [Do::Sleep(Sleep::Memory, Why::Battery)], "it didn't work the first time");
        mind.supply("BAT0", Supply { percent: 50, full: false }, now);
        mind.supply("BAT0", Supply { percent: 4, full: false }, now);
        assert_eq!((mind.answered(false, now), mind.tick(now + COUNTDOWN)), (vec![Do::Warn(Step::CloseCritical)], vec![]), "the user doesn't want it");

        let plugged = runs_out(true);
        assert!(plugged.contains(&Do::Warn(Step::CloseCritical)) && !plugged.iter().any(|d| matches!(d, Do::Sleep(..))), "{plugged:?}");
    }

    #[test]
    fn activities_without_a_gap() {
        let now = Instant::now();
        let mut mind = mind(now);
        mind.activity([true, true], now);
        mind.tick(now + 5 * S);
        assert!(mind.holds.now().has(What::SCREENS) && mind.holds.now().has(What::SLEEP));
        // To another one that only keeps the computer awake, and then somebody pulls out the cord and closes the lid.
        mind.activity([false, true], now + 60 * S);
        assert!(!mind.holds.now().has(What::SCREENS) && mind.holds.now().has(What::SLEEP));
        mind.plug(false, now + 61 * S);
        assert!(mind.holds.now().has(What::SLEEP));
        mind.activity([false; 2], now + 90 * S);
        assert!(!mind.holds.now().has(What::SLEEP));
    }

    #[test]
    fn goes_away_and_comes_back() {
        let now = Instant::now();
        let mut mind = mind(now);
        assert_eq!(waits(&mut mind), [300, 600, 900]);
        assert_eq!(mind.away(300 * S, now), [Do::Keyboard(0)]);
        assert_eq!(mind.screens.wrong(&[&screen("eDP-1", 8000)]), [("eDP-1".to_owned(), 8000, 3000)]);
        assert_eq!(mind.away(600 * S, now), [Do::Turn(Turn::Off)]);
        assert!(mind.wants_back());
        assert_eq!(mind.back(), [Do::Keyboard(2)]);
        assert_eq!((mind.screens.wrong(&[&screen("eDP-1", 8000)]), mind.wants_back(), mind.back()), (vec![], false, vec![]));
        assert_eq!(mind.away(900 * S, now), [Do::Sleep(Sleep::Memory, Why::Idle)]);
    }

    #[test]
    fn a_film() {
        let now = Instant::now();
        let mut mind = mind(now);
        let film = mind.holds.add(What::SCREENS, "Player", "Film", None, now);
        assert_eq!((mind.waits(), mind.due()), ((BTreeSet::from([300 * S, 600 * S, 900 * S]), true), Some(now + 5 * S)));
        assert_eq!(mind.tick(now + 5 * S).len(), 3);
        assert!(mind.waits().1, "everything starts to count again");
        for time in [300, 600, 900] {
            assert_eq!(mind.away(time * S, now), []);
        }
        // Behind the lock nobody sees it, but it has to go on.
        assert_eq!(mind.lock(true, now), [Do::Holds(holds::News::Now(What::SLEEP))]);
        assert_eq!((mind.away(60 * S, now).last(), mind.away(900 * S, now)), (Some(&Do::Turn(Turn::Off)), vec![]));
        assert_eq!(mind.release(film).len(), 3);
        assert_eq!(mind.away(900 * S, now), [Do::Sleep(Sleep::Memory, Why::Idle)]);
    }

    #[test]
    fn locked() {
        let now = Instant::now();
        let mut mind = mind_with("[AC][Display]\nTurnOffDisplayIdleTimeoutWhenLockedSec=0\nLockBeforeTurnOffDisplay=true\n", now);
        mind.lock(true, now);
        assert_eq!(mind.waits().0.first(), Some(&LEAST_LOCKING));
        mind.away(LEAST_LOCKING, now);
        mind.back();
        assert_eq!(waits(&mut mind), [10, 300, 900], "time to type the password");
        mind.lock(false, now);
        assert_eq!(waits(&mut mind), [300, 600, 900]);
        let mut all = Vec::new();
        mind.act(Deed::ScreenOff, None, Why::User, now, &mut all);
        assert_eq!((all, mind.tick(now + mind.fade)), (vec![Do::Turn(Turn::Off)], vec![Do::Lock]));
    }

    #[test]
    fn the_lid() {
        let now = Instant::now();
        let mut mind = mind(now);
        assert_eq!(mind.move_lid(true, now), [Do::Lid(true), Do::Keyboard(0), Do::Sleep(Sleep::Memory, Why::Lid)]);
        assert_eq!(mind.falls_asleep(), [Do::Turn(Turn::Off)]);
        assert_eq!(mind.move_lid(false, now), [Do::Lid(false), Do::Keyboard(2)]);
        assert_eq!(mind.wakes_up(false, now), [Do::Keyboard(2), Do::Turn(Turn::On)]);
        assert_eq!(mind.tick(now + STILL_CLOSED), []);
        // Something wakes it in the bag.
        mind.move_lid(true, now);
        mind.falls_asleep();
        mind.wakes_up(false, now);
        assert_eq!((mind.tick(now + 9 * S), mind.tick(now + STILL_CLOSED)), (vec![], vec![Do::Sleep(Sleep::Memory, Why::Lid)]));
    }

    #[test]
    fn a_dock() {
        let now = Instant::now();
        let mut mind = mind(now);
        let (inside, outside) = (screen("eDP-1", 8000), screen("DP-3", 8000));
        assert_eq!(mind.see(&[&inside, &outside], "", false, now).last(), Some(&Do::LidMatters(false)));
        assert_eq!(mind.move_lid(true, now), [Do::Lid(true), Do::Keyboard(0)]);
        mind.tick(now + UNPLUGGED);
        // It lets go for a moment only.
        mind.see(&[&inside], "", false, now);
        mind.see(&[&inside, &outside], "", false, now + S);
        assert_eq!(mind.tick(now + 9 * S), []);
        mind.see(&[&inside], "", false, now + 10 * S);
        assert_eq!(mind.tick(now + 12 * S), [Do::Sleep(Sleep::Memory, Why::Lid)]);
    }

    #[test]
    fn closed_from_the_start() {
        let now = Instant::now();
        let mut mind = Mind::new(mind(now).global, mind(now).profiles);
        mind.move_lid(true, now);
        assert_eq!(mind.load(true, now), [Do::Profile(Source::Cord), Do::Lid(true)], "maybe there is another screen");
        mind.see(&[&screen("eDP-1", 1)], "", false, now);
        assert_eq!(mind.tick(now + UNPLUGGED), [Do::Sleep(Sleep::Memory, Why::Lid)]);
    }

    #[test]
    fn runs_empty() {
        let now = Instant::now();
        let mut mind = mind(now);
        assert_eq!(mind.plug(false, now), [Do::Profile(Source::Battery), Do::Tell(Notice::Unplugged)]);
        assert_eq!(waits(&mut mind), [120, 300, 600]);
        let supply = |percent| Supply { percent, full: false };
        assert_eq!(mind.supply("BAT0", supply(11), now), []);
        let all = mind.supply("BAT0", supply(10), now);
        assert_eq!(all[0], Do::Warn(Step::ShowLow { percent: 10, plugged: false }));
        // Darker, but nothing gets brighter to save power.
        assert!(matches!(&all[1], Do::Screens(screens::News::Changed { light, .. }) if light.now == 3000), "{all:?}");
        assert_eq!((all.last(), mind.source()), (Some(&Do::Profile(Source::LowBattery)), Source::LowBattery));
        mind.supply("BAT0", supply(5), now);
        assert_eq!(mind.tick(now + 59 * S), []);
        assert_eq!(mind.tick(now + 60 * S), [Do::Warn(Step::CloseCritical), Do::Sleep(Sleep::Memory, Why::Battery)]);
        // It warns again when it wakes up, and then somebody finds the cord.
        assert!(mind.wakes_up(false, now).contains(&Do::Warn(Step::ShowCritical { percent: 5, then: Deed::Sleep })));
        assert_eq!(mind.plug(true, now).last(), Some(&Do::Tell(Notice::PluggedIn { saved: true })));
        assert_eq!(mind.tick(now + 60 * S).iter().filter(|d| matches!(d, Do::Sleep(..))).count(), 0);
    }

    /// A second battery comes and goes. Whatever is left of the first one counts again then.
    #[test]
    fn two_batteries() {
        let now = Instant::now();
        let mut mind = mind(now);
        let supply = |percent| Supply { percent, full: false };
        mind.supply("BAT0", supply(4), now);
        mind.plug(true, now);
        assert_eq!(mind.supply("BAT1", supply(80), now), []);
        assert_eq!(mind.plug(false, now), [Do::Profile(Source::Battery), Do::Tell(Notice::Unplugged)]);
        let critical = Do::Warn(Step::ShowCritical { percent: 4, then: Deed::Sleep });
        let all = mind.no_supply("BAT1", now);
        assert!(all.contains(&critical) && all.contains(&Do::Profile(Source::LowBattery)), "{all:?}");
        let all = mind.supply("BAT1", supply(80), now);
        assert_eq!((all.first(), all.last()), (Some(&Do::Tell(Notice::AnotherBattery)), Some(&Do::Profile(Source::Battery))), "{all:?}");
        assert!(all.contains(&Do::Warn(Step::CloseCritical)) && mind.tick(now + COUNTDOWN).is_empty());
        // The cord is in: nobody has to hurry. Without it, everybody has to.
        mind.plug(true, now);
        assert_eq!(mind.no_supply("BAT1", now), []);
        assert_eq!(mind.plug(false, now).last(), Some(&critical));
        assert_eq!(mind.no_supply("BAT1", now), [], "it's gone already");
    }

    /// While UPower looks for batteries, and on computers that don't tell
    #[test]
    fn nobody_knows_how_much_is_left() {
        let now = Instant::now();
        let mut mind = mind(now);
        let supply = |percent| Supply { percent, full: false };
        mind.plug(false, now);
        assert_eq!(mind.no_supply("BAT0", now), [], "no computer runs on nothing");
        assert_eq!((mind.source(), mind.check_battery(now)), (Source::Battery, vec![]));
        assert_eq!(mind.supply("BAT0", supply(-1), now), []);
        assert_eq!((mind.check_battery(now), mind.due()), (vec![], None));
        let all = mind.supply("BAT0", supply(4), now);
        assert!(all.contains(&Do::Warn(Step::ShowCritical { percent: 4, then: Deed::Sleep })) && all.contains(&Do::Profile(Source::LowBattery)), "{all:?}");
        // It's gone for a moment, in the last minute.
        mind.no_supply("BAT0", now);
        assert!(!mind.still(Why::Battery));
        assert_eq!(mind.supply("BAT0", supply(4), now + S), []);
        assert_eq!(mind.tick(now + COUNTDOWN), [Do::Warn(Step::CloseCritical), Do::Sleep(Sleep::Memory, Why::Battery)]);
    }

    #[test]
    fn sleeps_only_if_it_still_should() {
        let now = Instant::now();
        let mut mind = mind(now);
        mind.move_lid(true, now);
        assert!(mind.still(Why::Lid) && mind.still(Why::User) && !mind.still(Why::Battery) && !mind.still(Why::Idle));
        mind.see(&[&screen("eDP-1", 8000), &screen("DP-3", 8000)], "", false, now);
        assert!(!mind.still(Why::Lid), "somebody has put it into its dock");
        mind.see(&[&screen("eDP-1", 8000)], "", false, now);
        assert!(mind.still(Why::Lid));
        mind.move_lid(false, now);
        assert!(!mind.still(Why::Lid));
        mind.away(900 * S, now);
        assert!(mind.still(Why::Idle));
        mind.back();
        assert!(!mind.still(Why::Idle));
        mind.plug(false, now);
        mind.supply("BAT0", Supply { percent: 3, full: false }, now);
        assert!(mind.still(Why::Battery));
        mind.plug(true, now);
        assert!(!mind.still(Why::Battery));
    }

    #[test]
    fn woken_by_the_network() {
        let now = Instant::now();
        let mut mind = mind(now);
        mind.falls_asleep();
        assert_eq!(mind.wakes_up(true, now), [], "the screens and the keyboard stay dark");
        assert!(mind.wants_back());
        assert_eq!(mind.away(30 * S, now), [Do::Sleep(Sleep::Memory, Why::Idle)]);
        mind.falls_asleep();
        mind.wakes_up(true, now);
        assert_eq!(mind.back(), [Do::Keyboard(2)]);
        assert_eq!(waits(&mut mind), [300, 600, 900], "the user is there");
    }

    #[test]
    fn somebody_elses_session() {
        let now = Instant::now();
        let mut mind = mind(now);
        mind.activate(false, now);
        assert!(waits(&mut mind).is_empty());
        mind.lock(true, now);
        mind.plug(false, now);
        assert!(waits(&mut mind).is_empty());
        // Whoever is in front looks after the lid.
        assert_eq!(mind.move_lid(true, now), [Do::Lid(true), Do::Keyboard(0)]);
        mind.falls_asleep();
        mind.wakes_up(false, now);
        assert_eq!(mind.tick(now + STILL_CLOSED), []);
        mind.falls_asleep();
        mind.wakes_up(true, now);
        assert_eq!((waits(&mut mind), mind.wants_back()), (vec![], false));
        assert!(mind.activate(true, now).contains(&Do::Sleep(Sleep::Memory, Why::Lid)), "the lid is still closed");
        mind.move_lid(false, now);
        assert_eq!(waits(&mut mind), [60, 120, 600]);
    }

    #[test]
    fn what_the_user_chose() {
        let now = Instant::now();
        let file = "[AC][Keyboard]\nUseProfileSpecificKeyboardBrightness=true\nKeyboardBrightness=100\n[AC][Performance]\nPowerProfile=performance\n\
            [AC][RunScript]\nProfileLoadCommand=begin\nProfileUnloadCommand=end\nIdleTimeoutCommand=idle\nRunScriptIdleTimeoutSec=7\n\
            [AC][SuspendAndShutdown]\nAutoSuspendAction=0\nPowerButtonAction=32\n[Battery][Keyboard]\nUseProfileSpecificKeyboardBrightness=true\nKeyboardBrightness=50\n";
        let mut mind = mind_with(file, now);
        assert_eq!((waits(&mut mind), mind.keyboard().unwrap().now), (vec![7, 300, 600], 3));
        assert_eq!((mind.away(7 * S, now), mind.power_button(false, now)), (vec![Do::Run("idle".into())], vec![Do::Lock]));
        let all = mind.plug(false, now);
        assert_eq!(all, [Do::Run("end".into()), Do::Keyboard(2), Do::Performance(String::new()), Do::Profile(Source::Battery), Do::Tell(Notice::Unplugged)]);
        let begin = [Do::Keyboard(3), Do::Performance("performance".into()), Do::SetPerformance("performance".into()), Do::Run("begin".into())];
        assert_eq!(mind.plug(true, now)[..4], begin);
    }

    #[test]
    fn keys_of_the_keyboard() {
        let mut mind = mind(Instant::now());
        assert_eq!(mind.press_keyboard(Some(Press::Up), 2), [Do::Keyboard(3)]);
        assert_eq!(mind.press_keyboard(None, 3), [Do::Keyboard(0)]);
        assert_eq!(mind.press_keyboard(None, 0), [Do::Keyboard(3)]);
        assert_eq!(mind.press_keyboard(Some(Press::Down), 1), [], "the keyboard did it itself");
        assert_eq!(mind.press_keyboard(Some(Press::Down), 1), [Do::Keyboard(0)]);
    }
}
