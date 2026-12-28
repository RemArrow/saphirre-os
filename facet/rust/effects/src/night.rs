// SPDX-FileCopyrightText: 2017 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2024 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Night Light: how warm the screen is, and when that changes. Temperatures in kelvin, times in milliseconds.
const STEP: i32 = 50;
const DAY: i32 = 6500;
const NIGHT: i32 = 4500;
const PREVIEW: i32 = 15000;

fn limit(kelvin: i64) -> i32 { kelvin.clamp(1000, i64::from(DAY)) as i32 }

fn step(current: i32, target: i32) -> i32 {
    target.clamp(current.saturating_sub(STEP), current.saturating_add(STEP))
}

/// A difference of one step can be a coincident slow update.
fn quick(current: i32, target: i32, preview: bool) -> i32 {
    let difference = current.abs_diff(target);
    if difference <= STEP as u32 { return 0; }
    let duration = if preview { 250 } else { 2000 };
    (duration / (difference as i32 / STEP)).max(1)
}

/// Zero applies the target immediately. A negative interval leaves the timer off. The last step can be a smaller one, and it
/// has to be there in time as well.
fn slow(current: i32, target: i32, remaining: i64) -> i32 {
    if current == target { return -1; }
    if remaining <= 0 { return 0; }
    (remaining / i64::from(current.abs_diff(target).div_ceil(STEP as u32))).clamp(1, i64::from(i32::MAX)) as i32
}

/// A change from day to night or back takes from here to there.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: i64,
    pub end: i64,
    /// Otherwise there is none.
    pub valid: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Change {
    pub span: Span,
    pub morning: bool,
    /// For the schedule, that is already so a minute earlier.
    pub started: bool,
}

/// The time, and the changes before and after it. Without a schedule, there are none.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Sky {
    pub now: i64,
    pub previous: Change,
    pub next: Change,
}

impl Sky {
    fn daylight(&self) -> bool {
        let (previous, next) = (&self.previous, &self.next);
        (previous.started || next.started) && (!previous.started || previous.morning) && (!next.started || next.morning)
    }
}

/// What the settings say, with whatever numbers are in the file.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Wishes {
    pub enabled: bool,
    pub mode: i32,
    pub day: i32,
    pub night: i32,
}

/// What others can ask.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    pub enabled: bool,
    pub running: bool,
    /// Somebody wants a pause.
    pub inhibited: bool,
    /// The night's temperature all day long.
    pub constant: bool,
    pub daylight: bool,
    pub current: i32,
    pub target: i32,
    pub previous: Span,
    pub next: Span,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// At the start, with a new screen, after sleep and when this session is back: every screen needs its colour.
    Begin,
    /// Another session has the screens.
    Leave,
    /// The clock was set, or there is a new schedule.
    Refresh,
    Toggle,
    Inhibit,
    Release,
    EndPreview,
    NextDue,
    SlowDue,
    QuickDue,
}

/// `facts` are as they were at this point.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub deed: Deed,
    pub facts: Facts,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    /// The screens get the current temperature, whether it's new or not.
    Apply,
    /// The next change isn't in the future.
    Wrong,
    // The others say what is new.
    Enabled,
    Running,
    Inhibited,
    Mode,
    Daylight,
    Current,
    Target,
    Previous,
    Next,
}

#[derive(Clone, Copy)]
enum Timer {
    /// Once, when the next change begins.
    Next,
    /// For each step of a change that takes its time.
    Slow,
    /// For each step after something was switched.
    Quick,
    /// Once, when a preview is over.
    Preview,
}

/// What becomes of a timer, if it isn't its new time.
pub const KEEP: i32 = -2;
pub const STOP: i32 = -1;

pub struct Night {
    pub facts: Facts,
    day: i32,
    night: i32,
    /// How many want a pause, and whether the shortcut is one of them.
    pauses: i32,
    toggled: bool,
    /// Where the quick steps lead.
    quick: Option<i32>,
    slow: bool,
    preview: bool,
    /// What follows from the last event, in order, and then the timers.
    pub steps: Vec<Step>,
    pub timers: [i32; 4],
}

impl Default for Night {
    fn default() -> Self {
        let facts = Facts {
            enabled: false,
            running: false,
            inhibited: false,
            constant: false,
            daylight: true,
            current: DAY,
            target: DAY,
            previous: Span::default(),
            next: Span::default(),
        };
        Night { facts, day: DAY, night: NIGHT, pauses: 0, toggled: false, quick: None, slow: false, preview: false, steps: Vec::new(), timers: [KEEP; 4] }
    }
}

