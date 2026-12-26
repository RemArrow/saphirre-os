// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shows in the panel how far something is.
use crate::service;
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use futures_lite::{StreamExt, future};
use std::collections::BTreeMap;
use std::time::Duration;
use zbus::message::Type;
use zbus::zvariant::{OwnedObjectPath, Value};
use zbus::{Connection, MatchRule};

const SERVER: &str = "org.kde.JobViewServer";
const VIEW: &str = "org.kde.JobViewV3";
/// It can be stopped.
const CAN_END: i32 = 1;

const POWER: service::Place = ["org.freedesktop.PowerManagement.Inhibit", "/org/freedesktop/PowerManagement/Inhibit", "org.freedesktop.PowerManagement.Inhibit"];
/// Most things are done before the computer could go to sleep.
const LONG: Duration = Duration::from_secs(10);

type State = BTreeMap<&'static str, Value<'static>>;

/// The panel that shows it, and where. The next panel gives the same places to others.
type View = (String, OwnedObjectPath);

pub struct Progress {
    bus: Connection,
    program: String,
    /// All that we have said, for a panel that starts later
    state: State,
    view: Option<View>,
    /// The panel will say here which one it is.
    asked: Option<Receiver<Option<View>>>,
    servers: service::Owners,
    signals: service::Signals,
    /// The computer may sleep again when this is gone.
    _awake: Sender<()>,
}

enum News {
    /// A panel has started or ended.
    Server(zbus::fdo::NameOwnerChanged),
    View(Option<View>),
    Signal(zbus::Result<zbus::Message>),
}

/// Keeps the computer awake, but only if it takes long.
fn stay_awake(bus: &Connection, program: String, reason: String) -> Sender<()> {
    let (sender, over) = async_channel::bounded::<()>(1);
    let (executor, bus) = (bus.executor().clone(), bus.clone());
    executor.spawn(async move {
        let short = async {
            let _ = over.recv().await;
            true
        };
        let long = async {
            Timer::after(LONG).await;
            false
        };
        if !future::or(short, long).await && let Err(e) = inhibit(&bus, &program, &reason, &over).await {
            eprintln!("the computer can go to sleep: {e}");
        }
    }, "staying awake").detach();
    sender
}

/// Until it's `over`. A service that starts again has forgotten it, and can give the same number to somebody else.
async fn inhibit(bus: &Connection, program: &str, reason: &str, over: &Receiver<()>) -> zbus::Result<()> {
    let mut owners = service::owners(bus, &[(0, POWER[0])]).await?;
    loop {
        let reply = service::ask(bus, POWER, "Inhibit", &(program, reason)).await.ok();
        let given = reply.as_ref().and_then(|r| Some((r.header().sender()?.to_string(), r.body().deserialize::<u32>().ok()?)));
        let other = async {
            loop {
                let Some(change) = owners.next().await else { future::pending().await };
                let new = change.args().ok().and_then(|a| a.new_owner().as_ref().map(ToString::to_string));
                if new.is_some() && new.as_ref() != given.as_ref().map(|(who, _)| who) {
                    return false;
                }
            }
        };
        if future::or(async { over.recv().await.is_err() }, other).await {
            let Some((who, number)) = given else { return Ok(()) };
            return service::tell(bus, [&who, POWER[1], POWER[2]], "UnInhibit", &number).await;
        }
    }
}

async fn terminate(bus: &Connection, (panel, view): &View, (number, text): (u32, String)) -> zbus::Result<()> {
    service::tell(bus, [panel, view.as_str(), VIEW], "terminate", &(number, text, State::new())).await
}

/// Nothing if this desktop doesn't have it
async fn request(bus: &Connection, program: &str, state: &State) -> Result<View> {
    let mut hints = copy(state)?;
    hints.insert("immediate", true.into());
    let reply = service::ask(bus, [SERVER, "/JobViewServer", "org.kde.JobViewServerV2"], "requestView", &(program, CAN_END, hints)).await?;
    Ok((reply.header().sender().context("nobody has answered")?.to_string(), reply.body().deserialize()?))
}

/// Which one it is, as soon as the panel has said it. It never does if it wasn't asked.
async fn answer(asked: Option<&Receiver<Option<View>>>) -> Option<View> {
    let Some(asked) = asked else { return future::pending().await };
    asked.recv().await.ok().flatten()
}

