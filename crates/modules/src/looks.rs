// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One look by day and another one by night, if the user wants that in System Settings.
use anyhow::{Context, Result};
use futures_lite::{StreamExt, future};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use saphirre_kde::clock::Clock;
use saphirre_kde::config::Config;
use saphirre_kde::daylight::{Kind, Schedule, Subscription, Times};
use saphirre_kde::idle;
use saphirre_kde::service;
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::time::Duration;
use zbus::message::Type;
use zbus::{Connection, MatchRule, Message};

const GROUP: &str = "KDE";
const ON: &str = "AutomaticLookAndFeel";
const LIGHT: &str = "DefaultLightLookAndFeel";
const DARK: &str = "DefaultDarkLookAndFeel";
const BREEZE: &str = "org.kde.breeze.desktop";
/// What KDE's program remembers, in its own words.
const STATE: [&str; 3] = ["lookandfeelautoswitcherstaterc", "DarkLightCycle", "SerializedSchedule"];
/// How long a new look may take.
const LIMIT: Duration = Duration::from_secs(60);
/// So close to the change it has happened. In milliseconds
const CLOSE: i64 = 5000;

struct Settings {
    on: bool,
    /// Only while the user doesn't look, after this time.
    idle: Option<Duration>,
    light: String,
    dark: String,
    now: String,
}

impl Settings {
    fn read() -> Self {
        let config = Config::open("kdeglobals");
        let look = |key, other: &str| config.get(GROUP, key, other.to_owned());
        let idle = Duration::from_secs(config.get(GROUP, "AutomaticLookAndFeelIdleInterval", 5i32).max(0).unsigned_abs().into());
        Self {
            on: config.get(GROUP, ON, false),
            idle: config.get(GROUP, "AutomaticLookAndFeelOnIdle", true).then_some(idle),
            light: look(LIGHT, BREEZE),
            dark: look(DARK, "org.kde.breezedark.desktop"),
            now: look("LookAndFeelPackage", BREEZE),
        }
    }
}

/// Whether it's day, and until when. Dawn and dusk change it in their middle.
fn plan(schedule: &Schedule, now: i64, zone: &TimeZone) -> Option<(bool, i64)> {
    let last = schedule.previous(now, zone)?;
    let is_morning = last.kind == Kind::Morning;
    if last.middle() - now > CLOSE {
        return Some((!is_morning, last.middle()));
    }
    Some((is_morning, schedule.next(now, zone)?.middle()))
}

/// Without that, a look that the user chooses would end the switching.
async fn apply(look: &str) {
    let mut tool = Command::new("plasma-apply-lookandfeel");
    tool.args(["--keep-auto", &format!("--apply={look}")]).stdin(Stdio::null()).stdout(Stdio::null());
    match service::wait(tool, LIMIT).await {
        Ok(end) if end.success() => {}
        Ok(end) => eprintln!("the look {look} doesn't work: {end}"),
        Err(e) => eprintln!("the look {look} doesn't work: {e}"),
    }
}

enum Event {
    Settings,
    Schedule(Schedule),
    /// Whether somebody set the clock, or the computer has slept
    Time(bool),
    Idle,
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Now,
    /// As soon as the settings allow it
    Soon,
    Done,
}

/// Until the user wants something else.
async fn switch(bus: &Connection, news: &mut service::Signals) -> Result<()> {
    let clock = Clock::new()?;
    let mut service = Subscription::new(bus).await?;
    // Until the service answers, the last one is the best guess.
    let mut schedule = Config::state(STATE[0]).text(STATE[1], STATE[2]).and_then(|t| Schedule::read(&t)).unwrap_or_else(|| Times::default().schedule(Timestamp::now(), &TimeZone::system()));
    let mut change = Change::Now;
    loop {
        let settings = Settings::read();
        if !settings.on {
            service.end().await;
            return Ok(());
        }
        let now = Timestamp::now().as_millisecond();
        let plan = plan(&schedule, now, &TimeZone::system());
        if let Some((is_day, _)) = plan {
            let look = if is_day { &settings.light } else { &settings.dark };
            if *look == settings.now {
                change = Change::Done;
            } else if change == Change::Now || change == Change::Soon && settings.idle.is_none() {
                apply(look).await;
                change = Change::Done;
            }
        }
        let time = async {
            match plan {
                Some((_, end)) => Ok(Event::Time(clock.sleep(Duration::from_millis((end - now).max(0).unsigned_abs().next_multiple_of(1000))).await?)),
                None => future::pending().await,
            }
        };
        let idle = async {
            let Some(idle) = settings.idle.filter(|_| change == Change::Soon) else { return future::pending().await };
            if let Err(e) = idle::wait(idle).await {
                eprintln!("nobody knows whether the user is there: {e:#}");
            }
            Ok(Event::Idle)
        };
        let asked = async { changed(news).await.map(|()| Event::Settings) };
        let told = async { service.next().await.map(Event::Schedule) };
        match future::or(future::or(asked, time), future::or(told, idle)).await? {
            Event::Settings | Event::Time(true) | Event::Idle => change = Change::Now,
            Event::Time(false) => change = Change::Soon,
            Event::Schedule(new) if new == schedule => {}
            Event::Schedule(new) => {
                schedule = new;
                let mut state = Config::state(STATE[0]);
                state.set(STATE[1], STATE[2], &schedule.text());
                state.saved().await.unwrap_or_else(|e| eprintln!("can't remember when it gets dark: {e:#}"));
                change = Change::Soon;
            }
        }
    }
}

/// Wait until something about us is different in the settings.
async fn changed(news: &mut service::Signals) -> Result<()> {
    let is_ours = |message: &Message| {
        let body = message.body();
        let all: HashMap<String, Vec<Vec<u8>>> = body.deserialize().unwrap_or_default();
        all.get(GROUP).is_some_and(|keys| keys.iter().any(|k| [ON, LIGHT, DARK].iter().any(|ours| ours.as_bytes() == k)))
    };
    while !is_ours(&news.next().await.context("no bus")??) {}
    Ok(())
}

pub async fn run(bus: Connection) -> Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).path(Config::open("kdeglobals").bus_path())?.interface("org.kde.kconfig.notify")?.member("ConfigChanged")?.build();
    let mut news = service::listen(&bus, rule).await?;
    loop {
        if Settings::read().on {
            switch(&bus, &mut news).await?;
        } else {
            changed(&mut news).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_and_night() {
        let zone = TimeZone::UTC;
        let day = 86_400_000;
        let schedule = Times::default().schedule(Timestamp::from_millisecond(20_000 * day).unwrap(), &zone);
        let look = |minutes: i64, seconds: i64| {
            let time = 20_000 * day + minutes * 60_000 + seconds * 1000;
            let (is_day, end) = plan(&schedule, time, &zone).unwrap();
            (is_day, (end - 20_000 * day) / 60_000)
        };
        let (morning, evening, next) = (6 * 60 + 15, 18 * 60 + 15, 30 * 60 + 15);
        assert_eq!([look(0, 0), look(6 * 60 + 5, 0), look(morning, -6)], [(false, morning); 3]);
        assert_eq!([look(morning, -5), look(morning, 0), look(12 * 60, 0), look(evening, -6)], [(true, evening); 4]);
        assert_eq!([look(evening, -5), look(20 * 60, 0)], [(false, next); 2]);
        assert_eq!(plan(&Schedule::default(), 0, &zone), None);
    }
}