impl Night {
    pub fn event(&mut self, event: Event, sky: &Sky) {
        self.clear();
        match event {
            Event::Begin => self.begin(sky),
            Event::Leave => self.cancel(),
            Event::Refresh => self.refresh(sky),
            Event::Toggle => {
                self.toggled = !self.toggled;
                if self.toggled { self.inhibit(sky) } else { self.release(sky) }
            }
            Event::Inhibit => self.inhibit(sky),
            Event::Release => self.release(sky),
            Event::EndPreview if self.preview => {
                self.preview = false;
                self.order(Timer::Preview, STOP);
                self.look(sky);
                self.quickly(self.wanted(sky.now), false, sky);
            }
            Event::NextDue => self.slowly(sky),
            Event::SlowDue if self.slow => {
                let target = self.facts.target;
                if self.walk(target) {
                    self.slow = false;
                    self.order(Timer::Slow, STOP);
                }
            }
            Event::QuickDue => if let Some(target) = self.quick && self.walk(target) {
                self.quick = None;
                self.order(Timer::Quick, STOP);
                self.slowly(sky);
            },
            Event::EndPreview | Event::SlowDue => {}
        }
    }

    /// [`Event::Refresh`] has to follow, with the schedule that belongs to these settings.
    pub fn settings(&mut self, wishes: Wishes) {
        self.clear();
        self.cancel();
        if self.facts.enabled != wishes.enabled {
            self.facts.enabled = wishes.enabled;
            self.note(Deed::Enabled);
        }
        // Anything else than 0 counts as the usual mode, which has the number 1.
        let constant = wishes.mode == 0;
        if self.facts.constant != constant {
            self.facts.constant = constant;
            self.note(Deed::Mode);
        }
        (self.day, self.night) = (limit(wishes.day.into()), limit(wishes.night.into()));
    }

    pub fn preview(&mut self, kelvin: u32, sky: &Sky) {
        self.clear();
        // Only a second preview in a row is quicker than everything else.
        let again = std::mem::replace(&mut self.preview, true);
        self.quickly(limit(kelvin.into()), again, sky);
        self.order(Timer::Preview, PREVIEW);
    }

    fn clear(&mut self) {
        self.steps.clear();
        self.timers = [KEEP; 4];
    }

    fn note(&mut self, deed: Deed) { self.steps.push(Step { deed, facts: self.facts }); }

    fn order(&mut self, timer: Timer, time: i32) { self.timers[timer as usize] = time; }

    fn begin(&mut self, sky: &Sky) {
        self.cancel();
        self.look(sky);
        if self.facts.enabled && !self.facts.inhibited {
            self.run(true);
            self.apply(self.wanted(sky.now));
        }
        self.refresh(sky);
    }

    fn refresh(&mut self, sky: &Sky) {
        self.cancel();
        self.run(self.facts.enabled && !self.facts.inhibited);
        // Also when it's switched off, because then it goes back to the day's temperature.
        self.look(sky);
        self.quickly(self.wanted(sky.now), self.preview, sky);
    }

    fn inhibit(&mut self, sky: &Sky) {
        self.pauses = self.pauses.wrapping_add(1);
        self.facts.inhibited = self.pauses != 0;
        if self.pauses == 1 {
            self.refresh(sky);
            self.note(Deed::Inhibited);
        }
    }

    fn release(&mut self, sky: &Sky) {
        self.pauses = self.pauses.wrapping_sub(1);
        self.facts.inhibited = self.pauses != 0;
        if self.pauses == 0 {
            self.refresh(sky);
            self.note(Deed::Inhibited);
        }
    }

    /// A preview goes on.
    fn cancel(&mut self) {
        (self.quick, self.slow) = (None, false);
        for timer in [Timer::Next, Timer::Slow, Timer::Quick] { self.order(timer, STOP); }
    }

    fn run(&mut self, running: bool) {
        if self.facts.running != running {
            self.facts.running = running;
            self.note(Deed::Running);
        }
    }

    fn apply(&mut self, temperature: i32) {
        let new = self.facts.current != temperature;
        self.facts.current = temperature;
        self.note(Deed::Apply);
        if new { self.note(Deed::Current); }
    }

    /// One step. Says whether it was the last one.
    fn walk(&mut self, target: i32) -> bool {
        self.apply(step(self.facts.current, target));
        self.facts.current == target
    }

