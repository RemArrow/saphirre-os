// SPDX-FileCopyrightText: 2013 Abdurrahman AVCI <abdurrahmanavci@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Shows the login screen and opens sessions, in place of plasma-login-manager's `plasmalogin` and `plasmalogin-helper`.
//! It runs as root for as long as the computer does. The login screen is KDE's, and runs as a user without rights.
mod helper;
mod logind;
mod pam;
mod screen;
mod seat;
mod terminal;

use anyhow::{Context, Result, bail};
use async_channel::{Receiver, Sender, bounded, unbounded};
use async_signal::{Signal, Signals};
use futures_lite::{FutureExt, StreamExt};
use saphirre_kde::login::LOGIN;
use saphirre_login::{person, settings, words};
use saphirre_kde::service::{self, Offer, listen};
use screen::{FOLDER, Seat, path_of};
use std::collections::BTreeMap;
use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use zbus::message::Type;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath};
use zbus::{Connection, MatchRule, interface};

const NAME: &str = "org.freedesktop.DisplayManager";
const PATH: &str = "/org/freedesktop/DisplayManager";

/// Which seats there are. Sessions never had objects of their own, in KDE's either.
struct Manager {
    seats: Vec<OwnedObjectPath>,
}

#[interface(name = "org.freedesktop.DisplayManager")]
impl Manager {
    #[zbus(property)]
    fn seats(&self) -> &[OwnedObjectPath] { &self.seats }

    #[zbus(property)]
    fn sessions(&self) -> &[OwnedObjectPath] { &[] }

