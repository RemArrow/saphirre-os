// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Modules that other packages bring along, like Plasma Vault's. They are written for Qt and run in a program of their own,
//! which only starts if there are any. Everybody still finds them at our name.
use crate::begin;
use anyhow::{Context, Result, ensure};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use async_lock::Mutex;
use futures_lite::StreamExt;
use saphirre_kde::mime::data_folders;
use saphirre_kde::service;
use serde::de::DeserializeOwned;
use serde::{Serialize, Serializer};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{env, fs, thread};
use zbus::message::{Body, Message, Type};
use zbus::zvariant::{self, DynamicType, Signature, Structure, StructureBuilder};
use zbus::{Connection, MatchRule};

const PROGRAM: &str = "guests";
const PATH: &str = "/guests";
const INTERFACE: &str = "org.saphirre.Guests";
const MODULES: &str = "kf6/kded";
/// After a crash, it only starts again if it has worked for some time.
const WORKS: Duration = Duration::from_secs(60);
const LIMIT: Duration = Duration::from_secs(5);

/// Whatever is in a message
pub enum Words<'a> {
    None,
    Some(Structure<'a>),
}

impl<'a> Words<'a> {
    /// `body` is that of `message`.
    pub fn of(message: &Message, body: &'a Body) -> zbus::Result<Self> {
        if *body.signature() == Signature::Unit {
            return Ok(Self::None);
        }
        let all: Structure = body.deserialize()?;
        // zbus makes no difference between two things, and one thing that has two parts.
        let is_one = written(message.data()).is_some_and(|s| s != body.signature().to_string_no_parens().as_bytes());
        Ok(Self::Some(if is_one { StructureBuilder::new().append_field(all.into()).build()? } else { all }))
    }
}

/// The signature of what is in a message, as it stands there
fn written(message: &[u8]) -> Option<&[u8]> {
    const FIELDS: usize = 16;
    const SIGNATURE: u8 = 8;
    let number = |at: usize| {
        let four = *message.get(at..)?.first_chunk()?;
        Some(if message.first() == Some(&b'l') { u32::from_le_bytes(four) } else { u32::from_be_bytes(four) } as usize)
    };
    let (mut at, end) = (FIELDS, FIELDS + number(FIELDS - 4)?);
    while at < end {
        // Its number, and what kind of thing it is: a text, a signature or a number
        let [field, 1, kind, 0] = *message.get(at..)?.first_chunk()? else { return None };
        at += 4;
        at += match kind {
            b'g' => {
                let len = usize::from(*message.get(at)?);
                if field == SIGNATURE {
                    return message.get(at + 1..at + 1 + len);
                }
                len + 2
            }
            b'u' => 4,
            b's' | b'o' => number(at)? + 5,
            _ => return None,
        };
        at = at.next_multiple_of(8);
    }
    None
}

impl Serialize for Words<'_> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::None => ().serialize(to),
            Self::Some(all) => all.serialize(to),
        }
    }
}

impl DynamicType for Words<'_> {
    fn signature(&self) -> Signature {
        match self {
            Self::None => Signature::Unit,
            Self::Some(all) => all.signature().clone(),
        }
    }
}