    /// Finds out whether it's day, and between which changes we are.
    fn look(&mut self, sky: &Sky) {
        let (daylight, previous, next) = if !self.facts.enabled {
            (true, Span::default(), Span::default())
        } else if self.facts.constant {
            (false, Span::default(), Span::default())
        } else if !sky.previous.span.valid || !sky.next.span.valid {
            // Nobody knows when it gets dark, so nothing changes.
            (true, Span::default(), Span::default())
        } else {
            (sky.daylight(), sky.previous.span, sky.next.span)
        };
        if self.facts.daylight != daylight {
            self.facts.daylight = daylight;
            self.note(Deed::Daylight);
        }
        let before = (self.facts.previous, self.facts.next);
        (self.facts.previous, self.facts.next) = (previous, next);
        if before.0 != previous { self.note(Deed::Previous); }
        if before.1 != next { self.note(Deed::Next); }

        let target = if !self.facts.constant && daylight { self.day } else { self.night };
        if self.facts.target != target {
            self.facts.target = target;
            self.note(Deed::Target);
        }
    }

    /// The temperature for this moment.
    fn wanted(&self, now: i64) -> i32 {
        if !self.facts.running { return DAY; }
        if self.facts.constant { return self.night; }
        let (from, to) = if self.facts.daylight { (self.night, self.day) } else { (self.day, self.night) };
        let Span { start, end, valid } = self.facts.previous;
        // In this order, because a change can take no time at all.
        if !valid || now >= end { return to; }
        if now <= start { return from; }
        let part = now.saturating_sub(start) as f64 / end.saturating_sub(start) as f64;
        (f64::from(from) + part * (f64::from(to) - f64::from(from))) as i32
    }

    /// Goes there within two seconds, or at once if it's too close to see that. Wherever it was going before doesn't count any
    /// more, also if it hasn't left yet: somebody can end a preview before its first step.
    fn quickly(&mut self, target: i32, hurry: bool, sky: &Sky) {
        let interval = quick(self.facts.current, target, hurry);
        self.cancel();
        if interval == 0 {
            if self.facts.current != target { self.apply(target); }
            return self.slowly(sky);
        }
        self.quick = Some(target);
        self.order(Timer::Quick, interval);
    }

