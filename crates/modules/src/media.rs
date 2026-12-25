// SPDX-FileCopyrightText: 2008 Alex Merry <alex.merry@kdemail.net>
// SPDX-FileCopyrightText: 2012 Alex Merry <alex.merry@kde.org>
// SPDX-FileCopyrightText: 2023 Fushan Wen <qydwhotmail@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! The keys for music and videos. They go to the player that plays, or did last.
use anyhow::{Result, bail};
use futures_lite::{Stream, StreamExt, stream};
use saphirre_kde::keys::{self, Action};
use saphirre_kde::service::{self, Place};
use saphirre_kde::text::Texts;
use saphirre_kde::menu;
use std::collections::HashMap;
use zbus::fdo::DBusProxy;
use zbus::message::{Sequence, Type};
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, Message, MessageStream};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const PANEL: Place = ["org.kde.plasmashell", "/org/kde/osdService", "org.kde.osdService"];
const COMPONENT: &str = "mediacontrol";
/// Of the volume, for each press.
const LOUDER: f64 = 0.05;
const SECOND: i64 = 1_000_000;

/// Identifier, name, and Qt's number of the key.
const KEYS: [(&str, &str, i32); 12] = [
    ("playpausemedia", "Play/Pause media playback", 0x0100_0080),
    ("nextmedia", "Media playback next", 0x0100_0083),
    ("previousmedia", "Media playback previous", 0x0100_0082),
    ("seekforwardmedia", "Media playback seek forward 5s", 0x0100_0102),
    ("seekbackwardmedia", "Media playback seek backward 5s", 0x0100_00c5),
    ("seekforwardmedialong", "Media playback seek forward 30s", 0),
    ("seekbackwardmedialong", "Media playback seek backward 30s", 0),
    ("stopmedia", "Stop media playback", 0x0100_0081),
    ("pausemedia", "Pause media playback", 0x0100_0085),
    ("playmedia", "Play media playback", 0),
    ("mediavolumeup", "Media volume up", 0),
    ("mediavolumedown", "Media volume down", 0),
];

type Properties = HashMap<String, OwnedValue>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Status {
    #[default]
    Unknown,
    Stopped,
    Paused,
    Playing,
}

#[derive(Clone, Debug, Default)]
struct Player {
    name: String,
    /// Whose name it is right now.
    owner: String,
    process: u32,
    identity: String,
    entry: String,
    status: Status,
    volume: f64,
    /// What it allows: `Control` and the others.
    can: HashMap<String, bool>,
}

fn number(value: &Value) -> Option<f64> {
    Some(match value {
        Value::F64(n) => *n,
        Value::U8(n) => f64::from(*n),
        Value::I32(n) => f64::from(*n),
        Value::U32(n) => f64::from(*n),
        Value::I64(n) => *n as f64,
        Value::U64(n) => *n as f64,
        _ => return None,
    })
}

fn text(value: &Value) -> String { <&str>::try_from(value).unwrap_or_default().into() }

impl Player {
    fn can(&self, what: &str) -> bool {
        let one = |what: &str| self.can.get(what).copied().unwrap_or_default();
        one("Control") && (what == "Control" || if what == "Stop" { matches!(self.status, Status::Paused | Status::Playing) } else { one(what) })
    }

    /// The process that this one speaks for, if it says so. Browsers have a player of their own, and Plasma's extension
    /// for them brings a better one.
    fn learn(&mut self, changes: &Properties) -> Option<u32> {
        for (key, value) in changes {
            match &**key {
                "Identity" => self.identity = text(value),
                "DesktopEntry" => self.entry = text(value),
                "PlaybackStatus" => self.status = match &*text(value) {
                    "Stopped" => Status::Stopped,
                    "Paused" => Status::Paused,
                    "Playing" => Status::Playing,
                    _ => Status::Unknown,
                },
                "Volume" => self.volume = number(value).unwrap_or_default(),
                _ => if let Some(what) = key.strip_prefix("Can") {
                    self.can.insert(what.into(), matches!(**value, Value::Bool(true)));
                },
            }
        }
        let about: HashMap<String, OwnedValue> = changes.get("Metadata")?.try_clone().ok()?.try_into().ok()?;
        number(about.get("kde:pid")?).map(|n| n as u32).filter(|n| *n > 0)
    }
}

/// What to tell the player.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Order {
    Call(&'static str),
    Seek(i64),
    Volume(f64),
}

