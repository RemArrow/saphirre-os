// SPDX-FileCopyrightText: 1999-2000 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! The list of modules. Each can be started and stopped by itself: System Settings does that.
use crate::gate::{self, Open};
use crate::guests::Guests;
use anyhow::Result;
use async_channel::{Receiver, Sender};
use async_io::Timer;
use futures_lite::future::{self, Boxed};
use saphirre_kde::config::Config;
use saphirre_kde::{gate as passing, service};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use zbus::{Connection, Message, interface};

/// kded6 still calls its file so.
const FILE: &str = "kded5rc";
const LIMIT: Duration = Duration::from_secs(5);

/// A module drops this as soon as others can call it.
pub type Ready = Sender<()>;

pub struct Module {
    pub name: &'static str,
    pub run: fn(Connection, Ready) -> Boxed<Result<()>>,
    /// Runs unless the settings say otherwise.
    pub autoload: bool,
    /// Programs may start it, whatever the settings say. So changed settings don't stop it.
    pub on_demand: bool,
}

impl Module {
    /// Only runs if the settings say so.
    pub const fn strict(self) -> Self { Self { on_demand: false, ..self } }

    /// Only runs once a program needs it.
    pub const fn waiting(self) -> Self { Self { autoload: false, ..self } }
}

struct Running {
    /// Closes when others can call it.
    ready: Receiver<()>,
    /// Dropping it stops the module.
    stop: Sender<()>,
    over: Receiver<()>,
}

#[derive(Clone)]
pub struct Host {
    bus: Connection,
    modules: &'static [Module],
    /// Those that can be called. `calls` for others wait until they can.
    open: Open,
    /// Not ours
    guests: Guests,
    running: Arc<Mutex<BTreeMap<&'static str, Running>>>,
}

fn group(name: &str) -> String { format!("Module-{name}") }

