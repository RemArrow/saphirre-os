// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's portal, which has all the windows: files, screens to share, permissions. It only runs while somebody needs it.
use crate::{PATH, REQUEST, SESSION};
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use async_lock::RwLock;
use futures_lite::{FutureExt, StreamExt, future};
use saphirre_kde::gate::{self, Content};
use saphirre_kde::service::{self, SYSTEMD};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use zbus::message::Type;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, Structure, Value};
use zbus::{Connection, MatchRule, Message};

pub const NAME: &str = "org.freedesktop.impl.portal.desktop.kde";
const UNIT: &str = "plasma-xdg-desktop-portal-kde.service";
/// How long it stays when nobody needs it. The next one to open a file doesn't have to wait for its start.
pub const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// Between the choice of a printer and the pages, it keeps in mind what has been chosen.
const PRINTING: Duration = Duration::from_secs(60 * 60);
/// Before the next try to close something
const AGAIN: Duration = Duration::from_millis(100);
/// More than it needs to end
const END: Duration = Duration::from_secs(10);

/// What we don't do ourselves, with all properties. The front half wants to know them when it starts.
pub const PARTS: [(&str, &[(&str, u32)]); 15] = [
    ("org.freedesktop.impl.portal.Access", &[]),
    ("org.freedesktop.impl.portal.Account", &[]),
    ("org.freedesktop.impl.portal.AppChooser", &[]),
    ("org.freedesktop.impl.portal.Clipboard", &[("version", 1)]),
    ("org.freedesktop.impl.portal.DynamicLauncher", &[("version", 1), ("SupportedLauncherTypes", 3)]),
    ("org.freedesktop.impl.portal.Email", &[]),
    ("org.freedesktop.impl.portal.FileChooser", &[]),
    ("org.freedesktop.impl.portal.GlobalShortcuts", &[("version", 2)]),
    ("org.freedesktop.impl.portal.InputCapture", &[("version", 2), ("SupportedCapabilities", 7)]),
    ("org.freedesktop.impl.portal.Print", &[]),
    ("org.freedesktop.impl.portal.RemoteDesktop", &[("version", 2), ("AvailableDeviceTypes", 7)]),
    ("org.freedesktop.impl.portal.ScreenCast", &[("version", 6), ("AvailableSourceTypes", 7), ("AvailableCursorModes", 7)]),
    ("org.freedesktop.impl.portal.Screenshot", &[("version", 2)]),
    ("org.freedesktop.impl.portal.Usb", &[("version", 1)]),
    ("org.freedesktop.impl.portal.Wallpaper", &[]),
];

pub fn part(interface: &str) -> Option<&'static [(&'static str, u32)]> { PARTS.iter().find(|(name, _)| *name == interface).map(|(_, all)| *all) }

struct State {
    is_there: bool,
    /// Questions without an answer
    requests: BTreeSet<String>,
    /// What it still looks after: screens that are shared, for example
    sessions: BTreeSet<String>,
    /// Nobody will miss it after this.
    until: Instant,
}

#[derive(Clone)]
pub struct Theirs {
    bus: Connection,
    state: Arc<Mutex<State>>,
    /// Whoever calls has this open. While it ends, nobody gets in.
    door: Arc<RwLock<()>>,
    began: Sender<()>,
    patience: Duration,
}

/// The request or the session that begins with this call
fn new(call: &Message, kind: &str) -> Option<String> {
    let body = call.body();
    let all: Structure = body.deserialize().ok()?;
    let paths = all.fields().iter().filter_map(|f| if let Value::ObjectPath(p) = f { Some(p.as_str()) } else { None });
    paths.take(2).find(|p| crate::kind(p) == Some(kind)).map(str::to_owned)
}

fn session(call: &Message) -> Option<String> { new(call, "session").filter(|_| call.header().member().is_some_and(|m| m.as_str().starts_with("CreateSession"))) }

/// Many answers begin with a number, and everything but 0 is a failure.
fn worked(reply: Option<&Message>) -> bool {
    let body = reply.map(Message::body);
    let first = body.as_ref().and_then(|b| b.deserialize::<Structure>().ok()).and_then(|all| all.into_fields().into_iter().next());
    body.is_some() && !matches!(first, Some(Value::U32(1..)))
}

impl Theirs {
    pub fn new(bus: &Connection, patience: Duration) -> (Self, Receiver<()>) {
        let (began, news) = async_channel::bounded(1);
        let state = State { is_there: false, requests: BTreeSet::new(), sessions: BTreeSet::new(), until: Instant::now() };
        (Self { bus: bus.clone(), state: Arc::new(Mutex::new(state)), door: Arc::default(), began, patience }, news)
    }

    fn state(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(PoisonError::into_inner) }

    pub fn is_there(&self) -> bool { self.state().is_there }

    fn needed_for(&self, time: Duration) {
        let mut state = self.state();
        state.until = state.until.max(Instant::now() + time);
    }

    /// It starts if it has to. Everything goes there in the order in which it came, and nobody waits for the answers.
    pub async fn call(&self, call: Message) {
        let me = self.clone();
        let request = new(&call, "request");
        self.state().requests.extend(request.clone());
        let mut work = async move {
            let _open = me.door.read().await;
            let session = session(&call);
            me.state().sessions.extend(session.clone());
            let header = call.header();
            let closed = header.path().filter(|_| header.interface().is_some_and(|i| i == SESSION) && header.member().is_some_and(|m| m == "Close"));
            me.needed_for(if call.header().member().is_some_and(|m| m.as_str() == "PreparePrint") { PRINTING } else { me.patience });
            let reply = gate::pass_on(&me.bus, &call, NAME).await.unwrap_or_else(|e| {
                eprintln!("a call is lost: {e:#}");
                None
            });
            if let Some(request) = request {
                me.state().requests.remove(&request);
            }
            let gone = closed.map(|p| p.to_string()).or(session.filter(|_| !worked(reply.as_ref())));
            if let Some(session) = gone {
                me.state().sessions.remove(&session);
            }
            me.needed_for(me.patience);
        }.boxed();
        if future::poll_once(&mut work).await.is_none() {
            self.bus.executor().spawn(work, "call").detach();
        }
    }

