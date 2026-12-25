// SPDX-FileCopyrightText: 2005-2006 Olivier Goffart <ogoffart@kde.org>
// SPDX-FileCopyrightText: 2014-2015 Martin Klapetek <mklapetek@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! Tell people about something the way they chose in the settings: with a message, a sound, or not at all. What there is
//! to choose is in the `.notifyrc` file of each program.
use crate::config::Config;
use crate::mime::data_folders;
use crate::service::{self, Place};
use anyhow::{Context, Result};
use async_channel::Receiver;
use futures_lite::{StreamExt, future};
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::thread;
use zbus::message::Type;
use zbus::zvariant::Value;
use zbus::{Connection, MatchRule, MessageStream, fdo};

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

/// A message on the screen
pub struct Shown {
    bus: Connection,
    /// What the panel said when it got the message
    reply: zbus::Message,
    id: u32,
    signals: MessageStream,
    endings: fdo::NameOwnerChangedStream,
    token: Option<String>,
}

impl Shown {
    /// Nothing if people don't want to see it.
    pub async fn new(bus: &Connection, event: &Event, words: Words) -> Result<Option<Self>> {
        let Some(message) = event.message(words) else { return Ok(None) };
        let [name, path, interface] = PLACE;
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(name)?.path(path)?.interface(interface)?.build();
        let signals = MessageStream::for_match_rule(rule, bus, None).await?;
        let endings = fdo::DBusProxy::new(bus).await?.receive_name_owner_changed_with_args(&[(0, name), (2, "")]).await?;
        let reply = service::ask(bus, PLACE, "Notify", &message).await.context("nobody shows messages")?;
        let id = reply.body().deserialize()?;
        Ok(Some(Self { bus: bus.clone(), reply, id, signals, endings, token: None }))
    }

    /// Something else can be waited for at the same time.
    pub async fn answer(&mut self) -> Answer {
        let Self { reply, id, signals, endings, token, .. } = self;
        let answer = async {
            while let Some(Ok(signal)) = signals.next().await {
                let (header, body) = (signal.header(), signal.body());
                // After a restart, somebody else's message can have this number.
                if header.sender() != reply.header().sender() {
                    continue;
                }
                match header.member().map(|m| m.as_str()) {
                    Some("ActivationToken") => *token = body.deserialize().ok().filter(|(i, _)| i == id).map(|(_, t): (u32, String)| t).or(token.take()),
                    Some("ActionInvoked") => match body.deserialize::<(u32, &str)>() {
                        Ok((i, CLICK)) if i == *id => return Answer::Click(token.take()),
                        Ok((i, number)) if i == *id && number.parse::<usize>().is_ok() => return Answer::Button(number.parse().unwrap_or_default(), token.take()),
                        _ => {}
                    },
                    Some("NotificationClosed") if body.deserialize::<(u32, u32)>().is_ok_and(|(i, _)| i == *id) => return Answer::Closed,
                    _ => {}
                }
            }
            Answer::Gone
        };
        let gone = async {
            endings.next().await;
            Answer::Gone
        };
        future::or(answer, gone).await
    }

    /// Shows other words in the same place.
    pub async fn change(&self, event: &Event, words: Words) -> Result<()> {
        if let Some(mut message) = event.message(words) {
            message.1 = self.id;
            service::ask(&self.bus, PLACE, "Notify", &message).await?;
        }
        Ok(())
    }

    pub async fn close(self) -> Result<()> { Ok(service::tell(&self.bus, PLACE, "CloseNotification", &self.id).await?) }
}

/// What a message says, apart from what is in the file.
#[derive(Default)]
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

pub struct Event {
    user: Config,
    built_in: Config,
    program: String,
    name: String,
}

fn first(all: [String; 3]) -> String { all.into_iter().find(|t| !t.is_empty()).unwrap_or_default() }

impl Event {
    pub fn new(program: &str, name: &str) -> Self {
        let file = format!("{program}.notifyrc");
        let mut folders = data_folders().into_iter().map(|f| f.join("knotifications6"));
        let first = folders.next().unwrap_or_default();
        Self { user: Config::without_globals(&file), built_in: Config::at(&file, first, folders.collect(), false), program: program.into(), name: name.into() }
    }

    fn text(&self, group: &str, key: &str) -> String { self.user.translated(group, key).or_else(|| self.built_in.translated(group, key)).unwrap_or_default() }

    fn own(&self, key: &str) -> String { self.text(&format!("Event/{}", self.name), key) }

    fn has(&self, what: &str) -> bool { self.own("Action").split('|').any(|a| a == what) }

    /// The program's name for people
    pub fn caption(&self) -> String { first([self.text("Global", "Name"), self.text("Global", "Comment"), self.program.clone()]) }

    /// Nothing if people don't want to see it.
    pub fn message(&self, words: Words) -> Option<Message> {
        if !self.has("Popup") {
            return None;
        }
        let caption = self.caption();
        let icon = if words.icon.is_empty() { first([self.own("IconName"), self.text("Global", "IconName"), self.program.clone()]) } else { words.icon };
        let title = if words.title.is_empty() { caption.clone() } else { words.title };
        let click = words.click.map(|text| [CLICK.into(), text]);
        let buttons = click.into_iter().chain((1..).zip(words.buttons).map(|(n, text)| [n.to_string(), text])).flatten().collect();
        let mut hints = HashMap::from([("x-kde-appname", self.program.clone().into()), ("x-kde-eventId", self.name.clone().into())]);
        let urgency = [("Low", 0), ("Normal", 1), ("High", 1), ("Critical", 2)].iter().find(|(name, _)| *name == self.own("Urgency"));
        hints.extend(urgency.map(|(_, n)| ("urgency", Value::I32(*n))));
        Some((caption, 0, icon, title, words.text, buttons, hints, if words.stays { 0 } else { -1 }))
    }

    /// Plays it, if there is one. What comes back says when it is over.
    pub fn sound(&self) -> Option<Receiver<()>> {
        let shared = Config::open("kdeglobals");
        let name = self.own("Sound");
        if !self.has("Sound") || name.is_empty() || !shared.get("Sounds", "Enable", true) {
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
