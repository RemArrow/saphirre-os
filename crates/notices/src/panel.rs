// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The way to Plasma's panel, which shows popups, the history and jobs. The lists behind them only listen to the two
//! servers inside the panel itself, so everything goes there once more, under names that no program knows.
use crate::hint::Hint;
use crate::interfaces::{NOTICES, SERVER};
use crate::limits;
use crate::notice::Words;
use anyhow::Result;
use async_channel::{Receiver, Sender};
use futures_lite::{StreamExt, future};
use saphirre_kde::service::{self, Own};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use zbus::message::Type;
use zbus::{Connection, Message, MessageStream, Task, zvariant::OwnedObjectPath};

/// What the panel's server for notifications is called when ours has its usual name
pub const NAME: &str = "org.saphirre.panel.Notifications";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const VIEW: &str = "org.kde.JobViewV3";

/// The number of a notification for the panel, and what people have answered there
pub type Written = (u32, String);
/// No notification has this number.
pub const LAST: Written = (0, String::new());

/// A connection for one program. When the program ends, this one does, too, and then the panel does what is right: it
/// takes the buttons away, and says that jobs have died.
pub struct Link {
    bus: Own,
    _work: Task<()>,
}

impl Link {
    /// What people answer in a notification comes to whoever has sent it, and from here to `answers`.
    pub async fn new(bus: &Connection, answers: Sender<Written>) -> Result<Self> {
        let own = service::own_session().await?;
        let there = Connection::clone(&own);
        let work = bus.executor().spawn(async move {
            let mut all = MessageStream::from(&there);
            service::drive(&there, async {
                while let Some(message) = all.next().await {
                    let Ok(message) = message else { break };
                    let is_answer = message.message_type() == Type::Signal && message.header().member().is_some_and(|m| m == "NotificationReplied");
                    if let Ok(answer) = message.body().deserialize::<Written>() && is_answer {
                        let _ = answers.try_send(answer);
                    } else if message.message_type() == Type::MethodReturn && message.body().deserialize::<String>().is_ok() {
                        let _ = answers.try_send(LAST);
                    }
                }
            }).await;
        }, "a program for the panel");
        Ok(Self { bus: own, _work: work })
    }

    /// `LAST` comes to `answers` after everything that people have answered until now. What the panel tells everybody
    /// comes another way, and may be faster.
    pub async fn ask_for_last(&self) -> zbus::Result<()> {
        self.bus.send(&Message::method_call("/org/freedesktop/DBus", "GetId")?.destination("org.freedesktop.DBus")?.interface("org.freedesktop.DBus")?.build(&())?).await
    }
}

/// How many bytes of pictures wait for a panel that takes its time
#[derive(Clone, Default)]
pub struct Waiting(Rc<Cell<usize>>);

impl Waiting {
    /// Nothing if there are too many already
    pub fn add(&self, bytes: usize) -> Option<Load> {
        let all = self.0.get() + bytes;
        (all <= limits::PICTURES).then(|| {
            self.0.set(all);
            Load(self.clone(), bytes)
        })
    }
}

/// The part of one notification. It ends with it.
pub struct Load(Waiting, usize);

impl Drop for Load {
    fn drop(&mut self) { self.0.0.set(self.0.0.get() - self.1); }
}