fn copy(state: &State) -> Result<State> { state.iter().map(|(k, v)| Ok((*k, v.try_clone()?))).collect() }

impl Progress {
    /// `program` is the name of a desktop file.
    pub async fn new(bus: &Connection, program: &str, state: State) -> Result<Self> {
        let servers = service::owners(bus, &[(0, SERVER)]).await?;
        let rule = MatchRule::builder().msg_type(Type::Signal).interface(VIEW)?.member("cancelRequested")?.build();
        let signals = service::listen(bus, rule).await?;
        let title = state.get("title").and_then(|t| t.downcast_ref::<&str>().ok()).unwrap_or(program).to_owned();
        let awake = stay_awake(bus, program.into(), title);
        let mut new = Self { bus: bus.clone(), program: program.into(), state, view: None, asked: None, servers, signals, _awake: awake };
        new.show()?;
        let view = answer(new.asked.as_ref()).await;
        new.begin(view).await;
        Ok(new)
    }

    /// It goes on asking when nobody waits for `stopped` any more. Otherwise, there would be one that nobody knows about.
    fn show(&mut self) -> Result<()> {
        let (sender, asked) = async_channel::bounded(1);
        let (bus, program, state) = (self.bus.clone(), self.program.clone(), copy(&self.state)?);
        self.bus.executor().spawn(async move {
            let view = request(&bus, &program, &state).await.ok();
            if let Err(e) = sender.send(view).await && let Some(view) = e.into_inner() {
                let _ = terminate(&bus, &view, Default::default()).await;
            }
        }, "asking for progress to be shown").detach();
        self.asked = Some(asked);
        Ok(())
    }

    async fn begin(&mut self, view: Option<View>) {
        (self.view, self.asked) = (view, None);
        // Something can have happened since we asked. And an older panel only takes it this way.
        let _ = self.update(&self.state).await;
    }

    async fn update(&self, state: &State) -> zbus::Result<()> {
        let Some((panel, view)) = &self.view else { return Ok(()) };
        service::tell(&self.bus, [panel, view.as_str(), VIEW], "update", state).await
    }

    pub async fn set(&mut self, changes: State) -> Result<()> {
        let new = copy(&changes)?;
        self.state.extend(new);
        Ok(self.update(&changes).await?)
    }

    /// Waits until somebody wants to stop it.
    pub async fn stopped(&mut self) -> Result<()> {
        loop {
            let answer = async { Some(News::View(answer(self.asked.as_ref()).await)) };
            let server = async { self.servers.next().await.map(News::Server) };
            let signal = async { self.signals.next().await.map(News::Signal) };
            match future::or(server, future::or(answer, signal)).await.context("the bus is gone")? {
                News::View(view) => self.begin(view).await,
                News::Server(change) => {
                    let new = change.args()?.new_owner().as_ref().map(ToString::to_string);
                    if new.is_some() && new.as_ref() == self.view.as_ref().map(|(panel, _)| panel) {
                        continue;
                    }
                    (self.view, self.asked) = (None, None);
                    if new.is_some() {
                        self.show()?;
                    }
                }
                News::Signal(message) => {
                    let message = message?;
                    let header = message.header();
                    let is = |(panel, view): &View| header.sender().is_some_and(|s| s.as_str() == panel) && header.path().is_some_and(|p| p.as_str() == view.as_str());
                    if self.view.as_ref().is_some_and(is) {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// With a number and a text if it went wrong
    pub async fn end(mut self, error: Option<(u32, String)>) -> Result<()> {
        if self.asked.is_some() {
            let view = answer(self.asked.as_ref()).await;
            self.begin(view).await;
        }
        let Some(view) = self.view.take() else { return Ok(()) };
        Ok(terminate(&self.bus, &view, error.unwrap_or_default()).await?)
    }
}

/// Nobody has said how it ended.
impl Drop for Progress {
    fn drop(&mut self) {
        if let Some(view) = self.view.take() {
            let bus = self.bus.clone();
            self.bus.executor().spawn(async move { _ = terminate(&bus, &view, Default::default()).await }, "the end of progress").detach();
        }
    }
}
