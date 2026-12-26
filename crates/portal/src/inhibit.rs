// SPDX-FileCopyrightText: 2016 Red Hat Inc
// SPDX-FileCopyrightText: 2016 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Programs in a sandbox that don't want the computer to sleep or the screen to go dark, and those that want to know
//! whether the session is locked or about to end.
use crate::{PATH, REQUEST, SESSION, answer, properties, unknown};
use anyhow::Result;
use async_channel::Sender;
use async_io::Timer;
use saphirre_kde::service::{self, Place};
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;
use zbus::zvariant::{ObjectPath, Value};
use zbus::{Connection, Message, interface};

pub const NAME: &str = "org.freedesktop.impl.portal.Inhibit";
pub const VERSION: u32 = 3;
const AGENT: Place = ["org.kde.Solid.PowerManagement", "/org/kde/Solid/PowerManagement/PolicyAgent", "org.kde.Solid.PowerManagement.PolicyAgent"];
/// What programs want to prevent, and what the power service calls that
const LOGOUT: u32 = 1;
const POLICIES: [(u32, u32); 2] = [(4, 1), (8, 4)];
/// How long programs have to answer when the session is about to end
const PATIENCE: Duration = Duration::from_secs(1);
/// A program may say that it's ready just before its wish to stay arrives.
const LAST_WORDS: Duration = Duration::from_millis(100);

const SUCCESS: u32 = 0;
const ERROR: u32 = 2;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Running = 1,
    Asking = 2,
    Ending = 3,
}

pub enum News {
    Locked(bool),
    /// Somebody wants to know whether the session can end.
    Ask(Sender<bool>),
    /// It's time to answer, unless there has been another question since.
    Decide(u32),
    End,
}

/// For whoever ends the session. KDE has nobody who asks.
pub struct End(pub Sender<News>);

#[interface(name = "org.kde.SessionState")]
impl End {
    #[zbus(name = "queryCanEndSession")]
    async fn query_can_end_session(&self) -> bool {
        let (sender, answer) = async_channel::bounded(1);
        let _ = self.0.try_send(News::Ask(sender));
        answer.recv().await.unwrap_or(true)
    }

    #[zbus(name = "endSession")]
    fn end_session(&self) { _ = self.0.try_send(News::End); }
}

struct Blocker {
    blocks_logout: bool,
    /// Closed as soon as nobody has this.
    _stays: Sender<()>,
}

pub struct Inhibit {
    bus: Connection,
    own: Sender<News>,
    blockers: BTreeMap<String, Blocker>,
    /// Who wants to know about the session, and still has to answer
    monitors: BTreeMap<String, bool>,
    is_locked: bool,
    phase: Phase,
    question: u32,
    asked: Vec<Sender<bool>>,
}

impl Inhibit {
    pub fn new(bus: &Connection, own: Sender<News>) -> Self {
        Self { bus: bus.clone(), own, blockers: BTreeMap::new(), monitors: BTreeMap::new(), is_locked: false, phase: Phase::Running, question: 0, asked: Vec::new() }
    }

    pub fn has(&self, path: &str) -> bool { self.blockers.contains_key(path) || self.monitors.contains_key(path) }

    async fn tell(&self, monitor: &str) -> Result<()> {
        let state = HashMap::from([("screensaver-active", Value::from(self.is_locked)), ("session-state", (self.phase as u32).into())]);
        Ok(self.bus.emit_signal(None::<&str>, PATH, NAME, "StateChanged", &(ObjectPath::try_from(monitor)?, state)).await?)
    }

    async fn tell_all(&self) -> Result<()> {
        for monitor in self.monitors.keys() {
            self.tell(monitor).await?;
        }
        Ok(())
    }

    async fn go_on_in(&mut self, phase: Phase) -> Result<()> {
        self.phase = phase;
        self.tell_all().await
    }

    fn block(&mut self, handle: &str, program: String, flags: u32, reason: String) {
        let (stays, over) = async_channel::bounded(1);
        self.blockers.insert(handle.into(), Blocker { blocks_logout: flags & LOGOUT != 0, _stays: stays });
        let policies = POLICIES.iter().filter(|(theirs, _)| flags & theirs != 0).fold(0, |all, (_, ours)| all | ours);
        if policies == 0 {
            return;
        }
        let bus = self.bus.clone();
        let work = async move {
            let cookie: u32 = service::ask(&bus, AGENT, "AddInhibition", &(policies, program, reason)).await?.body().deserialize()?;
            let _: Result<(), _> = over.recv().await;
            service::ask(&bus, AGENT, "ReleaseInhibition", &cookie).await
        };
        self.bus.executor().spawn(async {
            if let Err(e) = work.await {
                eprintln!("a program can't keep the computer awake: {e}");
            }
        }, "keep awake").detach();
    }