    #[zbus(signal)]
    async fn seat_added(to: &SignalEmitter<'_>, seat: ObjectPath<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn seat_removed(to: &SignalEmitter<'_>, seat: ObjectPath<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn session_added(to: &SignalEmitter<'_>, session: ObjectPath<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn session_removed(to: &SignalEmitter<'_>, session: ObjectPath<'_>) -> zbus::Result<()>;
}

/// The lock screen uses this for "Switch User". The rest has never done anything.
struct Switch(Sender<()>);

#[interface(name = "org.freedesktop.DisplayManager.Seat")]
impl Switch {
    fn switch_to_greeter(&self) { let _ = self.0.try_send(()); }

    fn switch_to_user(&self, _username: &str, _session_name: &str) {}

    fn switch_to_guest(&self, _session_name: &str) {}

    fn lock(&self) {}

    #[zbus(property)]
    fn can_switch(&self) -> bool { true }

    #[zbus(property)]
    fn has_guest_account(&self) -> bool { false }

    #[zbus(property)]
    fn sessions(&self) -> &[OwnedObjectPath] { &[] }
}

struct Known {
    wish: Sender<()>,
    _object: Offer<Switch>,
}

/// Starts and stops what looks after the seats, so that it's one for each that there is.
struct Seats {
    bus: Connection,
    all: BTreeMap<String, Known>,
    /// Closed when all of them have ended
    ends: (Sender<Result<()>>, Receiver<Result<()>>),
}

impl Seats {
    async fn update(&mut self, now: BTreeMap<String, bool>) -> Result<()> {
        let object = self.bus.object_server().interface::<_, Manager>(PATH).await?;
        let to = object.signal_emitter();
        let gone: Vec<_> = self.all.keys().filter(|n| !now.contains_key(*n)).cloned().collect();
        for name in gone {
            self.all.remove(&name);
            Manager::seat_removed(to, path_of(&name).try_into()?).await?;
        }
        for (name, has_terminals) in now {
            if self.all.contains_key(&name) {
                continue;
            }
            let ((wish, wishes), path) = (bounded(1), path_of(&name));
            let object = Offer::new(&self.bus, &path, Switch(wish.clone())).await?;
            self.all.insert(name.clone(), Known { wish, _object: object });
            let (seat, ended) = (Seat { bus: self.bus.clone(), name, has_terminals }, self.ends.0.clone());
            self.bus.executor().spawn(async move { _ = ended.send(seat::run(seat, wishes).await).await }, "seat").detach();
            Manager::seat_added(to, path.try_into()?).await?;
        }
        object.get_mut().await.seats = self.all.keys().map(|n| path_of(n).try_into()).collect::<Result<_, _>>()?;
        Ok(())
    }
}

enum Event {
    Quit,
    Seats,
    /// Somebody has pressed the keys for a login screen that is surely real.
    Attention(String),
    End(Result<()>),
}

async fn run() -> Result<()> {
    match DirBuilder::new().mode(0o711).create(FOLDER) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => bail!("{FOLDER}: {e}"),
        _ => {}
    }
    let mut signals = Signals::new([Signal::Term, Signal::Int])?;
    let bus = service::system().await?;
    service::drive(&bus, async {
        let rule = |interface: &'static str| MatchRule::builder().msg_type(Type::Signal).sender(LOGIN[0])?.interface(interface);
        let mut owners = service::owners(&bus, &[(0, LOGIN[0])]).await?;
        let mut news = listen(&bus, rule(LOGIN[2])?.build()).await?;
        let mut changes = listen(&bus, rule("org.freedesktop.DBus.Properties")?.member("PropertiesChanged")?.arg(0, "org.freedesktop.login1.Seat")?.build()).await?;
        let mut manager = Offer::new(&bus, PATH, Manager { seats: Vec::new() }).await?;
        manager.name(NAME).await.context(NAME)?;
        let mut seats = Seats { bus: bus.clone(), all: BTreeMap::new(), ends: unbounded() };
        let mut running = 0;
        let mut is_new = true;
        let mut retry = None;
        let mut tries = 0;
        let mut has_failed = false;
        loop {
            if is_new {
                is_new = false;
                let now = logind::seats(&bus).await.or_else(|e| {
                    tries += 1;
                    // Without systemd's service for sessions, there is one seat.
                    if tries < 5 || !seats.all.is_empty() { Err(e) } else { Ok(BTreeMap::from([("seat0".into(), fs::exists("/dev/tty0").unwrap_or(false))])) }
                });
                match now {
                    Ok(now) => {
                        (retry, tries) = (None, 0);
                        running += now.keys().filter(|n| !seats.all.contains_key(*n)).count();
                        seats.update(now).await?;
                    }
                    Err(e) => {
                        // A temporary failure mustn't close the sessions of other seats.
                        eprintln!("saphirre-login: systemd doesn't know the seats: {e:#}");
                        retry = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
                    }
                }
            }
            let again = async {
                let Some(at) = retry else { return std::future::pending().await };
                async_io::Timer::at(at).await;
                Ok(Event::Seats)
            };
            let owner = async {
                owners.next().await.context("no bus")?;
                Ok(Event::Seats)
            };
            let quit = async {
                signals.next().await;
                Ok(Event::Quit)
            };
            let signal = async {
                let message = news.next().await.context("no bus")??;
                let is_attention = message.header().member().is_some_and(|m| m == "SecureAttentionKey");
                let name = message.body().deserialize::<(String, OwnedObjectPath)>().map(|(name, _)| name);
                Ok(if let Ok(name) = name && is_attention { Event::Attention(name) } else { Event::Seats })
            };
            let change = async {
                changes.next().await.context("no bus")??;
                anyhow::Ok(Event::Seats)
            };
            let end = async { Ok(Event::End(seats.ends.1.recv().await?)) };
            match quit.or(end).or(owner).or(again).or(signal).or(change).await? {
                Event::Quit => break,
                Event::Seats => is_new = true,
                Event::Attention(name) => seats.all.get(&name).iter().for_each(|s| _ = s.wish.try_send(())),
                Event::End(result) => {
                    running -= 1;
                    if let Err(e) = result {
                        eprintln!("saphirre-login: {e:#}");
                        has_failed = true;
                    }
                    if running == 0 && has_failed {
                        bail!("no seat is left");
                    }
                }
            }
        }
        // Everybody closes their sessions.
        seats.all.clear();
        for _ in 0..running {
            let _ = seats.ends.1.recv().await;
        }
        Ok(())
    }).await
}

fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        None => service::run(run()),
        Some("open") => helper::run(),
        Some("exec") => helper::execute(),
        Some(other) => bail!("saphirre-login doesn't know {other}. systemd starts it as plasmalogin.service"),
    }
}
