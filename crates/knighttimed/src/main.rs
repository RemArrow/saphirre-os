// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tells the desktop when day and night begin, in place of KDE's knighttimed. The service is org.kde.NightTime.
mod location;
mod schedule;
mod settings;
mod sun;

use anyhow::Result;
use futures_lite::{StreamExt, future};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use saphirre_kde::clock::Clock;
use saphirre_kde::config::Config;
use saphirre_kde::service;
use schedule::{Schedule, Times};
use settings::{Known, Settings, Source};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use sun::Place;
use zbus::message::{self, Header};
use zbus::names::{BusName, OwnedUniqueName};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream, Task, fdo, interface};

const PATH: &str = "/org/kde/NightTime/Manager";
type Data = HashMap<&'static str, Value<'static>>;

/// "dynamic" is the only kind of schedule so far.
fn data(schedule: &Schedule) -> Value<'static> {
    let cycles: Vec<_> = schedule.iter().map(|c| (c.noon, c.morning.0, c.morning.1, c.evening.0, c.evening.1)).collect();
    Value::from(("dynamic", Value::from(cycles)))
}

struct Subscriber {
    cookies: Vec<u32>,
    /// Waits until the program is gone.
    _gone: Task<()>,
}

#[derive(Default)]
struct Shared {
    schedule: Schedule,
    subscribers: HashMap<OwnedUniqueName, Subscriber>,
    next: u32,
}

#[derive(Clone, Default)]
struct State(Arc<Mutex<Shared>>);

impl State {
    fn lock(&self) -> MutexGuard<'_, Shared> { self.0.lock().unwrap_or_else(PoisonError::into_inner) }
}

struct Manager(State);

#[interface(name = "org.kde.NightTime.Manager")]
impl Manager {
    #[zbus(property(emits_changed_signal = "const"))]
    fn version(&self) -> u32 { 1 }

    async fn subscribe(&self, _options: HashMap<String, OwnedValue>, #[zbus(header)] header: Header<'_>, #[zbus(connection)] bus: &Connection) -> fdo::Result<Data> {
        let Some(sender) = header.sender().map(|s| OwnedUniqueName::from(s.to_owned())) else {
            return Err(fdo::Error::Failed("who are you?".into()));
        };
        if !self.0.lock().subscribers.contains_key(&sender) {
            let gone = self.gone(bus, sender.clone()).await?;
            self.0.lock().subscribers.entry(sender.clone()).or_insert(Subscriber { cookies: Vec::new(), _gone: gone });
        }
        let mut shared = self.0.lock();
        let cookie = shared.next;
        shared.next = cookie.wrapping_add(1);
        if let Some(s) = shared.subscribers.get_mut(&sender) {
            s.cookies.push(cookie);
        }
        Ok(HashMap::from([("Cookie", Value::from(cookie)), ("Schedule", data(&shared.schedule))]))
    }

    fn unsubscribe(&self, cookie: u32, #[zbus(header)] header: Header<'_>) {
        let Some(sender) = header.sender() else { return };
        let mut shared = self.0.lock();
        if let Some(s) = shared.subscribers.get_mut(sender.as_str()) {
            s.cookies.retain(|&c| c != cookie);
            if s.cookies.is_empty() {
                shared.subscribers.remove(sender.as_str());
            }
        }
    }

