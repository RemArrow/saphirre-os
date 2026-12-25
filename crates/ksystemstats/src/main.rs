// SPDX-FileCopyrightText: 2019 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2020 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Numbers about the computer for the desktop, in place of KDE's ksystemstats. The service is org.kde.ksystemstats1.
mod bus;
mod chips;
mod cpu;
mod disk;
mod gpu;
mod hardware;
mod memory;
mod network;
mod power;
mod source;
mod system;
mod tree;
mod words;

use anyhow::{Result, bail};
use async_io::Timer;
use cpu::Cpus;
use disk::Disks;
use event_listener::Event;
use futures_lite::{StreamExt, future};
use gpu::Gpus;
use hardware::Hardware;
use memory::{Memory, Pressure};
use network::Networks;
use power::Batteries;
use saphirre_kde::service;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::env;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use system::System;
use tree::{Info, Tree};
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::message::{self, Header};
use zbus::names::{BusName, UniqueName};
use zbus::object_server::SignalEmitter;
use zbus::zvariant;
use zbus::{Connection, MatchRule, MessageStream, Task, interface};

const NAME: &str = "org.kde.ksystemstats1";
const PATH: &str = "/org/kde/ksystemstats1";
const FRAME: Duration = Duration::from_millis(500);
/// How long other services may take before we start without them.
const PATIENCE: Duration = Duration::from_secs(3);

