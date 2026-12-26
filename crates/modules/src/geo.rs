// SPDX-FileCopyrightText: 2024 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! The time zone of the place where the computer is. Only for those who have switched it on: KDE's server learns the
//! address, and says which time zone it's in.
use crate::host::Ready;
use anyhow::{Context, Result, ensure};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use futures_lite::future;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use saphirre_kde::bus::{self, Changes, number, path, text, yes};
use saphirre_kde::config::Config;
use saphirre_kde::service::{self, Offer, Place};
use saphirre_kde::text::{self as texts, Texts, fill};
use std::hash::{BuildHasher, RandomState};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use zbus::zvariant::OwnedValue;
use zbus::{Connection, fdo, interface};

const NETWORK: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const TIME: Place = ["org.freedesktop.timedate1", "/org/freedesktop/timedate1", "org.freedesktop.timedate1"];
const PANEL: Place = ["org.kde.plasmashell", "/org/kde/osdService", "org.kde.osdService"];
const ADDRESS: &str = "https://geoip.kde.org/v1/timezone";
/// That server is for this program.
const AGENT: &str = "KDE/Plasma/geotimezoned/6.8.4";
const FILE: &str = "geotimezonedstaterc";
/// In the same network. An hour more than a day, so that it isn't always at the same time.
const AGAIN: Duration = Duration::from_hours(25);
const LIMIT: Duration = Duration::from_secs(60);

type Answer = Sender<fdo::Result<String>>;

struct Requests {
    ask: Sender<Answer>,
    texts: Texts,
}

#[interface(name = "org.kde.geotimezoned")]
impl Requests {
    /// Says which time zone it is, although KDE's description doesn't mention that.
    #[zbus(name = "refresh")]
    async fn refresh(&self) -> fdo::Result<String> {
        let (answer, wait) = async_channel::bounded(1);
        self.ask.try_send(answer).map_err(|_| fdo::Error::LimitsExceeded(self.texts.get("", "Refresh is already in progress.")))?;
        wait.recv().await.unwrap_or_else(|_| Err(fdo::Error::Failed("no answer".into())))
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Network {
    id: String,
    vpn: bool,
    reach: u8,
    metered: u8,
}

impl Network {
    async fn now(system: &Connection) -> Option<Self> {
        let all = bus::properties(system, NETWORK, ROOT, NETWORK).await.ok()?;
        let main = bus::properties(system, NETWORK, &path(&all, "PrimaryConnection")?, ACTIVE).await.ok()?;
        Some(Self { id: text(&main, "Uuid"), vpn: yes(&main, "Vpn"), reach: number(&all, "Connectivity") as u8, metered: number(&all, "Metered") as u8 }).filter(|n| !n.id.is_empty())
    }

    /// Whoever pays for each byte, or whose traffic leaves in another country, isn't asked.
    fn is_fit(&self) -> bool { !self.vpn && matches!(self.reach, 0 | 4) && !matches!(self.metered, 1 | 3) }
}

/// So that not everybody asks at the same time.
fn delay() -> Duration { Duration::from_secs(60 + RandomState::new().hash_one(()) % 240) }

async fn fetch(none: String) -> fdo::Result<String> {
    let failed = |e: &dyn std::fmt::Display| fdo::Error::Failed(e.to_string());
    let output = blocking::unblock(|| Command::new("curl").args(["-fsSL", "--proto", "=https", "--max-time", &LIMIT.as_secs().to_string(), "--max-filesize", "10000", "-A", AGENT, ADDRESS]).stdin(Stdio::null()).output()).await.map_err(|e| failed(&e))?;
    if !output.status.success() {
        return Err(failed(&String::from_utf8_lossy(&output.stderr).trim()));
    }
    let data: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|e| failed(&e))?;
    data["time_zone"].as_str().filter(|z| !z.is_empty()).map(Into::into).ok_or(fdo::Error::Failed(none))
}

/// The part of the zone's name that people know
fn city(zone: &str) -> String { zone.rsplit('/').next().unwrap_or(zone).replace('_', " ") }

async fn set(bus: &Connection, system: &Connection, texts: &Texts, zone: &str) -> Result<()> {
    let reply = service::ask(system, [TIME[0], TIME[1], "org.freedesktop.DBus.Properties"], "Get", &(TIME[2], "Timezone")).await?;
    let old = String::try_from(reply.body().deserialize::<OwnedValue>()?)?;
    ensure!(!old.is_empty(), "nobody knows the time zone");
    if old == zone {
        return Ok(());
    }
    // It may ask for a password. That takes as long as it takes.
    system.call_method(Some(TIME[0]), TIME[1], Some(TIME[2]), "SetTimezone", &(zone, true)).await?;
    let time = |zone: &str| TimeZone::get(zone).map(|z| Timestamp::now().to_zoned(z).time());
    let (before, now) = (time(&old), time(zone)?);
    // Another zone doesn't always mean another time.
    if !before.is_ok_and(|b| (b.hour(), b.minute()) == (now.hour(), now.minute())) {
        let words = texts.get("System clock was changed due to time zone change OSD, keep short: new time (time zone)", "Clock changed to %1 (%2)");
        service::tell(bus, PANEL, "showText", &("clock", fill(&words, &[&texts::time(now), &city(zone)]))).await?;
    }
    Ok(())
}

struct Here {
    bus: Connection,
    system: Connection,
    texts: Texts,
    /// The network that it was asked in
    last: String,
    asked: Option<Instant>,
    due: Option<Instant>,
}

impl Here {
    fn wants(&self, network: &Network) -> bool { network.is_fit() && (network.id != self.last || self.asked.is_some_and(|a| a.elapsed() >= AGAIN)) }

