// SPDX-FileCopyrightText: 2005-2006 Olivier Goffart <ogoffart@kde.org>
// SPDX-FileCopyrightText: 2014-2015 Martin Klapetek <mklapetek@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! Tell people about something the way they chose in the settings: with a message, a sound, or not at all. What there is
//! to choose is in the `.notifyrc` file of each program.
use crate::config::Config;
use crate::mime::data_folders;
use crate::service::{self, Place};
use anyhow::{Context, Result, bail};
use async_channel::{Receiver, Sender};
use futures_lite::{StreamExt, future};
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::thread;
use zbus::fdo::DBusProxy;
use zbus::message::Type;
use zbus::zvariant::Value;
use zbus::{Connection, MatchRule};

/// Who shows messages. What `message` gives is for its `Notify`.
pub const PLACE: Place = ["org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications"];

pub type Message = (String, u32, String, String, String, Vec<String>, HashMap<&'static str, Value<'static>>, i32);

const CLICK: &str = "default";

/// What became of a message
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// With what a program needs so that its window may come to the front
    Click(Option<String>),
    /// Which one, from 1
    Button(usize, Option<String>),
    /// Somebody has closed it, or it wasn't shown at all.
    Closed,
    /// Nobody shows messages any more, for example because the panel has crashed.
    Gone,
}

/// Shows it, and waits until somebody closes it or clicks.
pub async fn ask(bus: &Connection, event: &Event, words: Words) -> Result<Answer> {
    let waits = words.click.is_some() || !words.buttons.is_empty();
    match Shown::new(bus, event, words).await? {
        Some(mut shown) if waits => Ok(shown.answer().await),
        _ => Ok(Answer::Closed),
    }
}

/// Waits until there is somebody who shows messages.
pub async fn somebody(bus: &Connection) -> Result<()> {
    let mut comes = service::owners(bus, &[(0, PLACE[0])]).await?;
    if DBusProxy::new(bus).await?.name_has_owner(PLACE[0].try_into()?).await? {
        return Ok(());
    }
    while let Some(change) = comes.next().await {
        if change.args()?.new_owner().is_some() {
            return Ok(());
        }
    }
    bail!("the bus is gone")
}

/// A message on the screen
pub struct Shown {
    bus: Connection,
    /// The one who shows it. The next one can give its number to somebody else's.
    server: String,
    id: u32,
    answers: Receiver<Answer>,
    /// Ends the task that listens
    _here: Sender<()>,
}

/// What the panel says about its messages
struct Signals {
    messages: service::Signals,
    endings: service::Owners,
}

impl Signals {
    async fn new(bus: &Connection) -> Result<Self> {
        let [name, path, interface] = PLACE;
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(name)?.path(path)?.interface(interface)?.build();
        Ok(Self { messages: service::listen(bus, rule).await?, endings: service::owners(bus, &[(0, name), (2, "")]).await? })
    }

    /// Passes on what is about the message that `reply` has given a number, until it's closed.
    async fn listen(self, reply: zbus::Message, id: u32, answers: Sender<Answer>) {
        let Self { mut messages, mut endings } = self;
        let mut token = None;
        let listen = async {
            while let Some(Ok(signal)) = messages.next().await {
                let (header, body) = (signal.header(), signal.body());
                // After a restart, somebody else's message can have this number.
                if header.sender() != reply.header().sender() {
                    continue;
                }
                let answer = match header.member().map(|m| m.as_str()) {
                    Some("ActivationToken") => {
                        token = body.deserialize().ok().filter(|(i, _)| *i == id).map(|(_, t): (u32, String)| t).or(token.take());
                        continue;
                    }
                    Some("ActionInvoked") => match body.deserialize::<(u32, &str)>() {
                        Ok((i, CLICK)) if i == id => Answer::Click(token.take()),
                        Ok((i, number)) if i == id && number.parse::<usize>().is_ok() => Answer::Button(number.parse().unwrap_or_default(), token.take()),
                        _ => continue,
                    },
                    Some("NotificationClosed") if body.deserialize::<(u32, u32)>().is_ok_and(|(i, _)| i == id) => return Answer::Closed,
                    _ => continue,
                };
                let _ = answers.try_send(answer);
            }
            Answer::Gone
        };
        let gone = async {
            endings.next().await;
            Answer::Gone
        };
        let last = future::or(listen, gone).await;
        let _ = answers.try_send(last);
    }
}

impl Shown {
    /// Nothing if people don't want to see it.
    pub async fn new(bus: &Connection, event: &Event, words: Words) -> Result<Option<Self>> {
        let Some(message) = event.message(words) else { return Ok(None) };
        let signals = Signals::new(bus).await?;
        let reply = service::ask(bus, PLACE, "Notify", &message).await.context("nobody shows messages")?;
        let (id, server) = (reply.body().deserialize()?, reply.header().sender().context("nobody has answered")?.to_string());
        let (sender, answers) = async_channel::unbounded();
        let (here, over) = async_channel::bounded::<()>(1);
        // This doesn't wait for `answer`: messages can be open for days.
        bus.executor().spawn(future::or(signals.listen(reply, id, sender), async move {
            let _ = over.recv().await;
        }), "answers to a message").detach();
        Ok(Some(Self { bus: bus.clone(), server, id, answers, _here: here }))
    }