    /// Calls come one after the other: a program can take something back right after it has asked for it.
    pub async fn call(&mut self, call: &Message) -> Result<()> {
        let (header, body) = (call.header(), call.body());
        match header.member().map(|m| m.as_str()) {
            Some("Inhibit") => {
                type What<'a> = (ObjectPath<'a>, String, &'a str, u32, HashMap<&'a str, Value<'a>>);
                let Ok((handle, program, _, flags, options)) = body.deserialize::<What>() else { return unknown(&self.bus, call).await };
                let reason = options.get("reason").and_then(|r| r.downcast_ref::<String>().ok()).unwrap_or_default();
                self.block(&handle, program, flags, reason);
                answer(&self.bus, call, &()).await
            }
            Some("CreateMonitor") => {
                let Ok((_, monitor, ..)) = body.deserialize::<(ObjectPath, ObjectPath, &str, &str)>() else { return unknown(&self.bus, call).await };
                if self.monitors.contains_key(monitor.as_str()) {
                    return answer(&self.bus, call, &ERROR).await;
                }
                self.monitors.insert(monitor.to_string(), false);
                // Nobody listens before they have the answer.
                answer(&self.bus, call, &SUCCESS).await?;
                self.tell(&monitor).await
            }
            Some("QueryEndResponse") => {
                let Ok(monitor) = body.deserialize::<ObjectPath>() else { return unknown(&self.bus, call).await };
                answer(&self.bus, call, &()).await?;
                self.answered(&monitor);
                Ok(())
            }
            _ => unknown(&self.bus, call).await,
        }
    }

    /// The same for something that has come from `call`
    pub async fn call_object(&mut self, call: &Message, path: &str) -> Result<()> {
        let header = call.header();
        match (header.interface().map(|i| i.as_str()), header.member().map(|m| m.as_str())) {
            (Some(REQUEST), Some("Close")) if self.blockers.remove(path).is_some() => answer(&self.bus, call, &()).await,
            (Some(SESSION), Some("Close")) if self.monitors.contains_key(path) => {
                self.bus.emit_signal(None::<&str>, path, SESSION, "Closed", &()).await?;
                answer(&self.bus, call, &()).await?;
                self.answered(path);
                self.monitors.remove(path);
                Ok(())
            }
            _ if self.monitors.contains_key(path) => properties(&self.bus, call, SESSION, &[("version", 2)]).await,
            _ => unknown(&self.bus, call).await,
        }
    }

    fn answered(&mut self, monitor: &str) {
        let Some(waits) = self.monitors.get_mut(monitor) else { return };
        if std::mem::take(waits) && !self.monitors.values().any(|waits| *waits) {
            self.decide_in(LAST_WORDS);
        }
    }

    fn decide_in(&self, time: Duration) {
        let (own, question) = (self.own.clone(), self.question);
        self.bus.executor().spawn(async move {
            Timer::after(time).await;
            let _ = own.try_send(News::Decide(question));
        }, "the end").detach();
    }

    pub async fn hear(&mut self, news: News) -> Result<()> {
        match news {
            News::Locked(is_locked) => {
                self.is_locked = is_locked;
                self.tell_all().await
            }
            News::Ask(sender) => {
                self.asked.push(sender);
                self.question += 1;
                self.monitors.values_mut().for_each(|waits| *waits = true);
                self.decide_in(if self.monitors.is_empty() { Duration::ZERO } else { PATIENCE });
                self.go_on_in(Phase::Asking).await
            }
            News::Decide(question) if question == self.question && !self.asked.is_empty() => {
                let can_end = !self.blockers.values().any(|b| b.blocks_logout);
                self.asked.drain(..).for_each(|a| _ = a.try_send(can_end));
                self.monitors.values_mut().for_each(|waits| *waits = false);
                // KDE's leaves them waiting for the end.
                if can_end { Ok(()) } else { self.go_on_in(Phase::Running).await }
            }
            News::Decide(_) => Ok(()),
            News::End => self.go_on_in(Phase::Ending).await,
        }
    }

    /// Whoever passes on the wishes of programs is gone, and nobody can take them back any more.
    pub fn forget(&mut self) {
        self.blockers.clear();
        self.monitors.clear();
    }
}

/// Whether the screen is locked now
pub async fn is_locked(bus: &Connection) -> bool {
    let place = ["org.freedesktop.ScreenSaver", "/ScreenSaver", "org.freedesktop.ScreenSaver"];
    service::ask(bus, place, "GetActive", &()).await.is_ok_and(|r| r.body().deserialize().unwrap_or(false))
}