#[derive(Default)]
struct Players {
    /// In the order in which they came.
    all: Vec<Player>,
    /// Players, and processes that they speak for. Those of the processes themselves don't count.
    instead: Vec<(String, u32)>,
    /// The names of those that count.
    shown: Vec<String>,
    active: Option<String>,
}

impl Players {
    fn get(&self, name: &str) -> Option<&Player> { self.all.iter().find(|p| p.name == name) }

    fn active(&self) -> Option<&Player> { self.get(self.active.as_deref()?) }

    fn status(&self, name: &str) -> Status { self.get(name).map(|p| p.status).unwrap_or_default() }

    fn plays(&self) -> bool { self.active().is_some_and(|p| p.status == Status::Playing) }

    /// The first one that plays. If none does, the one from before, or just the first.
    fn choose(&mut self) {
        let playing = self.shown.iter().find(|n| self.status(n) == Status::Playing);
        self.active = playing.cloned().or(self.active.take()).or_else(|| self.shown.first().cloned());
    }

    fn show(&mut self, name: &str) {
        // As in `all`.
        self.shown = self.all.iter().filter(|p| p.name == name || self.shown.contains(&p.name)).map(|p| p.name.clone()).collect();
        if self.active.is_none() || !self.plays() && self.status(name) == Status::Playing {
            self.active = Some(name.into());
        }
    }

    fn hide(&mut self, name: &str) {
        self.shown.retain(|n| n != name);
        if self.active.take_if(|a| a == name).is_some() {
            self.choose();
        }
    }

    fn filter(&mut self) {
        for (name, process) in self.all.iter().map(|p| (p.name.clone(), p.process)).collect::<Vec<_>>() {
            let counts = self.instead.iter().all(|(_, other)| *other != process);
            if counts != self.shown.contains(&name) {
                if counts { self.show(&name) } else { self.hide(&name) }
            }
        }
    }

    fn add(&mut self, player: Player, speaks_for: Option<u32>) {
        let (name, process) = (player.name.clone(), player.process);
        self.instead.extend(speaks_for.map(|p| (name.clone(), p)));
        self.all.push(player);
        if self.instead.iter().all(|(_, other)| *other != process) {
            self.show(&name);
        }
        self.filter();
    }

    fn remove(&mut self, name: &str) {
        self.instead.retain(|(n, _)| n != name);
        self.hide(name);
        self.all.retain(|p| p.name != name);
        self.filter();
    }

    fn change(&mut self, name: &str, changes: &Properties) {
        let Some(player) = self.all.iter_mut().find(|p| p.name == name) else { return };
        let before = player.status;
        let speaks_for = player.learn(changes).map(|p| (name.to_owned(), p)).filter(|one| !self.instead.contains(one));
        let now = player.status;
        if speaks_for.is_some() {
            self.instead.extend(speaks_for);
            self.filter();
        }
        if now == before || self.plays() || !self.shown.iter().any(|n| n == name) {
            return;
        }
        if now == Status::Playing {
            self.active = Some(name.into());
        } else {
            self.choose();
        }
    }

    fn press(&self, key: &str) -> Option<Order> {
        let player = self.active()?;
        let (what, order) = match key {
            "playpausemedia" if player.status == Status::Playing => ("Pause", Order::Call("Pause")),
            "playpausemedia" | "playmedia" => ("Play", Order::Call("Play")),
            "pausemedia" => ("Pause", Order::Call("Pause")),
            "nextmedia" => ("GoNext", Order::Call("Next")),
            "previousmedia" => ("GoPrevious", Order::Call("Previous")),
            "stopmedia" => ("Stop", Order::Call("Stop")),
            "seekforwardmedia" => ("Seek", Order::Seek(5 * SECOND)),
            "seekbackwardmedia" => ("Seek", Order::Seek(-5 * SECOND)),
            "seekforwardmedialong" => ("Seek", Order::Seek(30 * SECOND)),
            "seekbackwardmedialong" => ("Seek", Order::Seek(-30 * SECOND)),
            "mediavolumeup" => ("Control", Order::Volume(LOUDER)),
            "mediavolumedown" => ("Control", Order::Volume(-LOUDER)),
            _ => return None,
        };
        player.can(what).then_some(order)
    }
}

/// Everything about a player, and when that was.
struct Answer {
    process: u32,
    root: (Properties, Sequence),
    player: (Properties, Sequence),
}