pub enum Order {
    Notice { shown: u32, app: String, entry: String, words: Rc<Words>, _load: Load },
    Close(u32),
    /// Somebody doesn't want to be disturbed: who, and why
    Quiet(String, String),
    IsQuiet,
    Job(u32, (String, i32, BTreeMap<&'static str, Hint>)),
    News(u32, String, BTreeMap<&'static str, Hint>),
    End(String, u32, String),
}

pub struct Parcel {
    /// The panel on the bus
    pub to: String,
    pub link: Option<Rc<Link>>,
    pub order: Order,
}

/// What the panel says to some of the orders
pub enum Answer {
    IsQuiet(bool),
    /// Where it shows this job, if it does
    Job(u32, Option<String>),
    /// It can take more about this job.
    Ready(u32),
    /// It doesn't want this notification.
    Refused(u32),
}

/// One after the other, and the next one only when the panel is done. Nobody can flood it this way.
pub async fn deliver(bus: &Connection, parcels: Receiver<Parcel>, answers: Sender<Answer>) {
    while let Ok(Parcel { to, link, order }) = parcels.recv().await {
        let bus = link.as_ref().map_or(bus, |l| &l.bus);
        let done = match &order {
            Order::Notice { shown, app, entry, words, .. } => {
                let mut hints: BTreeMap<&str, &Hint> = words.hints.iter().map(|(k, v)| (&**k, v)).collect();
                let entry = Hint::from(&**entry);
                if entry != Hint::from("") {
                    hints.insert("desktop-entry", &entry);
                }
                // The panel would go on showing the picture of the one before with the same number.
                let nothing = Hint::from("");
                if !hints.values().any(|h| matches!(h, Hint::Picture(_))) && !hints.contains_key("image_path") {
                    hints.entry("image-path").or_insert(&nothing);
                }
                // Without a name, the panel would take ours.
                let app = if app.is_empty() { " " } else { app };
                service::ask(bus, [&to, NOTICES, NOTIFICATIONS], "Notify", &(app, shown, &words.icon, &words.title, &words.body, &words.buttons, hints, words.timeout)).await
            }
            Order::Close(shown) => service::ask(bus, [&to, NOTICES, NOTIFICATIONS], "CloseNotification", shown).await,
            Order::Quiet(who, why) => service::ask(bus, [&to, NOTICES, NOTIFICATIONS], "Inhibit", &(who, why, BTreeMap::<&str, Hint>::new())).await,
            Order::IsQuiet => service::ask(bus, [&to, NOTICES, "org.freedesktop.DBus.Properties"], "Get", &(NOTIFICATIONS, "Inhibited")).await,
            Order::Job(_, request) => service::ask(bus, [&to, SERVER, "org.kde.JobViewServerV2"], "requestView", request).await,
            Order::News(_, path, news) => service::ask(bus, [&to, path, VIEW], "update", news).await,
            Order::End(path, error, text) => service::ask(bus, [&to, path, VIEW], "terminate", &(error, text, BTreeMap::<&str, Hint>::new())).await,
        };
        let answer = match (order, &done) {
            (Order::IsQuiet, Ok(m)) => m.body().deserialize::<Hint>().ok().map(|h| Answer::IsQuiet(h.is_yes())),
            (Order::Job(id, _), _) => Some(Answer::Job(id, done.as_ref().ok().and_then(|m| Some(m.body().deserialize::<OwnedObjectPath>().ok()?.to_string())))),
            (Order::News(id, ..), _) => Some(Answer::Ready(id)),
            (Order::Notice { shown, .. }, Err(zbus::Error::MethodError(name, ..))) if name.starts_with(NOTIFICATIONS) => Some(Answer::Refused(shown)),
            _ => None,
        };
        if let Err(e) = done {
            eprintln!("the panel: {e}");
        }
        if let Some(answer) = answer {
            let _ = answers.try_send(answer);
        }
    }
    future::pending().await
}

/// A signal of the panel, in short
pub enum Said {
    Closed(u32, u32),
    Token(u32, String),
    Action(u32, String),
    IsQuiet(bool),
    /// Somebody wants something from a job: the path, and what
    Wish(String, String),
}

pub fn said(message: &Message) -> Option<Said> {
    let (header, body) = (message.header(), message.body());
    let member = header.member()?.as_str();
    if let Some(path) = header.path().filter(|p| p.starts_with("/org/kde/")) {
        return Some(Said::Wish(path.to_string(), member.into()));
    }
    Some(match member {
        "NotificationClosed" => body.deserialize().map(|(id, why)| Said::Closed(id, why)).ok()?,
        "ActivationToken" => body.deserialize().map(|(id, token)| Said::Token(id, token)).ok()?,
        "ActionInvoked" => body.deserialize().map(|(id, action)| Said::Action(id, action)).ok()?,
        "PropertiesChanged" => {
            let (_, new, _): (String, BTreeMap<String, Hint>, Vec<String>) = body.deserialize().ok()?;
            Said::IsQuiet(new.get("Inhibited")?.is_yes())
        }
        _ => return None,
    })
}