impl Host {
    pub fn new(bus: Connection, modules: &'static [Module], open: Open, guests: Guests) -> Self { Self { bus, modules, open, guests, running: Arc::default() } }

    fn running(&self) -> MutexGuard<'_, BTreeMap<&'static str, Running>> {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        // What has failed can be started again.
        running.retain(|_, r| !r.over.is_closed());
        running
    }

    fn find(&self, name: &str) -> Option<&'static Module> { self.modules.iter().find(|m| m.name == name) }

    /// What comes back closes when the module can be called.
    async fn begin(&self, module: &'static Module) -> Receiver<()> {
        loop {
            match self.begin_now(module) {
                Ok(ready) => return ready,
                Err(over) => _ = over.recv().await,
            }
        }
    }

    /// One that fails doesn't take the others with it. If it's just about to end, that comes back, because two of them at the
    /// same time would be in each other's way.
    fn begin_now(&self, module: &'static Module) -> Result<Receiver<()>, Receiver<()>> {
        let mut running = self.running();
        if let Some(it) = running.get(module.name) {
            return if it.stop.is_closed() { Err(it.over.clone()) } else { Ok(it.ready.clone()) };
        }
        let (ready, is_ready) = async_channel::bounded(1);
        let ((stop, stopped), (end, over)) = (async_channel::bounded::<()>(1), async_channel::bounded(1));
        running.insert(module.name, Running { ready: is_ready.clone(), stop, over });
        let (bus, open) = (self.bus.clone(), self.open.clone());
        self.bus.executor().spawn(async move {
            let work = async {
                (module.run)(bus, ready).await?;
                // It has nothing left to do, but nobody has stopped it.
                future::pending().await
            };
            let stopped = async {
                let _ = stopped.recv().await;
                Ok(())
            };
            if let Err::<(), anyhow::Error>(e) = future::or(work, stopped).await {
                eprintln!("{} doesn't work: {e:#}", module.name);
            }
            open.set(module.name, false);
            drop::<Sender<()>>(end);
        }, module.name).detach();
        Ok(is_ready)
    }

    /// Whether others can call it, sooner or later.
    async fn opens(&self, module: &'static Module, ready: &Receiver<()>) -> bool {
        let is_ready = is_ready(ready).await;
        if !is_ready {
            eprintln!("{} takes very long to start", module.name);
        }
        let running = self.running();
        // By now, it can have ended, and another one can have begun that isn't ready.
        let is_there = is_ready && running.get(module.name).is_some_and(|r| r.ready.same_channel(ready) && !r.stop.is_closed());
        if is_there {
            self.open.set(module.name, true);
        }
        is_there
    }

    /// Calls for modules that can't be called yet. Like KDE's daemon, this starts those that programs may start.
    pub async fn answer(self, calls: Receiver<Message>) {
        let mut lines = BTreeMap::<String, Sender<Message>>::new();
        while let Ok(call) = calls.recv().await {
            let Some(name) = call.header().path().and_then(|p| gate::module(p)).map(str::to_owned) else { continue };
            if self.find(&name).is_none() && !self.guests.has(&name) {
                self.refuse(&call, &name).await;
                continue;
            }
            // Each module gets them in the order in which they have come, whichever others take longer.
            let line = lines.entry(name).or_insert_with_key(|name| {
                let (line, calls) = async_channel::unbounded();
                let (me, name) = (self.clone(), name.clone());
                self.bus.executor().spawn(async move { me.answer_all(&name, calls).await }, "calls for a module").detach();
                line
            });
            let _ = line.try_send(call);
        }
    }

    async fn answer_all(&self, name: &str, calls: Receiver<Message>) {
        while let Ok(first) = calls.recv().await {
            let place = self.place(name).await;
            // If it takes long and then doesn't start, not each of them has to wait for that.
            for call in std::iter::once(first).chain(std::iter::from_fn(|| calls.try_recv().ok())) {
                match &place {
                    Ok(Some(place)) => self.pass_on(call, name, place).await,
                    Ok(None) => self.refuse(&call, name).await,
                    Err(e) => {
                        eprintln!("a call for {name}: {e:#}");
                        // Whoever has called must not wait for nothing.
                        let _ = passing::refuse(&self.bus, &call, "org.freedesktop.DBus.Error.Failed", &format!("{e:#}")).await;
                        self.open.answered(name);
                    }
                }
            }
        }
    }

    async fn refuse(&self, call: &Message, name: &str) {
        let why = call.header().path().map(|p| format!("No such object path '{p}'")).unwrap_or_default();
        let _ = passing::refuse(&self.bus, call, "org.freedesktop.DBus.Error.UnknownObject", &why).await;
        self.open.answered(name);
    }

    /// Whom to call for this module, once that is possible
    async fn place(&self, name: &str) -> Result<Option<String>> {
        let Some(module) = self.find(name) else { return self.guests.load(name, true).await };
        // The settings start and stop the strict ones, and nobody else.
        let ready = if module.on_demand { Some(self.begin(module).await) } else { self.running().get(name).map(|r| r.ready.clone()) };
        let Some(ready) = ready else { return Ok(None) };
        // This time it gets through.
        Ok(self.opens(module, &ready).await.then(|| self.bus.unique_name().map(ToString::to_string)).flatten())
    }

    /// It goes out before the next one. The answer can take longer.
    async fn pass_on(&self, call: Message, name: &str, place: &str) {
        let (bus, to) = (self.bus.clone(), place.to_owned());
        let is_ours = bus.unique_name().is_some_and(|n| n.as_str() == place);
        let mut rest = Box::pin(async move {
            if let Err(e) = passing::pass_on(&bus, &call, &to).await {
                eprintln!("a call doesn't get through: {e:#}");
                let _ = passing::refuse(&bus, &call, "org.freedesktop.DBus.Error.Failed", &format!("{e:#}")).await;
            }
        });
        if future::poll_once(&mut rest).await.is_none() {
            self.bus.executor().spawn(rest, "an answer").detach();
        }
        // Those for ourselves come back through the door.
        if !is_ours {
            self.open.answered(name);
        }
    }

    async fn end(&self, name: &str) -> bool {
        let Some(over) = self.running().get(name).map(|module| {
            module.stop.close();
            module.over.clone()
        }) else { return false };
        let _ = over.recv().await;
        // What others can call goes a bit later.
        service::gone(&self.bus).await;
        true
    }

    /// Not for good if one of them hangs
    pub async fn end_all(&self) {
        let all: Vec<_> = self.running().iter().map(|(name, r)| (*name, r.over.clone())).collect();
        self.running().values().for_each(|r| _ = r.stop.close());
        let over = async {
            for (_, over) in all {
                let _ = over.recv().await;
            }
            self.guests.end().await;
        };
        future::or(over, async { _ = Timer::after(LIMIT).await }).await;
    }

    /// Runs what the settings say, and waits until all of it can be called.
    pub async fn look(&self) {
        let mut all = Vec::new();
        for module in self.modules {
            if is_wanted(module) {
                all.push((module, self.begin(module).await));
            } else if !module.on_demand {
                self.end(module.name).await;
            }
        }
        for (module, ready) in all {
            self.opens(module, &ready).await;
        }
    }

    pub async fn look_for_guests(&self) {
        if let Err(e) = self.guests.look().await {
            eprintln!("modules from other packages don't work: {e:#}");
        }
    }

    async fn loaded_guests(&self) -> Vec<String> { self.guests.loaded().await.inspect_err(|e| eprintln!("modules from other packages: {e:#}")).unwrap_or_default() }

    /// `None` if there is no such module, or if it can't say.
    async fn ask_guest(&self, method: &str, name: &str) -> Option<bool> {
        if !self.guests.has(name) && !self.loaded_guests().await.iter().any(|n| n == name) {
            return None;
        }
        self.guests.ask(method, &name).await.inspect_err(|e| eprintln!("{method} {name}: {e:#}")).ok()
    }
}

fn is_wanted(module: &Module) -> bool { Config::open(FILE).get(&group(module.name), "autoload", module.autoload) }

async fn is_ready(ready: &Receiver<()>) -> bool {
    let is_ready = async {
        let _ = ready.recv().await;
        true
    };
    future::or(is_ready, async { Timer::after(LIMIT).await; false }).await
}

#[interface(name = "org.kde.kded6")]
impl Host {
    #[zbus(name = "loadModule")]
    async fn load_module(&self, module: String) -> bool {
        match self.find(&module) {
            Some(module) => self.opens(module, &self.begin(module).await).await,
            None if self.guests.has(&module) => self.guests.load(&module, false).await.inspect_err(|e| eprintln!("{module}: {e:#}")).is_ok_and(|p| p.is_some()),
            None => false,
        }
    }