enum News {
    /// Of this name, if there is still one.
    Owner(String, Option<String>),
    Changed(Message),
    Answer { name: String, owner: String, answer: zbus::Result<Answer> },
    /// Whether the player took the volume, and what it was before.
    Volume { name: String, before: f64, taken: bool },
    /// The window manager doesn't know our keys any more.
    Forgotten,
    Key(String, bool),
}

async fn ask(bus: &Connection, name: &str) -> zbus::Result<Answer> {
    let process = DBusProxy::new(bus).await?.get_connection_unix_process_id(name.try_into()?).await?;
    let all = async |interface: &str| -> zbus::Result<_> {
        let reply = service::ask(bus, [name, PATH, PROPERTIES], "GetAll", &interface).await?;
        Ok((reply.body().deserialize()?, reply.recv_position()))
    };
    Ok(Answer { process, root: all(ROOT).await?, player: all(PLAYER).await? })
}

struct Service {
    bus: Connection,
    players: Players,
    /// Those that haven't answered yet, and their owners.
    asked: HashMap<String, String>,
    /// When each player last told us something, and when it answered.
    heard: HashMap<String, Sequence>,
    news: async_channel::Sender<News>,
}

impl Service {
    fn ask(&mut self, name: String, owner: String) {
        self.asked.insert(name.clone(), owner.clone());
        let (bus, news) = (self.bus.clone(), self.news.clone());
        self.bus.executor().spawn(async move {
            let answer = ask(&bus, &name).await;
            let _ = news.send(News::Answer { name, owner, answer }).await;
        }, "player").detach();
    }

    fn answer(&mut self, name: String, owner: String, answer: zbus::Result<Answer>) {
        // Somebody else has the name by now.
        if self.asked.get(&name) != Some(&owner) {
            return;
        }
        self.asked.remove(&name);
        let Ok(Answer { process, root, player }) = answer else { return };
        // It has changed since then, so its answer is old. With two questions that can happen while it answers the second.
        if self.heard.get(&name).is_some_and(|h| *h > root.1) {
            self.heard.remove(&name);
            return self.ask(name, owner);
        }
        let mut all = root.0;
        all.extend(player.0);
        self.heard.insert(name.clone(), player.1);
        if self.players.get(&name).is_some() {
            return self.players.change(&name, &all);
        }
        let mut new = Player { name, owner, process, ..Player::default() };
        let speaks_for = new.learn(&all);
        // Every player has to have a name for people.
        if !new.identity.is_empty() {
            self.players.add(new, speaks_for);
        }
    }

    fn changed(&mut self, message: &Message) {
        let header = message.header();
        let Some(sender) = header.sender() else { return };
        let body = message.body();
        let Ok((interface, changes, unknown)) = body.deserialize::<(&str, Properties, Vec<&str>)>() else { return };
        let when = message.recv_position();
        // One program can have several names.
        let mine = self.players.all.iter().filter(|p| p.owner == sender.as_str()).map(|p| p.name.clone());
        let waiting = self.asked.iter().filter(|(_, o)| **o == sender.as_str()).map(|(n, _)| n.clone());
        for name in mine.chain(waiting).collect::<Vec<_>>() {
            if self.heard.get(&name).is_some_and(|h| *h > when) {
                continue;
            }
            self.heard.insert(name.clone(), when);
            if !unknown.is_empty() || interface == "org.mpris.MediaPlayer2.TrackList" {
                if !self.asked.contains_key(&name) {
                    self.ask(name, sender.to_string());
                }
            } else if interface == ROOT || interface == PLAYER {
                self.players.change(&name, &changes);
            }
        }
    }

    async fn press(&mut self, key: &str) -> zbus::Result<()> {
        let (Some(order), Some(player)) = (self.players.press(key), self.players.active()) else { return Ok(()) };
        let place = [&*player.name, PATH, PLAYER];
        match order {
            Order::Call(method) => service::tell(&self.bus, place, method, &()).await,
            Order::Seek(way) => service::tell(&self.bus, place, "Seek", &way).await,
            Order::Volume(way) => {
                let (name, before) = (player.name.clone(), player.volume);
                // Some allow more than all.
                let new = (before + way).clamp(0., before.max(1.));
                // Right away, for whoever presses quickly.
                self.players.all.iter_mut().filter(|p| p.name == name).for_each(|p| p.volume = new);
                let (bus, news) = (self.bus.clone(), self.news.clone());
                self.bus.executor().spawn(async move {
                    let taken = service::ask(&bus, [&name, PATH, PROPERTIES], "Set", &(PLAYER, "Volume", Value::F64(new))).await.is_ok();
                    let _ = news.send(News::Volume { name, before, taken }).await;
                }, "volume").detach();
                Ok(())
            }
        }
    }