    /// Something else can be waited for at the same time.
    pub async fn answer(&mut self) -> Answer { self.answers.recv().await.unwrap_or(Answer::Gone) }

    /// Whether nobody has closed it, or clicked on something
    pub fn is_open(&self) -> bool { self.answers.is_empty() && !self.answers.is_closed() }

    /// Shows other words in the same place.
    pub async fn change(&self, event: &Event, words: Words) -> Result<()> {
        if let Some(mut message) = event.message(words) {
            message.1 = self.id;
            service::ask(&self.bus, [&self.server, PLACE[1], PLACE[2]], "Notify", &message).await?;
        }
        Ok(())
    }

    pub async fn close(self) -> Result<()> { Ok(service::tell(&self.bus, [&self.server, PLACE[1], PLACE[2]], "CloseNotification", &self.id).await?) }
}

/// What a message says, apart from what is in the file.
#[derive(Clone, Default)]
pub struct Words {
    /// If it is empty, the name of the program.
    pub title: String,
    pub text: String,
    /// If it is empty, the one from the file.
    pub icon: String,
    /// Texts on buttons. The first one is number 1.
    pub buttons: Vec<String>,
    /// What a click on the message itself does. Its text is for those who can't see the message.
    pub click: Option<String>,
    /// Until somebody closes it.
    pub stays: bool,
}

/// People can change in the settings what happens then. It counts from the next message on.
pub struct Event {
    program: String,
    name: String,
}

/// What the settings say about it
struct Rules<'a> {
    event: &'a Event,
    user: Config,
    built_in: Config,
}

fn first(all: [String; 3]) -> String { all.into_iter().find(|t| !t.is_empty()).unwrap_or_default() }

impl Rules<'_> {
    fn text(&self, group: &str, key: &str) -> String { self.user.translated(group, key).or_else(|| self.built_in.translated(group, key)).unwrap_or_default() }

    fn own(&self, key: &str) -> String { self.text(&format!("Event/{}", self.event.name), key) }

    fn has(&self, what: &str) -> bool { self.own("Action").split('|').any(|a| a == what) }

    fn caption(&self) -> String { first([self.text("Global", "Name"), self.text("Global", "Comment"), self.event.program.clone()]) }
}

impl Event {
    pub fn new(program: &str, name: &str) -> Self { Self { program: program.into(), name: name.into() } }

    fn rules(&self) -> Rules<'_> {
        let file = format!("{}.notifyrc", self.program);
        let mut folders = data_folders().into_iter().map(|f| f.join("knotifications6"));
        let first = folders.next().unwrap_or_default();
        Rules { event: self, user: Config::without_globals(&file), built_in: Config::at(&file, first, folders.collect(), false) }
    }

    /// The program's name for people
    pub fn caption(&self) -> String { self.rules().caption() }

    /// Nothing if people don't want to see it.
    pub fn message(&self, words: Words) -> Option<Message> {
        let rules = self.rules();
        if !rules.has("Popup") {
            return None;
        }
        let caption = rules.caption();
        let icon = if words.icon.is_empty() { first([rules.own("IconName"), rules.text("Global", "IconName"), self.program.clone()]) } else { words.icon };
        let title = if words.title.is_empty() { caption.clone() } else { words.title };
        let click = words.click.map(|text| [CLICK.into(), text]);
        let buttons = click.into_iter().chain((1..).zip(words.buttons).map(|(n, text)| [n.to_string(), text])).flatten().collect();
        let mut hints = HashMap::from([("x-kde-appname", self.program.clone().into()), ("x-kde-eventId", self.name.clone().into())]);
        let urgency = [("Low", 0), ("Normal", 1), ("High", 1), ("Critical", 2)].iter().find(|(name, _)| *name == rules.own("Urgency"));
        hints.extend(urgency.map(|(_, n)| ("urgency", Value::I32(*n))));
        Some((caption, 0, icon, title, words.text, buttons, hints, if words.stays { 0 } else { -1 }))
    }

    /// Plays it, if there is one. What comes back says when it is over.
    pub fn sound(&self) -> Option<Receiver<()>> {
        let (rules, shared) = (self.rules(), Config::open("kdeglobals"));
        let name = rules.own("Sound");
        if !rules.has("Sound") || name.is_empty() || !shared.get("Sounds", "Enable", true) {
            return None;
        }
        let theme = shared.get("Sounds", "Theme", "ocean".to_owned());
        let (sender, over) = async_channel::bounded(1);
        thread::spawn(move || {
            let player = Command::new("canberra-gtk-play").args(["--id", &name]).args(["--property", &format!("canberra.xdg-theme.name={theme}")]).stdin(Stdio::null()).status();
            if !player.as_ref().is_ok_and(|s| s.success()) {
                eprintln!("no sound: {player:?}");
            }
            let _ = sender.try_send(());
        });
        Some(over)
    }
}