    /// Goes with the change that is under way, and waits for the next one.
    fn slowly(&mut self, sky: &Sky) {
        self.order(Timer::Next, STOP);
        if !self.facts.running || self.quick.is_some() || self.preview || self.facts.constant { return; }
        self.look(sky);
        let next = self.facts.next;
        // Longer than an int can say isn't possible with changes on every day.
        let wait = if next.valid { next.start.saturating_sub(sky.now) as i32 } else { 0 };
        if wait <= 0 { return self.note(Deed::Wrong); }
        self.order(Timer::Next, wait);

        self.slow = false;
        self.order(Timer::Slow, STOP);
        match slow(self.facts.current, self.facts.target, self.facts.previous.end.saturating_sub(sky.now)) {
            0 => self.apply(self.facts.target),
            interval if interval > 0 => {
                self.slow = true;
                self.order(Timer::Slow, interval);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3_600_000;

    /// Half an hour for a change, at 7 in the morning and at 19 in the evening.
    fn sky(now: i64) -> Sky {
        let day = now.div_euclid(24 * HOUR) * 24 * HOUR;
        let change = |start: i64, morning: bool| Change { span: Span { start, end: start + HOUR / 2, valid: true }, morning, started: now >= start };
        let all = [change(day - 5 * HOUR, false), change(day + 7 * HOUR, true), change(day + 19 * HOUR, false), change(day + 31 * HOUR, true)];
        let next = all.iter().position(|change| !change.started).unwrap();
        Sky { now, previous: all[next - 1], next: all[next] }
    }

    fn on(now: i64) -> Night {
        let mut night = Night::default();
        night.settings(Wishes { enabled: true, mode: 1, day: 6000, night: 3000 });
        night.event(Event::Begin, &sky(now));
        night
    }

    fn deeds(night: &Night) -> Vec<Deed> { night.steps.iter().map(|step| step.deed).collect() }

    #[test]
    fn timers() {
        assert_eq!(limit(i64::from(u32::MAX)), DAY);
        assert_eq!(limit(-1), 1000);
        assert_eq!(quick(3100, 3150, false), 0);
        assert_eq!(quick(3100, 3251, true), 83);
        assert_eq!(quick(1000, 6500, true), 2);
        assert_eq!(slow(6500, 4500, 1), 1);
        assert_eq!(slow(4500, 4500, 0), -1);
        // All steps are done before the time is over, and not much earlier.
        for (difference, steps) in [(1, 1), (20, 1), (50, 1), (51, 2), (120, 3), (1999, 40), (2000, 40)] {
            let all = i64::from(slow(4500, 4500 + difference, HOUR / 2)) * steps;
            assert!((HOUR / 2 - steps..=HOUR / 2).contains(&all), "{difference}: {all}");
        }
        assert_eq!(step(4501, 4500), 4500);
        assert_eq!(step(4501, 6500), 4551);
    }

    #[test]
    fn starts_in_the_middle_of_the_night() {
        let night = on(2 * HOUR);
        assert_eq!((night.facts.current, night.facts.target, night.facts.daylight), (3000, 3000, false));
        assert_eq!(night.timers, [5 * HOUR as i32, STOP, STOP, KEEP]);
        assert_eq!(deeds(&night), [Deed::Daylight, Deed::Previous, Deed::Next, Deed::Target, Deed::Running, Deed::Apply, Deed::Current]);
        // What is told first doesn't know yet what comes later.
        assert!(!night.steps[0].facts.previous.valid && !night.steps[0].facts.running);
    }

    #[test]
    fn a_whole_evening() {
        let mut night = on(18 * HOUR);
        assert_eq!((night.facts.current, night.timers[0]), (6000, HOUR as i32));
        let mut now = 19 * HOUR;
        night.event(Event::NextDue, &sky(now));
        // Half an hour for 60 steps
        assert_eq!(night.timers, [12 * HOUR as i32, 30_000, KEEP, KEEP]);
        for step in 1..=60 {
            now += 30_000;
            night.event(Event::SlowDue, &sky(now));
            assert_eq!(night.facts.current, 6000 - step * 50);
        }
        assert_eq!(night.timers, [KEEP, STOP, KEEP, KEEP]);
        night.event(Event::SlowDue, &sky(now));
        assert!(night.steps.is_empty());
    }

    #[test]
    fn begins_halfway() {
        let night = on(7 * HOUR + HOUR / 4);
        assert_eq!((night.facts.current, night.facts.target), (4500, 6000));
        assert_eq!(night.timers[1], 30_000);
    }

    #[test]
    fn a_pause_goes_there_quickly() {
        let mut night = on(2 * HOUR);
        night.event(Event::Toggle, &sky(2 * HOUR));
        assert_eq!(night.timers, [STOP, STOP, 28, KEEP]);
        assert_eq!(deeds(&night), [Deed::Running, Deed::Inhibited]);
        // A second one changes nothing, and it takes both to end it.
        night.event(Event::Inhibit, &sky(2 * HOUR));
        assert_eq!((night.steps.len(), night.timers), (0, [KEEP; 4]));
        for _ in 0..70 { night.event(Event::QuickDue, &sky(2 * HOUR)); }
        assert_eq!((night.facts.current, night.facts.target), (DAY, 3000));
        night.event(Event::Toggle, &sky(2 * HOUR));
        assert!(night.facts.inhibited);
        night.event(Event::Release, &sky(2 * HOUR));
        assert!(!night.facts.inhibited && night.facts.running && night.quick == Some(3000));
    }

    #[test]
    fn previews() {
        let now = sky(12 * HOUR);
        let mut night = on(12 * HOUR);
        night.preview(1, &now);
        assert_eq!((night.quick, night.timers), (Some(1000), [STOP, STOP, 20, PREVIEW]));
        for _ in 0..100 { night.event(Event::QuickDue, &now); }
        assert_eq!((night.facts.current, night.timers), (1000, [STOP, KEEP, STOP, KEEP]));
        night.preview(u32::MAX, &now);
        assert_eq!(night.timers[2], 2);
        night.event(Event::EndPreview, &now);
        assert_eq!((night.quick, night.timers[3]), (Some(6000), STOP));
        night.event(Event::EndPreview, &now);
        assert_eq!(night.timers, [KEEP; 4]);
    }

    #[test]
    fn a_preview_that_ends_at_once_leaves_nothing() {
        let now = Sky::default();
        for enabled in [true, false] {
            let mut night = Night::default();
            night.settings(Wishes { enabled, mode: 0, day: 6500, night: 4500 });
            night.event(Event::Begin, &now);
            let before = night.facts.current;
            night.preview(2000, &now);
            night.event(Event::EndPreview, &now);
            assert_eq!(night.timers, [STOP; 4]);
            for _ in 0..100 { night.event(Event::QuickDue, &now); }
            assert_eq!(night.facts.current, before);
        }
    }

    #[test]
    fn small_changes_count() {
        let now = Sky::default();
        let wishes = |enabled, night| Wishes { enabled, mode: 0, day: 6500, night };
        let mut night = Night::default();
        night.settings(wishes(true, 6460));
        night.event(Event::Begin, &now);
        night.settings(wishes(true, 6470));
        night.event(Event::Refresh, &now);
        assert_eq!((night.facts.current, night.timers), (6470, [STOP, STOP, STOP, KEEP]));
        night.preview(6450, &now);
        assert_eq!((night.facts.current, night.timers), (6450, [STOP, STOP, STOP, PREVIEW]));
        night.event(Event::EndPreview, &now);
        assert_eq!(night.facts.current, 6470);
        // What is off is off.
        night.settings(wishes(false, 6470));
        night.event(Event::Refresh, &now);
        assert_eq!(night.facts.current, DAY);

        // Nothing goes on while somebody looks at another temperature, and then it has to be there in time.
        let halfway = 19 * HOUR + HOUR / 4;
        let mut night = on(halfway);
        assert_eq!((night.facts.current, night.timers[1]), (4500, 30_000));
        night.preview(4520, &sky(halfway));
        assert_eq!((night.facts.current, night.timers), (4520, [STOP, STOP, STOP, PREVIEW]));
        night.event(Event::EndPreview, &sky(halfway));
        assert_eq!((night.facts.current, night.timers[1], night.timers[2]), (4500, 30_000, STOP));
    }

    #[test]
    fn another_session_stops_the_steps() {
        let mut night = on(2 * HOUR);
        night.event(Event::Toggle, &sky(2 * HOUR));
        night.event(Event::Leave, &sky(2 * HOUR));
        night.event(Event::QuickDue, &sky(2 * HOUR));
        assert_eq!(night.facts.current, 3000);
        night.event(Event::Begin, &sky(2 * HOUR));
        // The pause is still on, and the colour goes back in steps.
        assert_eq!(night.timers, [STOP, STOP, 28, KEEP]);
    }

    #[test]
    fn modes() {
        let mut night = on(12 * HOUR);
        night.settings(Wishes { enabled: true, mode: 0, day: 9000, night: -5 });
        assert_eq!(deeds(&night), [Deed::Mode]);
        night.event(Event::Refresh, &Sky { now: 12 * HOUR, ..Sky::default() });
        assert_eq!((night.facts.target, night.facts.daylight, night.facts.next.valid, night.timers[2]), (1000, false, false, 20));
        // A number that nobody knows is the usual mode.
        night.settings(Wishes { enabled: false, mode: 77, day: 9000, night: -5 });
        assert_eq!(deeds(&night), [Deed::Enabled, Deed::Mode]);
        night.event(Event::Refresh, &Sky::default());
        assert_eq!((night.facts.target, night.facts.daylight, night.facts.running), (DAY, true, false));
    }

    #[test]
    fn no_schedule_means_day() {
        let mut night = Night::default();
        night.settings(Wishes { enabled: true, mode: 1, day: 6000, night: 3000 });
        night.event(Event::Begin, &Sky::default());
        assert_eq!((night.facts.current, night.facts.daylight), (6000, true));
        assert_eq!((night.steps.last().unwrap().deed, night.timers[0]), (Deed::Wrong, STOP));
    }

    #[test]
    fn no_time_for_a_change() {
        let mut now = sky(19 * HOUR);
        now.previous.span.end = now.previous.span.start;
        let mut night = on(12 * HOUR);
        night.event(Event::Begin, &now);
        assert_eq!(night.facts.current, 3000);
    }

    #[test]
    fn odd_times() {
        for start in [i64::MIN, -1, 0, i64::MAX] {
            for end in [i64::MIN, 0, i64::MAX] {
                let change = Change { span: Span { start, end, valid: true }, morning: true, started: true };
                for now in [i64::MIN, 0, i64::MAX] {
                    let mut night = on(12 * HOUR);
                    night.event(Event::Begin, &Sky { now, previous: change, next: change });
                    night.event(Event::Refresh, &Sky { now, previous: change, next: change });
                }
            }
        }
    }
}