    async fn volume(&mut self, name: &str, before: f64, taken: bool) -> zbus::Result<()> {
        let Some(player) = self.players.all.iter_mut().find(|p| p.name == name) else { return Ok(()) };
        if !taken {
            player.volume = before;
            return Ok(());
        }
        let icon = menu::entry(&player.entry).map(|e| e.text("Icon")).filter(|i| !i.is_empty()).unwrap_or_else(|| "emblem-music-symbolic".into());
        service::tell(&self.bus, PANEL, "mediaPlayerVolumeChanged", &((player.volume * 100.).round() as i32, &player.identity, icon)).await
    }
}

/// Without them, everything else goes on.
async fn register(bus: &Connection, first_time: bool) {
    let texts = Texts::load("libkmpris");
    for (id, name, key) in KEYS {
        let action: Action = [COMPONENT.into(), id.into(), texts.get("@title Name for global shortcuts category", "Media Controller"), texts.get("@title shortcut", name)];
        if let Err(e) = keys::register(bus, &action, &[key], first_time).await {
            return eprintln!("no keys for media: {e}");
        }
    }
}

async fn news(bus: &Connection, own: async_channel::Receiver<News>) -> Result<impl Stream<Item = News>> {
    let bus_itself = "org.freedesktop.DBus";
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(bus_itself)?.interface(bus_itself)?.member("NameOwnerChanged")?.arg0ns(ROOT)?.build();
    let players = MessageStream::for_match_rule(rule, bus, None).await?.filter_map(|m| {
        let (name, _, new): (String, String, String) = m.ok()?.body().deserialize().ok()?;
        name.starts_with(PREFIX).then(|| News::Owner(name, Some(new).filter(|n| !n.is_empty())))
    });
    let rule = MatchRule::builder().msg_type(Type::Signal).path(PATH)?.interface(PROPERTIES)?.member("PropertiesChanged")?.build();
    let changes = MessageStream::for_match_rule(rule, bus, Some(1024)).await?;
    let keys = keys::pressed(bus, COMPONENT).await?;
    let forgotten = keys::forgotten(bus).await?.map(|()| News::Forgotten);
    let changes = changes.filter_map(|m| Some(News::Changed(m.ok()?)));
    // Keys come last, so that they act on what we know by then.
    Ok(stream::or(players, stream::or(changes, stream::or(own, stream::or(forgotten, keys.map(|(key, held)| News::Key(key, held)))))))
}

pub async fn run(bus: Connection) -> Result<()> {
    let (sender, own) = async_channel::unbounded();
    let mut news = std::pin::pin!(news(&bus, own).await?);
    let mut service = Service { bus: bus.clone(), players: Players::default(), asked: HashMap::new(), heard: HashMap::new(), news: sender };
    register(&bus, true).await;
    let names = DBusProxy::new(&bus).await?;
    for name in names.list_names().await?.iter().filter(|n| n.starts_with(PREFIX)) {
        if let Ok(owner) = names.get_name_owner(name.inner().clone()).await {
            service.ask(name.to_string(), owner.to_string());
        }
    }
    while let Some(one) = news.next().await {
        let done = match one {
            // The list from the start can already have it.
            News::Owner(name, new) if new.is_none() || service.asked.get(&name) != new.as_ref() => {
                service.asked.remove(&name);
                service.heard.remove(&name);
                service.players.remove(&name);
                new.into_iter().for_each(|owner| service.ask(name.clone(), owner));
                Ok(())
            }
            News::Owner(..) => Ok(()),
            News::Changed(message) => {
                service.changed(&message);
                Ok(())
            }
            News::Answer { name, owner, answer } => {
                service.answer(name, owner, answer);
                Ok(())
            }
            News::Volume { name, before, taken } => service.volume(&name, before, taken).await,
            News::Forgotten => {
                register(&bus, false).await;
                Ok(())
            }
            // Holding this one must not switch back and forth.
            News::Key(key, held) if !(held && key == KEYS[0].0) => service.press(&key).await,
            News::Key(..) => Ok(()),
        };
        done?;
    }
    bail!("the bus is gone")
}