    /// With somebody who waits for the answer, or without
    async fn ask(&mut self, answer: Option<Answer>, requests: &Receiver<Answer>) {
        let tell = |what: &fdo::Result<String>| {
            if let Some(answer) = &answer {
                let _ = answer.try_send(what.clone());
            }
        };
        let Some(network) = Network::now(&self.system).await else { return tell(&Err(fdo::Error::NoNetwork(String::new()))) };
        if answer.is_none() && !self.wants(&network) {
            return;
        }
        let busy = self.texts.get("", "Refresh is already in progress.");
        let others = async {
            while let Ok(other) = requests.recv().await {
                let _ = other.try_send(Err(fdo::Error::LimitsExceeded(busy.clone())));
            }
            future::pending().await
        };
        // It can also take long to set it.
        future::or(self.learn(network, tell), others).await;
    }

    async fn learn(&mut self, network: Network, tell: impl Fn(&fdo::Result<String>)) {
        let zone = fetch(self.texts.get("", "Received no or an invalid time zone.")).await;
        tell(&zone);
        let zone = match zone {
            Ok(zone) => zone,
            Err(e) => return eprintln!("nobody says which time zone this is: {e}"),
        };
        self.asked = Some(Instant::now());
        // An answer from another network says nothing about this one.
        if Network::now(&self.system).await.is_none_or(|n| n.id != network.id) {
            return;
        }
        if let Err(e) = set(&self.bus, &self.system, &self.texts, &zone).await {
            return eprintln!("the time zone stays as it is: {e:#}");
        }
        self.last = network.id;
        let mut state = Config::state(FILE);
        state.set("Network", "LastConnectionUuid", &self.last);
        if let Err(e) = state.saved().await {
            eprintln!("{e:#}");
        }
    }
}

enum Event {
    Network,
    Asked(Answer),
    Due,
}

pub async fn run(bus: Connection, ready: Ready) -> Result<()> {
    let texts = || Texts::load("kded_geotimezoned");
    let (ask, requests) = async_channel::bounded(1);
    let _offer = Offer::new(&bus, "/modules/geotimezoned", Requests { ask, texts: texts() }).await?;
    drop(ready);
    let system = service::system().await?;
    let work = async {
        let mut changes = Changes::new(&system, NETWORK, &[NETWORK], ROOT).await?;
        let last = Config::state(FILE).text("Network", "LastConnectionUuid").unwrap_or_default();
        let mut here = Here { bus, system: system.clone(), texts: texts(), last, asked: None, due: None };
        let mut seen = None;
        loop {
            let now = Network::now(&here.system).await;
            if now != seen {
                let is_wanted = now.as_ref().is_some_and(|n| here.wants(n));
                here.due = is_wanted.then(|| here.due.unwrap_or_else(|| Instant::now() + delay()));
                seen = now;
            }
            let due = here.due;
            let timer = async {
                match due {
                    Some(time) => Timer::at(time).await,
                    None => future::pending().await,
                };
                Ok(Event::Due)
            };
            let network = async {
                changes.next().await;
                Ok(Event::Network)
            };
            let asked = async { requests.recv().await.map(Event::Asked).context("nobody can ask") };
            let event = future::or(network, future::or(asked, timer)).await?;
            match event {
                Event::Network => {}
                Event::Asked(answer) => here.ask(Some(answer), &requests).await,
                Event::Due => {
                    here.due = None;
                    here.ask(None, &requests).await;
                }
            }
        }
    };
    service::drive(&system, work).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn networks() {
        let network = Network { id: "a".into(), vpn: false, reach: 4, metered: 0 };
        assert!(network.is_fit() && !Network { vpn: true, ..network.clone() }.is_fit());
        let fit = |reach, metered| Network { reach, metered, ..network.clone() }.is_fit();
        assert_eq!([0, 1, 2, 3, 4].map(|n| fit(n, 2)), [true, false, false, false, true]);
        assert_eq!([0, 1, 2, 3, 4].map(|n| fit(4, n)), [true, false, true, false, true]);
        assert!((0..100).all(|_| (60..300).contains(&delay().as_secs())));
        assert_eq!(["America/New_York", "UTC", "America/Argentina/Buenos_Aires"].map(city), ["New York", "UTC", "Buenos Aires"]);
    }
}