    /// Nobody wants an answer to this question any more. If it's that early, KDE's program doesn't know the question yet, and
    /// its window would stay. Says whether there is such a question.
    pub fn close(&self, request: &str) -> bool {
        if !self.state().requests.contains(request) {
            return false;
        }
        let (me, request) = (self.clone(), request.to_owned());
        let work = async move {
            while me.state().requests.contains(&request) {
                match me.bus.call_method(Some(NAME), &*request, Some(REQUEST), "Close", &()).await {
                    Err(zbus::Error::MethodError(..)) => Timer::after(AGAIN).await,
                    _ => return,
                };
            }
        };
        self.bus.executor().spawn(work, "close").detach();
        true
    }

    /// Should this program go on without a window? 0 is no, 1 is yes, and 2 is yes for now.
    pub async fn may_stay(&self, handle: &ObjectPath<'_>, program: &str, name: &str) -> Result<Message> {
        let _open = self.door.read().await;
        self.needed_for(self.patience);
        Ok(self.bus.call_method(Some(NAME), PATH, Some(crate::background::NAME), "NotifyBackground", &(handle, program, name)).await?)
    }

    /// What it says to everybody comes from us, too. Without what we say ourselves.
    pub async fn echo(&self) -> Result<()> {
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(NAME)?.path_namespace(PATH)?.build();
        let mut signals = service::listen(&self.bus, rule).await?;
        loop {
            let signal = signals.next().await.context("no bus")??;
            let (header, body) = (signal.header(), signal.body());
            let (Some(path), Some(interface), Some(member)) = (header.path(), header.interface(), header.member()) else { continue };
            let is_closed = interface == SESSION && member == "Closed";
            if is_closed {
                self.state().sessions.remove(path.as_str());
            }
            if is_closed || part(interface).is_some() {
                self.bus.emit_signal(None::<&str>, path, interface, member, &Content::of(&signal, &body)?).await?;
            }
        }
    }

    /// Ends it when nobody has needed it for a while.
    pub async fn look_after(&self, news: Receiver<()>) -> Result<()> {
        let mut owners = service::owners(&self.bus, &[(0, NAME)]).await?;
        let names = zbus::fdo::DBusProxy::new(&self.bus).await?;
        if names.name_has_owner(NAME.try_into()?).await? {
            self.came();
        }
        let watch = async {
            loop {
                let change = owners.next().await.context("no bus")?;
                if change.args()?.new_owner().is_some() { self.came() } else { self.went().await? }
            }
        };
        let end = async {
            loop {
                news.recv().await?;
                while self.is_there() {
                    let until = self.state().until;
                    if let Some(time) = until.checked_duration_since(Instant::now()) {
                        Timer::after(time).await;
                    } else {
                        self.end().await;
                        self.needed_for(self.patience);
                    }
                }
            }
        };
        future::or(watch, end).await
    }

    fn came(&self) {
        self.state().is_there = true;
        self.needed_for(self.patience);
        let _ = self.began.try_send(());
    }

    /// Whoever shared a screen wouldn't hear otherwise that it's over.
    async fn went(&self) -> Result<()> {
        let sessions = {
            let mut state = self.state();
            state.is_there = false;
            std::mem::take(&mut state.sessions)
        };
        for session in sessions {
            self.bus.emit_signal(None::<&str>, &*session, SESSION, "Closed", &()).await?;
        }
        Ok(())
    }

    async fn end(&self) {
        let Some(_closed) = self.door.try_write() else { return };
        if !self.state().sessions.is_empty() {
            return;
        }
        let job: zbus::Result<Message> = service::ask(&self.bus, SYSTEMD, "StopUnit", &(UNIT, "replace")).await;
        if let Err(e) = job.and_then(|j| j.body().deserialize::<OwnedObjectPath>().map(drop)) {
            eprintln!("KDE's portal can't be stopped: {e}");
            return;
        }
        let start = Instant::now();
        while self.is_there() && start.elapsed() < END {
            Timer::after(Duration::from_millis(20)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_begin_with_a_call() {
        let new = |member| Message::method_call(PATH, member).unwrap();
        let path = |p: &str| OwnedObjectPath::try_from(format!("{PATH}/{p}")).unwrap();
        let (request, own) = (path("request/1_2/a"), path("session/1_2/b"));
        assert_eq!(session(&new("CreateSession").build(&(&request, &own, "org.a")).unwrap()).as_deref(), Some(own.as_str()));
        assert_eq!(session(&new("CreateSession2").build(&(&own, "org.a")).unwrap()).as_deref(), Some(own.as_str()));
        assert_eq!(session(&new("Start").build(&(&request, &own, "org.a")).unwrap()), None);
        assert_eq!(session(&new("CreateSession").build(&()).unwrap()), None);
        let settings = std::collections::HashMap::from([("a", Value::from(1u32))]);
        assert!(worked(Some(&new("a").build(&(0u32, &settings)).unwrap())) && worked(Some(&new("a").build(&settings).unwrap())));
        assert!(!worked(Some(&new("a").build(&(2u32, &settings)).unwrap())) && !worked(None));
    }
}