type Values = Vec<(String, zvariant::Value<'static>)>;

#[derive(Default)]
struct Shared {
    tree: Tree,
    /// Each of them waits until a client is gone.
    clients: HashMap<String, Task<()>>,
}

#[derive(Clone, Default)]
struct State {
    shared: Arc<Mutex<Shared>>,
    /// Somebody wants something else than before.
    wishes: Arc<Event>,
    /// Nobody is left.
    alone: Arc<Event>,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Shared> { self.shared.lock().unwrap_or_else(PoisonError::into_inner) }

    /// Change what sensors there are.
    fn change(&self, work: impl FnOnce(&mut Tree)) {
        let mut shared = self.lock();
        work(&mut shared.tree);
        shared.tree.settle();
        self.wishes.notify(usize::MAX);
    }
}

struct Stats(State);

#[interface(name = "org.kde.ksystemstats1")]
impl Stats {
    #[zbus(name = "allSensors")]
    fn all_sensors(&self) -> BTreeMap<String, Info> { self.0.lock().tree.all() }

    #[zbus(name = "sensors")]
    fn sensors(&self, sensor_ids: Vec<String>) -> BTreeMap<String, Info> { self.0.lock().tree.infos(sensor_ids) }

    #[zbus(name = "sensorData")]
    fn sensor_data(&self, sensor_ids: Vec<String>) -> Values { self.0.lock().tree.values(sensor_ids) }

    #[zbus(name = "subscribe")]
    async fn subscribe(&self, sensor_ids: Vec<String>, #[zbus(header)] header: Header<'_>, #[zbus(connection)] bus: &Connection) -> zbus::fdo::Result<()> {
        let Some(sender) = header.sender() else { return Ok(()) };
        if !self.0.lock().clients.contains_key(sender.as_str()) {
            let gone = self.gone(bus, sender.to_string()).await?;
            self.0.lock().clients.entry(sender.to_string()).or_insert(gone);
        }
        self.0.lock().tree.subscribe(sender, sensor_ids);
        self.0.wishes.notify(usize::MAX);
        Ok(())
    }

    #[zbus(name = "unsubscribe")]
    fn unsubscribe(&self, sensor_ids: Vec<String>, #[zbus(header)] header: Header<'_>) {
        if let Some(sender) = header.sender() {
            self.0.lock().tree.unsubscribe(sender, &sensor_ids);
        }
    }

    #[zbus(signal, name = "newSensorData")]
    async fn new_sensor_data(emitter: &SignalEmitter<'_>, sensor_data: Values) -> zbus::Result<()>;
    #[zbus(signal, name = "sensorMetaDataChanged")]
    async fn sensor_meta_data_changed(emitter: &SignalEmitter<'_>, meta_data: BTreeMap<String, Info>) -> zbus::Result<()>;
    #[zbus(signal, name = "sensorAdded")]
    async fn sensor_added(emitter: &SignalEmitter<'_>, sensor_id: &str) -> zbus::Result<()>;
    #[zbus(signal, name = "sensorRemoved")]
    async fn sensor_removed(emitter: &SignalEmitter<'_>, sensor_id: &str) -> zbus::Result<()>;
}

impl Stats {
    async fn gone(&self, bus: &Connection, name: String) -> zbus::fdo::Result<Task<()>> {
        let rule = MatchRule::builder().msg_type(message::Type::Signal).sender("org.freedesktop.DBus")?.interface("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?.add_arg(name.as_str())?.arg(2, "")?.build();
        let mut changes = MessageStream::for_match_rule(rule, bus, None).await?;
        let state = self.0.clone();
        Ok(bus.executor().spawn(async move {
            changes.next().await;
            let mut shared = state.lock();
            shared.clients.remove(&name);
            if shared.tree.leave(&name) {
                state.alone.notify(usize::MAX);
            }
        }, "wait until a client is gone"))
    }
}

/// What the other services tell comes in later than the rest.
struct Parts {
    disks: Disks,
    networks: Networks,
    batteries: Batteries,
}

struct Daemon {
    bus: Connection,
    state: State,
    parts: RefCell<Parts>,
    /// How many of the other services haven't answered yet.
    waiting: Cell<usize>,
    ready: Event,
}

impl Daemon {
    fn change(&self, work: impl FnOnce(&mut Parts, &mut Tree)) { self.state.change(|tree| work(&mut self.parts.borrow_mut(), tree)); }

    fn answered(&self) {
        self.waiting.set(self.waiting.get().saturating_sub(1));
        self.ready.notify(usize::MAX);
    }

    /// Everything that other services know. Never ends.
    async fn ask(&self, system: &Connection, about: &System) {
        let disks = async {
            let mut changes = Disks::changes(system).await?;
            for first in std::iter::once(true).chain(std::iter::repeat(false)) {
                // An error means that it isn't running, and so there are no disks.
                let found = Disks::read(system).await.unwrap_or_default();
                self.change(|p, tree| p.disks.change(tree, &found));
                if first {
                    self.answered();
                }
                changes.next().await;
            }
            anyhow::Ok(())
        };
        let networks = async {
            let mut changes = Networks::changes(system).await?;
            for first in std::iter::once(true).chain(std::iter::repeat(false)) {
                let found = Networks::read(system).await.ok();
                self.change(|p, tree| p.networks.change(tree, found.as_ref()));
                if first {
                    self.answered();
                }
                if found.is_some() {
                    changes.next().await;
                } else {
                    // The kernel doesn't tell us.
                    future::or(changes.next(), async { _ = Timer::after(10 * FRAME).await }).await;
                }
            }
            anyhow::Ok(())
        };
        let batteries = async {
            let mut changes = Batteries::changes(system).await?;
            for first in std::iter::once(true).chain(std::iter::repeat(false)) {
                let found = Batteries::read(system).await.unwrap_or_default();
                self.change(|p, tree| p.batteries.update(tree, found));
                if first {
                    self.answered();
                }
                changes.next().await;
            }
            anyhow::Ok(())
        };
        let host = async {
            for (id, value) in about.ask_host(system).await.unwrap_or_default() {
                self.state.lock().tree.set(id, value);
            }
            self.answered();
            anyhow::Ok(())
        };
        let signals = async {
            loop {
                let (wishes, wanted) = (self.state.wishes.listen(), self.parts.borrow().networks.signals(&self.state.lock().tree));
                if wanted.is_empty() {
                    wishes.await;
                    continue;
                }
                for (id, access_point) in wanted {
                    if let Ok(strength) = Networks::strength(system, &access_point).await {
                        self.state.lock().tree.set(id, strength);
                    }
                }
                Timer::after(4 * FRAME).await;
            }
        };
        let forever = async |work: &mut (dyn Future<Output = Result<()>> + Unpin)| {
            if let Err(e) = work.await {
                eprintln!("Something is missing: {e:#}");
                self.answered();
            }
            future::pending::<()>().await;
        };
        let [mut disks, mut networks, mut batteries, mut host] = [disks.boxed_here(), networks.boxed_here(), batteries.boxed_here(), host.boxed_here()];
        future::or(future::or(forever(&mut disks), forever(&mut networks)), future::or(future::or(forever(&mut batteries), forever(&mut host)), signals)).await;
    }

    /// Measure what is wanted, and tell those who want it. Only an error ends it.
    async fn serve(&self, mut measure: impl FnMut(&mut Parts, &mut Tree) -> bool) -> Result<()> {
        let mut next = Instant::now() + FRAME;
        loop {
            // First everybody who wants to know what sensors there are.
            let news = self.state.lock().tree.news();
            let emitter = SignalEmitter::new(&self.bus, PATH)?;
            for (added, path) in news {
                if added { emitter.sensor_added(&path).await? } else { emitter.sensor_removed(&path).await? }
            }
            let (wishes, frames) = {
                let (wishes, tree) = (self.state.wishes.listen(), &mut self.state.lock().tree);
                let busy = measure(&mut self.parts.borrow_mut(), tree);
                ((!busy && tree.idle()).then_some(wishes), tree.frame())
            };
            for f in frames {
                let to = SignalEmitter::new(&self.bus, PATH)?.set_destination(BusName::Unique(UniqueName::try_from(f.client)?));
                if !f.infos.is_empty() {
                    to.sensor_meta_data_changed(f.infos).await?;
                }
                if !f.values.is_empty() {
                    to.new_sensor_data(f.values).await?;
                }
            }
            if let Some(wishes) = wishes {
                wishes.await;
                next = Instant::now();
            }
            // After a pause there is nothing to catch up on.
            next = (next + FRAME).max(Instant::now());
            Timer::at(next).await;
        }
    }
}

trait BoxedHere<'a>: Future + Sized + 'a {
    fn boxed_here(self) -> std::pin::Pin<Box<dyn Future<Output = Self::Output> + 'a>> { Box::pin(self) }
}

impl<'a, F: Future + 'a> BoxedHere<'a> for F {}

/// Take the name, or wait for it with `replace`. After that, wait until somebody else wants it.
async fn own(bus: &Connection, replace: bool) -> Result<impl Future<Output = ()> + use<>> {
    let rule = MatchRule::builder().msg_type(message::Type::Signal).sender("org.freedesktop.DBus")?.interface("org.freedesktop.DBus")?.member("NameLost")?.add_arg(NAME)?.build();
    let mut lost = MessageStream::for_match_rule(rule, bus, None).await?;
    let mut flags = RequestNameFlags::DoNotQueue | RequestNameFlags::AllowReplacement;
    if replace {
        flags |= RequestNameFlags::ReplaceExisting;
    }
    match bus.request_name_with_flags(NAME, flags).await {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
        Ok(_) | Err(zbus::Error::NameTaken) => bail!("ksystemstats is already running"),
        Err(e) => return Err(e.into()),
    }
    Ok(async move { drop(lost.next().await) })
}

async fn work(bus: &Connection, replace: bool, remain: bool) -> Result<()> {
    let state = State::default();
    let (parts, mut measure, about) = {
        let tree = &mut state.lock().tree;
        let chips = chips::chips();
        let (mut cpus, mut memory, mut pressure) = (Cpus::new(tree, &chips), Memory::new(tree), Pressure::new(tree));
        let (hardware, mut gpus, about) = (Hardware::new(tree, &chips), Gpus::new(tree, &chips), Rc::new(System::new(tree)));
        let parts = Parts { disks: Disks::new(tree), networks: Networks::new(tree), batteries: Batteries::new(tree) };
        let system = about.clone();
        let measure = move |parts: &mut Parts, tree: &mut Tree| {
            cpus.update(tree);
            memory.update(tree);
            pressure.update(tree);
            hardware.update(tree);
            gpus.update(tree);
            system.update(tree);
            parts.disks.update(tree);
            parts.networks.update(tree);
            gpus.busy()
        };
        (parts, measure, about)
    };
    bus.object_server().at(PATH, Stats(state.clone())).await?;
    let system = service::system().await.inspect_err(|e| eprintln!("No disks, networks and batteries: {e:#}")).ok();
    let daemon = Daemon { bus: bus.clone(), state: state.clone(), parts: RefCell::new(parts), waiting: Cell::new(4), ready: Event::new() };
    let ask = async {
        match &system {
            Some(system) => service::drive(system, daemon.ask(system, &about)).await,
            None => {
                daemon.change(|p, tree| p.networks.change(tree, None));
                daemon.waiting.set(0);
                daemon.ready.notify(usize::MAX);
            }
        }
        future::pending::<Result<()>>().await
    };
    let serve = async {
        let complete = async {
            while daemon.waiting.get() > 0 {
                daemon.ready.listen().await;
            }
        };
        future::or(complete, async { _ = Timer::after(PATIENCE).await }).await;
        {
            let mut shared = state.lock();
            let (tree, parts) = (&mut shared.tree, &mut daemon.parts.borrow_mut());
            // So that there is a value for whoever asks without waiting.
            tree.first = true;
            measure(parts, tree);
            tree.first = false;
            // And nothing to compare the next numbers with, which may come much later.
            measure(parts, tree);
            // These were there from the start, as far as others know.
            tree.news();
            tree.frame();
        }
        let alone = state.alone.listen();
        let lost = own(bus, replace).await?;
        let desktop = async {
            for (id, value) in about.ask_desktop(bus).await {
                state.lock().tree.set(id, value);
            }
            future::pending().await
        };
        let quit = async {
            alone.await;
            if remain {
                future::pending::<()>().await;
            }
            Ok(())
        };
        let lost = async {
            lost.await;
            Ok(())
        };
        future::or(future::or(lost, quit), future::or(desktop, daemon.serve(&mut measure))).await
    };
    future::or(serve, ask).await
}

fn main() -> Result<()> {
    let (mut replace, mut remain) = (false, false);
    for a in env::args().skip(1) {
        match &*a {
            "--replace" => replace = true,
            "--remain" => remain = true,
            _ => {
                println!("Usage: ksystemstats [--replace] [--remain]\n\n  --replace  take the place of the one that is running\n  --remain   stay when nobody is left who wants to know something");
                return if matches!(&*a, "-h" | "--help") { Ok(()) } else { bail!("unknown option {a}") };
            }
        }
    }
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus, replace, remain)).await
    })
}