    #[zbus(name = "unloadModule")]
    async fn unload_module(&self, module: String) -> bool {
        match self.find(&module) {
            Some(module) => self.end(module.name).await,
            None => self.loaded_guests().await.contains(&module) && self.ask_guest("unloadModule", &module).await == Some(true),
        }
    }

    #[zbus(name = "loadedModules")]
    async fn loaded_modules(&self) -> Vec<String> {
        let mut all: Vec<_> = self.running().keys().map(|n| (*n).to_owned()).collect();
        all.extend(self.loaded_guests().await);
        all.sort();
        all
    }

    #[zbus(name = "isModuleAutoloaded")]
    async fn is_module_autoloaded(&self, module: String) -> bool {
        match self.find(&module) {
            Some(module) => is_wanted(module),
            None => self.ask_guest("isModuleAutoloaded", &module).await == Some(true),
        }
    }

    #[zbus(name = "isModuleLoadedOnDemand")]
    async fn is_module_loaded_on_demand(&self, module: String) -> bool {
        match self.find(&module) {
            Some(module) => module.on_demand,
            None => self.ask_guest("isModuleLoadedOnDemand", &module).await == Some(true),
        }
    }

    #[zbus(name = "setModuleAutoloading")]
    async fn set_module_autoloading(&self, module: String, autoload: bool) {
        if self.find(&module).is_some() || self.guests.has(&module) {
            let mut settings = Config::open(FILE);
            settings.set(&group(&module), "autoload", &autoload);
            if let Err(e) = settings.saved().await {
                eprintln!("the settings for {module}: {e:#}");
            }
        }
    }

    /// Programs say which windows they have, so that modules can ask over them. None of ours does.
    #[zbus(name = "registerWindowId")]
    fn register_window_id(&self, _window: i64) {}

    #[zbus(name = "unregisterWindowId")]
    fn unregister_window_id(&self, _window: i64) {}

    #[zbus(name = "reconfigure")]
    async fn reconfigure(&self) {
        self.look().await;
        self.look_for_guests().await;
    }

    #[zbus(name = "quit")]
    fn quit(&self) { service::quit() }
}
