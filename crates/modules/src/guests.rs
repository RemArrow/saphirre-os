// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Modules that other packages bring along, like Plasma Vault's. They are written for Qt and run in a program of their own,
//! which only starts if there are any. Everybody still finds them at our name.
use crate::begin;
use anyhow::{Context, Result, anyhow, ensure};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use async_lock::Mutex;
use futures_lite::StreamExt;
use saphirre_kde::gate::Content;
use saphirre_kde::mime::data_folders;
use saphirre_kde::service;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{env, fs, thread};
use zbus::message::Type;
use zbus::zvariant::{self, DynamicType};
use zbus::{Connection, MatchRule, Message};

const PROGRAM: &str = "guests";
const PATH: &str = "/guests";
const INTERFACE: &str = "org.saphirre.Guests";
const MODULES: &str = "kf6/kded";
/// After a crash, it only starts again if it has worked for some time.
const WORKS: Duration = Duration::from_secs(60);
const LIMIT: Duration = Duration::from_secs(5);

struct Running {
    name: String,
    /// It ends without this.
    _stays: ChildStdin,
    over: Receiver<()>,
}

#[derive(Clone)]
pub struct Guests {
    bus: Connection,
    ours: Vec<&'static str>,
    running: Arc<Mutex<Option<Running>>>,
    /// Nobody ends the program while somebody loads something into it.
    turn: Arc<Mutex<()>>,
    /// Hears of crashes.
    crashed: Sender<()>,
}

fn plugins(kind: &str) -> Vec<PathBuf> {
    let more = env::var_os("QT_PLUGIN_PATH").unwrap_or_default();
    let all: Vec<_> = env::split_paths(&more).filter(|p| p.is_absolute()).chain([PathBuf::from("/usr/lib/qt6/plugins")]).collect();
    all.into_iter().map(|p| p.join(kind)).collect()
}

/// KDE's module for online accounts only has plugins. The one that everybody has is for accounts with files, which none of
/// KDE's own accounts are.
fn is_idle(name: &str, plugins: &BTreeSet<String>, data: &[PathBuf]) -> bool {
    fn has_files(folder: &Path) -> bool {
        fs::read_dir(folder).into_iter().flatten().flatten().any(|f| {
            let path = f.path();
            if path.is_dir() { has_files(&path) } else { fs::read_to_string(&path).is_ok_and(|t| t.contains("dav-storage")) }
        })
    }
    name == "kded_accounts" && plugins.iter().all(|p| p == "kaccounts_kio_webdav_plugin") && !data.iter().any(|d| has_files(&d.join("accounts/services")))
}

fn there(folders: &[PathBuf], ours: &[&str]) -> BTreeSet<String> {
    let files = folders.iter().filter_map(|f| fs::read_dir(f).ok()).flatten().flatten().map(|f| f.path());
    files.filter(|f| f.extension() == Some(OsStr::new("so"))).filter_map(|f| Some(f.file_stem()?.to_str()?.to_owned())).filter(|n| !ours.contains(&&**n)).collect()
}

impl Guests {
    /// Also what comes when they have crashed. Then it's time to `look` again.
    pub fn new(bus: Connection, ours: Vec<&'static str>) -> (Self, Receiver<()>) {
        let (crashed, crashes) = async_channel::unbounded();
        (Self { bus, ours, running: Arc::default(), turn: Arc::default(), crashed }, crashes)
    }

    pub fn has(&self, name: &str) -> bool { there(&plugins(MODULES), &self.ours).contains(name) }

    /// Its name on the bus. Starts it if it isn't there.
    async fn start(&self) -> Result<String> {
        let mut running = self.running.lock().await;
        if let Some(it) = running.as_ref().filter(|r| !r.over.is_closed()) {
            return Ok(it.name.clone());
        }
        let program = env::current_exe()?.with_file_name(PROGRAM);
        let mut child = Command::new(program).args(&self.ours).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().context(PROGRAM)?;
        let (stays, out) = (child.stdin.take().context("no stdin")?, child.stdout.take().context("no stdout")?);
        let ((say, name), (end, over)) = (async_channel::bounded(1), async_channel::bounded::<()>(1));
        let (start, crashed) = (Instant::now(), self.crashed.clone());
        thread::spawn(move || {
            // After this line, it only writes into the journal.
            if let Some(Ok(line)) = BufReader::new(out).lines().next() {
                let _ = say.try_send(line);
            }
            drop(say);
            let end_state = child.wait();
            // Nobody has wanted that.
            if !end.is_closed() && let Ok(state) = end_state && !state.success() {
                eprintln!("the program for other modules ended with {state}");
                if start.elapsed() > WORKS {
                    let _ = crashed.try_send(());
                }
            }
            drop(end);
        });
        let name = futures_lite::future::or(async { name.recv().await.ok() }, async { Timer::after(service::SOON).await; None }).await.context("it doesn't start")?;
        ensure!(name.starts_with(':'), "it says {name}");
        // What they tell everybody, they tell in our name.
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(name.clone())?.path_namespace("/modules")?.build();
        let mut signals = service::listen(&self.bus, rule).await?;
        let (bus, ended) = (self.bus.clone(), over.clone());
        begin(&self.bus, "what guests say", async move {
            let tell = async {
                while let Some(signal) = signals.next().await {
                    // One that we don't understand doesn't end it.
                    if let Err(e) = say_again(&bus, signal).await {
                        eprintln!("a guest says something odd: {e}");
                    }
                }
                Err(anyhow!("the bus is gone"))
            };
            futures_lite::future::or(tell, async { _ = ended.recv().await; Ok(()) }).await
        });
        *running = Some(Running { name: name.clone(), _stays: stays, over });
        Ok(name)
    }

