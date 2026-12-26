// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When day and night begin, as the service org.kde.NightTime tells it.
use crate::base64;
use crate::service::{self, Place};
use anyhow::{Context, Result, bail};
use async_io::Timer;
use futures_lite::{StreamExt, future};
use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan, Zoned};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use zbus::message::Type;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule};

const PLACE: Place = ["org.kde.NightTime", "/org/kde/NightTime/Manager", "org.kde.NightTime.Manager"];
/// Yesterday and this many days
pub const DAYS: i64 = 7;

/// Milliseconds since 1970
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cycle {
    pub noon: i64,
    pub morning: (i64, i64),
    pub evening: (i64, i64),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schedule(pub Vec<Cycle>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Times {
    pub morning: Time,
    pub evening: Time,
    /// Seconds
    pub transition: u32,
}

impl Default for Times {
    fn default() -> Self { Self { morning: Time::constant(6, 0, 0, 0), evening: Time::constant(18, 0, 0, 0), transition: 1800 } }
}

impl Times {
    /// The same times every day
    pub fn schedule(self, now: Timestamp, zone: &TimeZone) -> Schedule {
        let seconds = |t: Time| i64::from(t.hour()) * 3600 + i64::from(t.minute()) * 60 + i64::from(t.second());
        // The evening may be after midnight.
        let midnight = if self.morning < self.evening { 0 } else { 86400 };
        let half = (midnight + seconds(self.evening) - seconds(self.morning)) / 2;
        let noon = self.morning.wrapping_add(SignedDuration::from_secs(half));
        let today = now.to_zoned(zone.clone()).date();
        Schedule((-1..DAYS).filter_map(|day| {
            let noon = zone.to_zoned(today.checked_add(day.days()).ok()?.to_datetime(noon)).ok()?.timestamp().as_millisecond();
            let from = |start: i64| (start, start + i64::from(self.transition) * 1000);
            Some(Cycle { noon, morning: from(noon - half * 1000), evening: from(noon + half * 1000) })
        }).collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Morning,
    Evening,
}

/// Between day and night, in milliseconds since 1970
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub kind: Kind,
    pub start: i64,
    pub end: i64,
}

const TOLERANCE: i64 = 60;
/// So close to the change it has happened. In milliseconds
const CLOSE: i64 = 5000;
const HALF_A_DAY: i64 = 12 * 3600 * 1000;
/// What KDE's programs write into their settings begins with this.
const VERSION: i32 = 1;

impl Transition {
    fn new(kind: Kind, (start, end): (i64, i64)) -> Self { Self { kind, start, end } }

    fn is_coming(&self, now: i64) -> bool { (self.start - now) / 1000 > TOLERANCE }

    pub fn middle(&self) -> i64 { self.start + (self.end - self.start) / 2 }

    fn days_later(self, days: i64, zone: &TimeZone) -> Self {
        let later = |time| Some(at(time, zone)?.checked_add(days.days()).ok()?.timestamp().as_millisecond());
        let far = |time| later(time).unwrap_or(time + days * 2 * HALF_A_DAY);
        Self { start: far(self.start), end: far(self.end), ..self }
    }
}

fn at(time: i64, zone: &TimeZone) -> Option<Zoned> { Some(Timestamp::from_millisecond(time).ok()?.to_zoned(zone.clone())) }

impl Cycle {
    fn both(&self) -> [Transition; 2] { [Transition::new(Kind::Morning, self.morning), Transition::new(Kind::Evening, self.evening)] }

    fn next(&self, now: i64) -> Option<Transition> { self.both().into_iter().find(|t| t.is_coming(now)) }

    fn previous(&self, now: i64) -> Option<Transition> { self.both().into_iter().rev().find(|t| !t.is_coming(now)) }

    /// The same times on the day of `now`
    fn on(&self, now: i64, zone: &TimeZone) -> Option<Self> {
        let noon = at(now, zone)?.date().to_datetime(at(self.noon, zone)?.time());
        let noon = zone.to_zoned(noon).ok()?.timestamp().as_millisecond();
        let moved = |(start, end): (i64, i64)| (noon + start - self.noon, noon + end - self.noon);
        Some(Self { noon, morning: moved(self.morning), evening: moved(self.evening) })
    }
}

impl Schedule {
    /// The day around `now`, and whether it's really that one
    fn nearest(&self, now: i64) -> Option<(usize, bool)> {
        let (index, far) = self.0.iter().map(|c| (c.noon - now).abs()).enumerate().min_by_key(|(_, far)| *far)?;
        Some((index, far <= HALF_A_DAY))
    }

    /// The one that `now` is in, or the last one before it. Nothing if nobody knows any times.
    pub fn previous(&self, now: i64, zone: &TimeZone) -> Option<Transition> {
        let (index, is_near) = self.nearest(now)?;
        let known = || self.0[index].previous(now).or_else(|| self.0[index.checked_sub(1)?].previous(now));
        is_near.then(known).flatten().or_else(|| {
            let day = self.0[index].on(now, zone)?;
            Some(day.previous(now).unwrap_or_else(|| day.both()[1].days_later(-1, zone)))
        })
    }

    /// Whether a theme for the day fits, and until when. Dawn and dusk change it in their middle.
    pub fn is_day(&self, now: i64, zone: &TimeZone) -> Option<(bool, i64)> {
        let last = self.previous(now, zone)?;
        let is_morning = last.kind == Kind::Morning;
        if last.middle() - now > CLOSE {
            return Some((!is_morning, last.middle()));
        }
        Some((is_morning, self.next(now, zone)?.middle()))
    }

    pub fn next(&self, now: i64, zone: &TimeZone) -> Option<Transition> {
        let (index, is_near) = self.nearest(now)?;
        let known = || self.0[index].next(now).or_else(|| self.0.get(index + 1)?.next(now));
        is_near.then(known).flatten().or_else(|| {
            let day = self.0[index].on(now, zone)?;
            Some(day.next(now).unwrap_or_else(|| day.both()[0].days_later(1, zone)))
        })
    }

    /// As KDE's programs keep it in their settings
    pub fn text(&self) -> String {
        if self.0.is_empty() {
            return String::new();
        }
        let mut all = [VERSION.to_be_bytes(), (self.0.len() as i32).to_be_bytes()].concat();
        for cycle in &self.0 {
            all.extend(cycle.noon.to_be_bytes());
            for t in cycle.both() {
                all.extend((t.kind as i32).to_be_bytes());
                all.extend(t.start.to_be_bytes());
                all.extend(t.end.to_be_bytes());
            }
        }
        base64::encode(&all)
    }

    pub fn read(text: &str) -> Option<Self> {
        let all = base64::decode(text);
        let mut rest = &*all;
        let number = |rest: &mut &[u8]| Some(i32::from_be_bytes(*rest.split_off(..4)?.first_chunk()?));
        // KDE's programs never write a zero.
        let time = |rest: &mut &[u8]| Some(i64::from_be_bytes(*rest.split_off(..8)?.first_chunk()?)).filter(|t| *t != 0);
        if number(&mut rest)? != VERSION {
            return None;
        }
        let count = number(&mut rest)?;
        let transition = |rest: &mut &[u8]| {
            number(rest).filter(|kind| [0, 1].contains(kind))?;
            Some((time(rest)?, time(rest)?))
        };
        let cycle = |rest: &mut &[u8]| Some(Cycle { noon: time(rest)?, morning: transition(rest)?, evening: transition(rest)? });
        (0..count).map(|_| cycle(&mut rest)).collect::<Option<_>>().map(Self)
    }

    /// For the bus
    pub fn value(&self) -> Value<'static> {
        let cycles: Vec<_> = self.0.iter().map(|c| (c.noon, c.morning.0, c.morning.1, c.evening.0, c.evening.1)).collect();
        // There is no other kind so far.
        Value::from((DYNAMIC, Value::from(cycles)))
    }

    fn from_bus(answer: &HashMap<String, OwnedValue>) -> Result<Self> {
        let Value::Structure(parts) = &**answer.get("Schedule").context("no schedule")? else { bail!("an odd schedule") };
        let [Value::Str(kind), Value::Value(data)] = parts.fields() else { bail!("an odd schedule") };
        if kind != DYNAMIC {
            return Ok(Self::default());
        }
        let all: Vec<(i64, i64, i64, i64, i64)> = data.try_clone()?.try_into()?;
        Ok(Self(all.into_iter().map(|c| Cycle { noon: c.0, morning: (c.1, c.2), evening: (c.3, c.4) }).collect()))
    }
}

const DYNAMIC: &str = "dynamic";
/// If it ends by itself, something is wrong with it.
const PAUSE: Duration = Duration::from_secs(5);

/// The service only runs while somebody wants to know.
pub struct Subscription {
    bus: Connection,
    news: service::Signals,
    owners: service::Owners,
    cookie: Option<u32>,
    /// When to ask for the next one
    ask: Option<Instant>,
}

impl Subscription {
    pub async fn new(bus: &Connection) -> Result<Self> {
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(PLACE[0])?.path(PLACE[1])?.interface(PLACE[2])?.member("Refreshed")?.build();
        let news = service::listen(bus, rule).await?;
        let owners = service::owners(bus, &[(0, PLACE[0])]).await?;
        Ok(Self { bus: bus.clone(), news, owners, cookie: None, ask: Some(Instant::now()) })
    }

    /// The first one, and then whenever it may be different. If the service can't start, this waits until somebody else
    /// starts it. Nothing gets lost if the caller stops waiting in between.
    pub async fn next(&mut self) -> Result<Schedule> {
        loop {
            if let Some(time) = self.ask {
                Timer::at(time).await;
                let answer = self.subscribe().await;
                self.ask = None;
                match answer {
                    Ok(schedule) => return Ok(schedule),
                    Err(e) => eprintln!("nobody knows when it gets dark: {e:#}"),
                }
            }
            let Self { news, owners, .. } = self;
            let refreshed = async { Ok(Some(news.next().await.context("no bus")??)) };
            let owner = async { owners.next().await.context("no bus").map(|_| None) };
            match future::or(refreshed, owner).await? {
                Some(signal) if self.cookie.is_some() => return Schedule::from_bus(&signal.body().deserialize()?),
                Some(_) => {}
                // It has started, or it's gone. Asking it starts it again.
                None => self.ask = Some(Instant::now() + if self.cookie.take().is_some() { PAUSE } else { Duration::ZERO }),
            }
        }
    }

    async fn subscribe(&mut self) -> Result<Schedule> {
        let reply = service::ask(&self.bus, PLACE, "Subscribe", &HashMap::<&str, Value<'_>>::new()).await?;
        let mut answer: HashMap<String, OwnedValue> = reply.body().deserialize()?;
        self.cookie = Some(answer.remove("Cookie").context("no cookie")?.try_into()?);
        // Its start isn't news any more.
        while let Some(Some(_)) = future::poll_once(self.owners.next()).await {}
        Schedule::from_bus(&answer)
    }

    /// Nobody here wants to know any more.
    pub async fn end(self) {
        if let Some(cookie) = self.cookie {
            _ = service::tell(&self.bus, PLACE, "Unsubscribe", &cookie).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3_600_000;

    fn when(text: &str, zone: &TimeZone) -> Timestamp { text.parse::<jiff::civil::DateTime>().unwrap().to_zoned(zone.clone()).unwrap().timestamp() }

    fn clock(ms: i64, zone: &TimeZone) -> String { Timestamp::from_millisecond(ms).unwrap().to_zoned(zone.clone()).strftime("%d %H:%M").to_string() }

    #[test]
    fn by_the_clock() {
        let zone = TimeZone::get("Europe/Berlin").unwrap();
        let days = Times::default().schedule(when("2026-12-24T20:00", &zone), &zone).0;
        assert_eq!(days.len(), 8);
        let show = |c: &Cycle| [c.morning.0, c.morning.1, c.noon, c.evening.0, c.evening.1].map(|t| clock(t, &zone)).join(", ");
        assert_eq!(show(&days[0]), "23 06:00, 23 06:30, 23 12:00, 23 18:00, 23 18:30");
        assert_eq!(show(&days[7]), "30 06:00, 30 06:30, 30 12:00, 30 18:00, 30 18:30");
    }

    #[test]
    fn evening_after_midnight() {
        let zone = TimeZone::UTC;
        let times = Times { morning: Time::constant(10, 0, 0, 0), evening: Time::constant(2, 0, 0, 0), transition: 0 };
        let day = times.schedule(when("2026-06-10T12:00", &zone), &zone).0[1];
        assert_eq!([day.morning.0, day.noon, day.evening.0].map(|t| clock(t, &zone)), ["10 10:00", "10 18:00", "11 02:00"]);
    }

    #[test]
    fn the_day_that_the_clocks_change() {
        let zone = TimeZone::get("Europe/Berlin").unwrap();
        // The sun doesn't care, and at noon the clock is right again.
        let days = Times::default().schedule(when("2026-03-28T12:00", &zone), &zone).0;
        assert_eq!(days[2].noon - days[1].noon, 23 * 3_600_000);
        assert_eq!(clock(days[2].morning.0, &zone), "29 06:00");
    }

    #[test]
    fn there_and_back() {
        let schedule = Times::default().schedule(Timestamp::from_second(1_800_000_000).unwrap(), &TimeZone::UTC);
        let text = schedule.text();
        assert_eq!(Schedule::read(&text), Some(schedule));
        assert_eq!((Schedule::default().text(), Schedule::read(""), Schedule::read(&text[..text.len() - 8]), Schedule::read("AAAAAgAAAAA=")), (String::new(), None, None, None));
        assert_eq!(Schedule::read("AAAAAQAAAAA="), Some(Schedule::default()));
    }

    #[test]
    fn over_the_bus() {
        let schedule = Times::default().schedule(Timestamp::from_second(1_800_000_000).unwrap(), &TimeZone::UTC);
        let sent = |value: Value<'_>| {
            let message = zbus::Message::signal("/a", "a.b", "c").unwrap().build(&HashMap::from([("Schedule", value)])).unwrap();
            Schedule::from_bus(&message.body().deserialize().unwrap())
        };
        assert_eq!(sent(schedule.value()).unwrap(), schedule);
        assert_eq!(sent(Value::from(("other", Value::from(5)))).unwrap(), Schedule::default());
        assert!(sent(Value::from((DYNAMIC, Value::from(5)))).is_err() && sent(Value::from("no")).is_err() && Schedule::from_bus(&HashMap::new()).is_err());
    }

    #[test]
    fn before_and_after() {
        let zone = TimeZone::get("Europe/Berlin").unwrap();
        let schedule = Times::default().schedule(when("2026-12-24T12:00", &zone), &zone);
        let show = |t: Option<Transition>| t.map(|t| (t.kind, at(t.start, &zone).unwrap().strftime("%m-%d %H:%M").to_string())).unwrap();
        let look = |now: &str| { let now = when(now, &zone).as_millisecond(); (show(schedule.previous(now, &zone)), show(schedule.next(now, &zone))) };
        let (morning, evening) = (|d: &str| (Kind::Morning, format!("{d} 06:00")), |d: &str| (Kind::Evening, format!("{d} 18:00")));
        assert_eq!(look("2026-12-24T12:00"), (morning("12-24"), evening("12-24")));
        assert_eq!(look("2026-12-24T05:58"), (evening("12-23"), morning("12-24")));
        assert_eq!(look("2026-12-24T05:59"), (morning("12-24"), evening("12-24")), "a minute doesn't matter");
        assert_eq!(look("2026-12-24T23:00"), (evening("12-24"), morning("12-25")));
        // Later than anything that is known. In summer, the clock still counts.
        assert_eq!(look("2027-07-10T03:00"), (evening("07-09"), morning("07-10")));
        assert_eq!(look("2027-07-10T20:00"), (evening("07-10"), morning("07-11")));
        assert_eq!((Schedule::default().previous(0, &zone), Schedule::default().next(0, &zone)), (None, None));
        assert_eq!(Transition { kind: Kind::Morning, start: HOUR, end: 2 * HOUR + 1 }.middle(), 3 * HOUR / 2);
    }
}