    #[zbus(signal)]
    async fn refreshed(emitter: &SignalEmitter<'_>, data: Data) -> zbus::Result<()>;
}

impl Manager {
    async fn gone(&self, bus: &Connection, name: OwnedUniqueName) -> fdo::Result<Task<()>> {
        let rule = MatchRule::builder().msg_type(message::Type::Signal).sender("org.freedesktop.DBus")?.interface("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?.add_arg(name.as_str())?.arg(2, "")?.build();
        let mut changes = MessageStream::for_match_rule(rule, bus, None).await?;
        let state = self.0.clone();
        Ok(bus.executor().spawn(async move {
            changes.next().await;
            state.lock().subscribers.remove(&name);
        }, "wait until a subscriber is gone"))
    }
}

/// By the sun, or by the clock.
#[derive(Clone, Copy)]
enum By {
    Sun(Place),
    Clock(Times),
}

struct Daemon {
    bus: Connection,
    state: State,
    clock: Clock,
    known: RefCell<Known>,
}

impl Daemon {
    /// Until the place is found, the last one is the best guess.
    fn first(&self, settings: Settings) -> By {
        let place = match settings.source {
            Source::Times => None,
            Source::Place(None) => return By::Clock(Times::default()),
            Source::Place(place) => place,
            Source::Automatic => self.known.borrow().place(),
        };
        place.map_or(By::Clock(settings.times), By::Sun)
    }

    /// Compute the schedule, and tell everybody if it's a new one.
    async fn refresh(&self, by: By) -> Result<()> {
        let (now, zone) = (Timestamp::now(), TimeZone::system());
        let schedule = match by {
            By::Sun(place) => schedule::at(place, now, &zone).unwrap_or_else(|| Times::default().schedule(now, &zone)),
            By::Clock(times) => times.schedule(now, &zone),
        };
        let (data, subscribers) = {
            let mut shared = self.state.lock();
            if shared.schedule == schedule {
                return Ok(());
            }
            let data = HashMap::from([("Schedule", data(&schedule))]);
            shared.schedule = schedule;
            (data, shared.subscribers.keys().cloned().collect::<Vec<_>>())
        };
        for name in subscribers {
            let emitter = SignalEmitter::new(&self.bus, PATH)?.set_destination(BusName::from(name));
            Manager::refreshed(&emitter, data.clone()).await?;
        }
        Ok(())
    }

    /// Keep the schedule up to date. Only an error ends it.
    async fn serve(&self, settings: Settings) -> Result<()> {
        let by = Cell::new(self.first(settings));
        self.refresh(by.get()).await?;
        let daily = async {
            loop {
                self.clock.sleep(Duration::from_secs(86400)).await?;
                self.refresh(by.get()).await?;
            }
        };
        let search = async {
            if settings.source == Source::Automatic {
                let found = async |place: Place| {
                    if let Err(e) = self.known.borrow_mut().remember(place) {
                        eprintln!("Can't remember the place: {e:#}");
                    }
                    // Closer than that it's the same minute.
                    if matches!(by.get(), By::Sun(old) if old.distance(place) <= 50_000.) {
                        return Ok(());
                    }
                    by.set(By::Sun(place));
                    self.refresh(by.get()).await
                };
                if let Err(e) = location::watch(found).await {
                    eprintln!("Using fixed times: {e:#}");
                }
                by.set(By::Clock(settings.times));
                self.refresh(by.get()).await?;
            }
            future::pending().await
        };
        future::or(daily, search).await
    }
}

async fn work(bus: &Connection) -> Result<()> {
    let state = State::default();
    bus.object_server().at(PATH, Manager(state.clone())).await?;
    let mut config = Config::without_globals("knighttimerc");
    settings::migrate(&mut config, &mut Config::open("kwinrc")).unwrap_or_else(|e| eprintln!("The old settings of Night Light stay where they are: {e:#}"));
    let path = config.bus_path();
    let rule = MatchRule::builder().msg_type(message::Type::Signal).path(path)?.interface("org.kde.kconfig.notify")?.member("ConfigChanged")?.build();
    let mut changes = MessageStream::for_match_rule(rule, bus, None).await?;
    config.reload();
    let daemon = Daemon { bus: bus.clone(), state, clock: Clock::new()?, known: RefCell::new(Known::load()) };
    daemon.refresh(daemon.first(Settings::read(&config))).await?;
    if !service::register(bus, "org.kde.NightTime").await? {
        return Ok(());
    }
    loop {
        let changed = async {
            changes.next().await;
            Ok(())
        };
        future::or(changed, daemon.serve(Settings::read(&config))).await?;
        config.reload();
    }
}

fn main() -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus)).await
    })
}