    pub async fn ask<T: DeserializeOwned + zvariant::Type>(&self, method: &str, what: &(impl Serialize + DynamicType)) -> Result<T> { self.ask_one(&self.start().await?, method, what).await }

    async fn ask_one<T: DeserializeOwned + zvariant::Type>(&self, name: &str, method: &str, what: &(impl Serialize + DynamicType)) -> Result<T> {
        Ok(service::ask(&self.bus, [name, PATH, INTERFACE], method, what).await?.body().deserialize()?)
    }

    /// Where to call it, if it's there now. `asked`: only because somebody wants to call it
    pub async fn load(&self, name: &str, asked: bool) -> Result<Option<String>> {
        let _turn = self.turn.lock().await;
        // After a crash, the next one doesn't have it.
        let program = self.start().await?;
        let is_loaded: bool = self.ask_one(&program, "load", &(name, asked)).await?;
        Ok(is_loaded.then_some(program))
    }

    async fn is_running(&self) -> bool { self.running.lock().await.as_ref().is_some_and(|r| !r.over.is_closed()) }

    pub async fn loaded(&self) -> Result<Vec<String>> { if self.is_running().await { self.ask("loadedModules", &()).await } else { Ok(Vec::new()) } }

    /// Runs what the settings say. Without anything to run, it ends.
    pub async fn look(&self) -> Result<()> {
        let (accounts, data) = (there(&plugins("kaccounts/daemonplugins"), &[]), data_folders());
        if self.is_running().await || there(&plugins(MODULES), &self.ours).iter().any(|n| !is_idle(n, &accounts, &data)) {
            self.ask::<()>("reconfigure", &()).await?;
        }
        // Nobody loads one between the question and the end. Before that, modules may call us while they start.
        let _turn = self.turn.lock().await;
        // Whoever doesn't answer may be busy.
        if self.loaded().await?.is_empty() {
            self.end().await;
        }
        Ok(())
    }

    pub async fn end(&self) {
        let Some(Running { over, _stays: stays, .. }) = self.running.lock().await.take() else { return };
        drop(stays);
        futures_lite::future::or(async { _ = over.recv().await }, async { _ = Timer::after(LIMIT).await }).await;
    }
}

async fn say_again(bus: &Connection, signal: zbus::Result<Message>) -> zbus::Result<()> {
    let signal = signal?;
    let (header, body) = (signal.header(), signal.body());
    if let (Some(path), Some(interface), Some(member)) = (header.path(), header.interface(), header.member()) {
        bus.emit_signal(None::<&str>, path, interface, member, &Content::of(&signal, &body)?).await?;
    }
    Ok(())
}

/// Where such modules are, for whoever wants to know when they change
pub fn folders() -> Vec<PathBuf> { plugins(MODULES) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_with_a_reason() {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name);
        fs::create_dir_all(path("accounts/services/kde")).unwrap();
        for file in ["appmenu.so", "plasmavault.so", "kded_accounts.so", "notes.txt"] {
            fs::write(path(file), "").unwrap();
        }
        let all = there(&[path(""), path("nothing")], &["appmenu"]);
        assert_eq!(all.iter().collect::<Vec<_>>(), ["kded_accounts", "plasmavault"]);
        let (usual, more) = (BTreeSet::from(["kaccounts_kio_webdav_plugin".to_owned()]), BTreeSet::from(["mail".to_owned()]));
        let data = [folder.path().to_owned()];
        fs::write(path("accounts/services/kde/a.service"), "<type>google-youtube</type>").unwrap();
        assert!(is_idle("kded_accounts", &usual, &data) && !is_idle("kded_accounts", &more, &data) && !is_idle("plasmavault", &usual, &data));
        fs::write(path("accounts/services/kde/b.service"), "<type>dav-storage</type>").unwrap();
        assert!(!is_idle("kded_accounts", &usual, &data));
    }
}
