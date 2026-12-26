// SPDX-FileCopyrightText: 1999-2000 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! The list of modules. Each can be started and stopped by itself: System Settings does that.
use anyhow::Result;
use async_channel::{Receiver, Sender};
use async_io::Timer;
use futures_lite::future::{self, Boxed};
use saphirre_kde::config::Config;
use std::collections::BTreeMap;
use std::process;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use zbus::{Connection, interface};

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
    /// Dropping it stops the module.
    stop: Sender<()>,
    over: Receiver<()>,
}

#[derive(Clone)]
pub struct Host {
    bus: Connection,
    modules: &'static [Module],
    /// We are here in place of KDE's daemon. Otherwise we only run what it leaves out.
    is_alone: bool,
    running: Arc<Mutex<BTreeMap<&'static str, Running>>>,
}

fn group(name: &str) -> String { format!("Module-{name}") }

impl Host {
    pub fn new(bus: Connection, modules: &'static [Module], is_alone: bool) -> Self { Self { bus, modules, is_alone, running: Arc::default() } }

    fn running(&self) -> MutexGuard<'_, BTreeMap<&'static str, Running>> {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        // What has failed can be started again.
        running.retain(|_, r| !r.over.is_closed());
        running
    }

    fn find(&self, name: &str) -> Option<&'static Module> { self.modules.iter().find(|m| m.name == name) }

    fn is_wanted(&self, module: &Module) -> bool {
        let autoload = |other| Config::open(FILE).get(&group(module.name), "autoload", other);
        if self.is_alone { autoload(module.autoload) } else { !autoload(true) }
    }

    /// One that fails doesn't take the others with it. What comes back closes when the module can be called.
    fn begin(&self, module: &'static Module) -> Receiver<()> {
        let (ready, is_ready) = async_channel::bounded(1);
        let mut running = self.running();
        if running.contains_key(module.name) {
            return is_ready;
        }
        let ((stop, stopped), (end, over)) = (async_channel::bounded::<()>(1), async_channel::bounded(1));
        running.insert(module.name, Running { stop, over });
        let bus = self.bus.clone();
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
            drop::<Sender<()>>(end);
        }, module.name).detach();
        is_ready
    }

    async fn end(&self, name: &str) -> bool {
        let Some(module) = self.running().remove(name) else { return false };
        drop(module.stop);
        let _ = module.over.recv().await;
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
        };
        future::or(over, async { _ = Timer::after(LIMIT).await }).await;
    }

    /// Runs what the settings say, and waits until all of it can be called.
    pub async fn look(&self) {
        let mut all = Vec::new();
        for module in self.modules {
            if self.is_wanted(module) {
                all.push((module.name, self.begin(module)));
            } else if !module.on_demand {
                self.end(module.name).await;
            }
        }
        for (name, ready) in all {
            if !is_ready(&ready).await {
                eprintln!("{name} takes very long to start");
            }
        }
    }
}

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
        let Some(module) = self.find(&module) else { return false };
        is_ready(&self.begin(module)).await && self.running().contains_key(module.name)
    }

    #[zbus(name = "unloadModule")]
    async fn unload_module(&self, module: String) -> bool { self.end(&module).await }

    #[zbus(name = "loadedModules")]
    fn loaded_modules(&self) -> Vec<&'static str> { self.running().keys().copied().collect() }

    #[zbus(name = "isModuleAutoloaded")]
    fn is_module_autoloaded(&self, module: String) -> bool { self.find(&module).is_some_and(|m| self.is_wanted(m)) }

    #[zbus(name = "isModuleLoadedOnDemand")]
    fn is_module_loaded_on_demand(&self, module: String) -> bool { self.find(&module).is_some_and(|m| m.on_demand) }

    #[zbus(name = "setModuleAutoloading")]
    fn set_module_autoloading(&self, module: String, autoload: bool) {
        if let Some(module) = self.find(&module) {
            let mut settings = Config::open(FILE);
            settings.set(&group(module.name), "autoload", &autoload);
            if let Err(e) = settings.save() {
                eprintln!("the settings for {}: {e:#}", module.name);
            }
        }
    }

    /// Programs say which windows they have, so that modules can ask over them. None of ours does.
    #[zbus(name = "registerWindowId")]
    fn register_window_id(&self, _window: i64) {}

    #[zbus(name = "unregisterWindowId")]
    fn unregister_window_id(&self, _window: i64) {}

    #[zbus(name = "reconfigure")]
    async fn reconfigure(&self) { self.look().await }

    #[zbus(name = "quit")]
    fn quit(&self) { process::exit(0) }
}