/// Gives a call to somebody else, and what comes back to the one who called. For `to`, we are the ones who call.
pub async fn pass_on(bus: &Connection, call: &Message, to: &str) -> Result<()> {
    let (header, body) = (call.header(), call.body());
    let (path, member) = (header.path().context("no path")?, header.member().context("no name")?);
    let reply = bus.call_method(Some(to), path, header.interface(), member, &Words::of(call, &body)?).await;
    if call.primary_header().flags().contains(zbus::message::Flags::NoReplyExpected) {
        return Ok(());
    }
    match reply {
        Ok(reply) => bus.reply(&header, &Words::of(&reply, &reply.body())?).await?,
        Err(zbus::Error::MethodError(name, text, _)) => bus.reply_error(&header, name, &text.unwrap_or_default()).await?,
        Err(e) => bus.reply_error(&header, "org.freedesktop.DBus.Error.Failed", &e.to_string()).await?,
    }
    Ok(())
}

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
        (Self { bus, ours, running: Arc::default(), crashed }, crashes)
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
            let mut lines = BufReader::new(out).lines().map_while(Result::ok);
            if let Some(line) = lines.next() {
                let _ = say.try_send(line);
            }
            drop(say);
            // What it has started can keep this open for longer than it lives.
            thread::spawn(move || lines.for_each(drop));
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
                    let signal = signal?;
                    let (header, body) = (signal.header(), signal.body());
                    if let (Some(path), Some(interface), Some(member)) = (header.path(), header.interface(), header.member()) {
                        bus.emit_signal(None::<&str>, path, interface, member, &Words::of(&signal, &body)?).await?;
                    }
                }
                Ok(())
            };
            futures_lite::future::or(tell, async { _ = ended.recv().await; Ok(()) }).await
        });
        *running = Some(Running { name: name.clone(), _stays: stays, over });
        Ok(name)
    }

    pub async fn ask<T: DeserializeOwned + zvariant::Type>(&self, method: &str, what: &(impl Serialize + DynamicType)) -> Result<T> {
        let name = self.start().await?;
        Ok(service::ask(&self.bus, [&name, PATH, INTERFACE], method, what).await?.body().deserialize()?)
    }

    /// Where to call it, if it's there now. `asked`: only because somebody wants to call it
    pub async fn load(&self, name: &str, asked: bool) -> Result<Option<String>> {
        Ok(if self.ask("load", &(name, asked)).await? { Some(self.start().await?) } else { None })
    }

    pub async fn loaded(&self) -> Vec<String> {
        if self.running.lock().await.as_ref().is_none_or(|r| r.over.is_closed()) {
            return Vec::new();
        }
        self.ask("loadedModules", &()).await.unwrap_or_default()
    }

    /// Runs what the settings say. Without anything to run, it ends.
    pub async fn look(&self) -> Result<()> {
        let (accounts, data) = (there(&plugins("kaccounts/daemonplugins"), &[]), data_folders());
        if there(&plugins(MODULES), &self.ours).iter().any(|n| !is_idle(n, &accounts, &data)) {
            self.ask::<()>("reconfigure", &()).await?;
        }
        if self.loaded().await.is_empty() {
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

    #[test]
    fn words_stay_the_same() {
        let call = |body: &Words| Message::method_call("/a", "b").unwrap().build(body).unwrap();
        let first = Message::method_call("/a", "b").unwrap().build(&(1u32, "x", vec![(true, zvariant::Value::from("y"))])).unwrap();
        let new = || Message::method_call("/a/bc", "b").unwrap().destination("org.a").unwrap();
        // One thing with two parts isn't the same as two things.
        let all = [first, new().build(&()).unwrap(), new().build(&((1u32, 2u32),)).unwrap(), new().build(&(1u32, 2u32)).unwrap(), new().build(&"x").unwrap(), new().build(&(("x",),)).unwrap(), new().build(&(("x",), 1u8)).unwrap()];
        let texts = all.each_ref().map(|m| written(m.data()).map(|s| String::from_utf8_lossy(s).into_owned()));
        assert_eq!(texts.each_ref().map(|t| t.as_deref()), [Some("usa(bv)"), None, Some("(uu)"), Some("uu"), Some("s"), Some("(s)"), Some("(s)y")]);
        for (message, text) in all.iter().zip(texts) {
            let body = message.body();
            let second = call(&Words::of(message, &body).unwrap());
            assert_eq!(written(second.data()).map(|s| String::from_utf8_lossy(s).into_owned()), text);
            assert_eq!((body.signature(), body.data().bytes()), (second.body().signature(), second.body().data().bytes()));
        }
    }
}
