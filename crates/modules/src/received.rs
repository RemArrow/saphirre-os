// SPDX-FileCopyrightText: 2010-2012 Alejandro Fiestas Olivares <afiestas@kde.org>
// SPDX-FileCopyrightText: 2010-2011 UFO Coders <info@ufocoders.com>
// SPDX-FileCopyrightText: 2013-2015 David Rosca <nowrep@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Files that come over Bluetooth, and looking at those on a phone. The service "obexd" moves them.
use crate::bluetooth::{Bluetooth, End, SignUp, Step, preferred_target, question, texts};
use crate::host::Ready;
use crate::locked;
use anyhow::{Context, Result, bail};
use async_channel::{Receiver, Sender};
use futures_lite::{StreamExt, future, stream};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use rustix::io::Errno;
use saphirre_kde::bus::{self, Properties, Tree};
use saphirre_kde::config::Config;
use saphirre_kde::notify::Words;
use saphirre_kde::progress::Progress;
use saphirre_kde::service::{self, Offer, Place};
use saphirre_kde::text::{fill, html};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::message::Type;
use zbus::names::OwnedUniqueName;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, Value};
use zbus::{DBusError, MatchRule, Message, interface};

const OBEX: &str = "org.bluez.obex";
const PLACE: &str = "/org/bluez/obex";
const TRANSFER: &str = "org.bluez.obex.Transfer1";
const SESSION: &str = "org.bluez.obex.Session1";
const AGENTS: Place = [OBEX, PLACE, "org.bluez.obex.AgentManager1"];
const DAEMON: Place = ["org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus"];
const AGENT: &str = "/modules/bluedevil/ObexAgent";
/// It takes its name before its objects are there, and doesn't say when they are.
const PAUSE: Duration = Duration::from_millis(500);
/// Somebody who sends many files is only asked once.
const TOGETHER: Duration = Duration::from_secs(2);
/// What KDE calls these
const STOPPED: u32 = 1;
const FAILED: u32 = 100;

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.bluez.obex.Error")]
enum No {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
    Canceled(String),
}

fn canceled() -> No { No::Canceled("Canceled".into()) }

/// When a file from a device was last complete, by address
type Last = Arc<Mutex<BTreeMap<String, Instant>>>;

struct File {
    bluetooth: Bluetooth,
    last: Last,
    path: String,
    name: String,
    size: u64,
    /// The name of the device, or at least its address
    from: String,
    /// Only if we know it
    address: Option<String>,
    trusted: bool,
}

/// Others decide what a file is called, but not where it goes.
fn plain(name: &str) -> String {
    let last = name.rsplit(['/', '\0']).next().unwrap_or_default();
    if matches!(last, "" | "." | "..") { "bluetooth".into() } else { last.into() }
}

fn folder(config: &Config) -> String {
    config.text("General", "saveUrl").filter(|t| !t.is_empty()).unwrap_or_else(|| downloads().to_string_lossy().into_owned()).trim_end_matches('/').into()
}

/// The user's folder for downloads, as xdg-user-dirs says
fn downloads() -> PathBuf {
    let home = env::home_dir().unwrap_or_default();
    let all = fs::read_to_string(saphirre_kde::config::user_folder().join("user-dirs.dirs")).unwrap_or_default();
    let found = all.lines().rev().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR=")).map(|v| v.trim().trim_matches('"').to_owned());
    match found.as_deref().map(|v| (v.strip_prefix("$HOME"), v)) {
        Some((Some(inside), _)) => home.join(inside.trim_start_matches('/')),
        Some((None, whole)) if whole.starts_with('/') => whole.into(),
        _ => home.join("Downloads"),
    }
}

/// A folder on this computer, if it is one
fn local(folder: &str) -> Option<PathBuf> {
    if folder.starts_with('/') { Some(folder.into()) } else { Some(decoded(folder.strip_prefix("file://")?).into()) }
}

/// Addresses have special characters as `%` and two digits.
fn decoded(address: &str) -> String {
    let (mut out, mut rest) = (Vec::new(), address.as_bytes());
    while let [first, after @ ..] = rest {
        let code = after.get(..2).filter(|_| *first == b'%').and_then(|c| u8::from_str_radix(str::from_utf8(c).ok()?, 16).ok());
        out.push(code.unwrap_or(*first));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Another name, if there is something with this one already
fn numbered(name: &str, number: u32) -> String {
    let start = name.len() - name.trim_start_matches('.').len();
    let dot = name[start..].find('.').map_or(name.len(), |d| start + d);
    if number == 0 { name.into() } else { format!("{} ({number}){}", &name[..dot], &name[dot..]) }
}

/// Never over another file. Says where it is.
fn store(from: &Path, folder: &Path, name: &str) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    for number in 0..1000 {
        let to = folder.join(numbered(name, number));
        match renameat_with(CWD, from, CWD, &to, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(to),
            Err(Errno::EXIST) => {}
            Err(_) => {
                // On another disk, or that one can't do it.
                match fs::File::options().write(true).create_new(true).open(&to) {
                    Ok(mut file) => {
                        let done = fs::File::open(from).and_then(|mut f| std::io::copy(&mut f, &mut file));
                        if done.is_err() {
                            let _ = fs::remove_file(&to);
                        }
                        done?;
                        let _ = fs::remove_file(from);
                        return Ok(to);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
    bail!("there are too many of these already")
}

/// Where it goes until it is complete. Two with the same name can come at once, so each of them has a folder.
fn waiting_place(name: &str) -> Result<PathBuf> {
    let cache = env::var_os("XDG_CACHE_HOME").filter(|c| !c.is_empty()).map_or_else(|| env::home_dir().unwrap_or_default().join(".cache"), PathBuf::from).join("obexd");
    fs::create_dir_all(&cache)?;
    Ok(tempfile::Builder::new().prefix("").tempdir_in(cache)?.keep().join(name))
}

/// How fast it is
struct Speed {
    since: Instant,
    bytes: u64,
}

impl Speed {
    fn at(&mut self, bytes: u64) -> Option<u64> {
        let time = self.since.elapsed();
        if time < Duration::from_secs(1) {
            return None;
        }
        let speed = (bytes.saturating_sub(self.bytes) as f64 / time.as_secs_f64()) as u64;
        *self = Self { since: Instant::now(), bytes };
        Some(speed)
    }
}

enum Outcome {
    Complete,
    Failed,
    Stopped,
}

impl File {
    async fn is_welcome(&self, end: Receiver<()>, news: &mut News) -> bool {
        let is_next = |address| locked(&self.last).get(address).is_some_and(|t| t.elapsed() < TOGETHER);
        let all = Config::open("bluedevilreceiverrc").get("General", "autoAccept", 0i32);
        // What we don't know at all always needs a yes.
        if self.address.as_ref().is_some_and(|a| is_next(a) || all == 2 || all == 1 && self.trusted) {
            return true;
        }
        let texts = texts();
        let words = Words {
            title: fill(&texts.get("%1 is the name of a Bluetooth device", "Incoming file from device “%1”"), &[&html(&self.from)]),
            text: fill(&texts.get("Show a notification asking to authorize or deny an incoming file transfer to this computer from a Bluetooth device.", "%1 is sending you the file %2"), &[&html(&self.from), &html(&self.name)]),
            buttons: vec![
                texts.get("Button to accept the incoming file transfer and download it in the default download directory", "Accept"),
                texts.get("Deny the incoming file transfer", "Cancel"),
            ],
            stays: true,
            ..Words::default()
        };
        let mine = End::default();
        let answer = question(&self.bluetooth.session, mine.next(), "IncomingFile", words);
        // The other one may not want to any more.
        let gone = async {
            let over = async { while status(news).await.is_some_and(|(s, _)| s.as_deref() != Some("error")) {} };
            future::or(over, async { _ = end.recv().await }).await;
            // The question goes away, and then it has an answer.
            mine.now();
            future::pending().await
        };
        future::or(answer, gone).await.is_some_and(|(which, _)| which == 1)
    }

    async fn show(&self, target: &str) -> Result<Progress> {
        let texts = texts();
        let state = BTreeMap::from([
            ("title", texts.get("@title job", "Receiving file").into()),
            ("descriptionLabel1", texts.get("File transfer origin", "From").into()),
            ("descriptionValue1", self.from.clone().into()),
            ("descriptionLabel2", texts.get("File transfer destination", "To").into()),
            ("descriptionValue2", target.to_owned().into()),
            ("destUrl", "".into()),
            ("totalFiles", 1u64.into()),
        ]);
        Progress::new(&self.bluetooth.session, "org.kde.bluedevilsendfile", state).await
    }

    /// Until it is here, or won't come any more
    async fn follow(&self, view: &mut Progress, news: &mut News) -> Result<Outcome> {
        let mut speed = Speed { since: Instant::now(), bytes: 0 };
        loop {
            let step = async { status(news).await.context("the service is gone").map(Some) };
            let stopped = async { view.stopped().await.map(|()| None) };
            let Some((status, bytes)) = future::or(step, stopped).await? else {
                let _ = service::ask(&self.bluetooth.session, [OBEX, &self.path, TRANSFER], "Cancel", &()).await;
                return Ok(Outcome::Stopped);
            };
            if let Some(bytes) = bytes {
                let mut state = BTreeMap::from([("processedBytes", Value::from(bytes))]);
                state.extend(speed.at(bytes).map(|s| ("speed", s.into())));
                if self.size > 0 {
                    state.insert("percent", ((bytes as f64 * 100. / self.size as f64) as u32).into());
                }
                view.set(state).await?;
            }
            match status.as_deref() {
                Some("active") => view.set(BTreeMap::from([("totalBytes", self.size.into())])).await?,
                Some("complete") => return Ok(Outcome::Complete),
                Some("error") => return Ok(Outcome::Failed),
                _ => {}
            }
        }
    }

    /// `answer` tells obexd where to put it, or if nobody wants it, nothing.
    async fn receive(self, end: Receiver<()>, mut news: News, answer: Sender<String>) -> Result<()> {
        if !self.is_welcome(end, &mut news).await {
            return Ok(());
        }
        let (config, name) = (Config::open("bluedevilreceiverrc"), plain(&self.name));
        let folder = folder(&config);
        let target = local(&folder);
        let shown = target.as_ref().map_or_else(|| format!("{folder}/{name}"), |t| t.join(&name).to_string_lossy().into_owned());
        let place = waiting_place(&name)?;
        let mut view = self.show(&shown).await?;
        answer.send(place.to_string_lossy().into_owned()).await?;
        let how = self.follow(&mut view, &mut news).await;
        let texts = texts();
        let error = match how {
            Ok(Outcome::Complete) => {
                let from = place.clone();
                let stored = blocking::unblock(move || match target {
                    Some(folder) => Ok(Some(store(&from, &folder, &name)?.to_string_lossy().into_owned())),
                    None => {
                        let status = Command::new("kioclient").args(["--noninteractive", "move"]).arg(&from).arg(format!("{folder}/{name}")).stdin(Stdio::null()).status()?;
                        anyhow::ensure!(status.success(), "kioclient can't move it");
                        anyhow::Ok(None)
                    }
                }).await;
                let mut state = BTreeMap::from([("processedFiles", Value::from(1u64))]);
                if let Ok(Some(place)) = &stored {
                    state.insert("descriptionValue2", place.clone().into());
                }
                view.set(state).await?;
                stored.err().map(|e| {
                    eprintln!("{} stays where it is: {e:#}", place.display());
                    (FAILED, texts.get("", "Saving file failed"))
                })
            }
            Ok(Outcome::Stopped) => Some((STOPPED, String::new())),
            Ok(Outcome::Failed) | Err(_) => Some((FAILED, texts.get("", "Bluetooth transfer failed"))),
        };
        // Only if nothing is left in it
        if let Some(folder) = place.parent() {
            let _ = fs::remove_dir(folder);
        }
        if let Some(address) = &self.address {
            let mut last = locked(&self.last);
            if error.is_none() { last.insert(address.clone(), Instant::now()) } else { last.remove(address) };
        }
        view.end(error).await
    }
}

/// What obexd says about it. An error means that obexd has gone.
type News = stream::Boxed<zbus::Result<Message>>;

/// What it says about itself next: its status, and how much is there
async fn status(news: &mut News) -> Option<(Option<String>, Option<u64>)> {
    loop {
        let Ok((_, changes, _)) = news.next().await?.ok()?.body().deserialize::<(String, Properties, Vec<String>)>() else { continue };
        let status = Some(bus::text(&changes, "Status")).filter(|s| !s.is_empty());
        let bytes = changes.contains_key("Transferred").then(|| bus::number(&changes, "Transferred") as u64);
        return Some((status, bytes));
    }
}

/// Obexd asks us through this whether we want a file.
struct Agent {
    bluetooth: Bluetooth,
    last: Last,
    end: End,
}

#[interface(name = "org.bluez.obex.Agent1")]
impl Agent {
    async fn authorize_push(&self, transfer: OwnedObjectPath) -> Result<String, No> {
        let (session, path) = (&self.bluetooth.session, transfer.as_str().to_owned());
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(OBEX)?.path(path.clone())?.interface("org.freedesktop.DBus.Properties")?.member("PropertiesChanged")?.arg(0, TRANSFER)?.build();
        let end = service::owners(session, &[(0, OBEX), (2, "")]).await?.map(|_| Err(zbus::Error::Failure("obexd is gone".into())));
        let news = stream::or(service::listen(session, rule).await?, end).boxed();
        let about = bus::properties(session, OBEX, &path, TRANSFER).await.map_err(|_| canceled())?;
        let parent = path.rsplit_once('/').map_or("/", |(parent, _)| parent);
        let ends = bus::properties(session, OBEX, parent, SESSION).await.map_err(|_| canceled())?;
        let from = bus::text(&ends, "Destination");
        let device = self.bluetooth.sender(&bus::text(&ends, "Source"), &from);
        let file = File {
            bluetooth: self.bluetooth.clone(),
            last: self.last.clone(),
            name: bus::text(&about, "Name"),
            size: bus::number(&about, "Size") as u64,
            address: device.is_some().then(|| from.clone()),
            trusted: device.as_ref().is_some_and(|d| bus::yes(d, "Trusted")),
            from: device.map(|d| bus::text(&d, "Alias")).unwrap_or(from),
            path,
        };
        let (sender, answer) = async_channel::bounded(1);
        crate::begin(session, "receiving a file", file.receive(self.end.next(), news, sender));
        answer.recv().await.map_err(|_| No::Rejected("Rejected".into()))
    }

    fn cancel(&self) { self.end.now(); }

    fn release(&self) {}
}

/// What comes already goes on without us. Nobody can answer questions any more.
impl Drop for Agent {
    fn drop(&mut self) { self.end.now(); }
}

/// Connections to look at files, by the address of the phone
#[derive(Default)]
struct Sessions {
    open: BTreeMap<String, String>,
    /// Those that somebody waits for. Closes when it's done.
    begun: BTreeMap<String, Receiver<()>>,
}

struct Files {
    bluetooth: Bluetooth,
    is_there: Arc<Mutex<bus::Known>>,
    sessions: Arc<Mutex<Sessions>>,
}

#[interface(name = "org.kde.BlueDevil.ObexFtp")]
impl Files {
    #[zbus(name = "isOnline")]
    fn is_online(&self) -> bool { locked(&self.is_there).is_there }

    #[zbus(name = "preferredTarget")]
    fn preferred_target(&self, address: &str) -> &'static str { preferred_target(&self.bluetooth, address) }

    /// The path of the connection, or nothing. More than one program shares it.
    #[zbus(name = "session")]
    async fn session(&self, address: String, target: String) -> String {
        if !self.is_online() {
            return String::new();
        }
        let (done, wait) = async_channel::bounded::<()>(1);
        let others = {
            let mut sessions = locked(&self.sessions);
            if let Some(path) = sessions.open.get(&address) {
                return path.clone();
            }
            let others = sessions.begun.get(&address).cloned();
            if others.is_none() {
                sessions.begun.insert(address.clone(), wait);
            }
            others
        };
        if let Some(others) = others {
            let _ = others.recv().await;
        } else {
            let options = BTreeMap::from([("Target", Value::from(target))]);
            let reply = service::ask(&self.bluetooth.session, [OBEX, PLACE, "org.bluez.obex.Client1"], "CreateSession", &(&*address, options)).await;
            let path = reply.and_then(|r| r.body().deserialize::<OwnedObjectPath>());
            let mut sessions = locked(&self.sessions);
            sessions.begun.remove(&address);
            match path {
                Ok(path) => _ = sessions.open.insert(address.clone(), path.to_string()),
                Err(e) => eprintln!("can't look at the files of {address}: {e}"),
            }
            drop(sessions);
            drop(done);
        }
        locked(&self.sessions).open.get(&address).cloned().unwrap_or_default()
    }

    /// Only who has begun it can end it, and that was us.
    #[zbus(name = "cancelTransfer")]
    async fn cancel_transfer(&self, transfer: String) -> bool {
        ObjectPath::try_from(&*transfer).is_ok() && service::ask(&self.bluetooth.session, [OBEX, &transfer, TRANSFER], "Cancel", &()).await.is_ok()
    }
}

/// Says that nobody answers here any more: obexd only knows our connection, and other modules have the same one.
struct SignedUp {
    bus: zbus::Connection,
    /// Of obexd. Without it, there is nobody to tell.
    with: Option<OwnedUniqueName>,
}

impl Drop for SignedUp {
    fn drop(&mut self) {
        let Some(with) = self.with.take() else { return };
        let bus = self.bus.clone();
        service::leave(&self.bus, async move {
            if let Ok(agent) = ObjectPath::from_static_str(AGENT) {
                let _ = service::tell(&bus, [with.as_str(), AGENTS[1], AGENTS[2]], "UnregisterAgent", &agent).await;
            }
        });
    }
}

/// Everything about files. `module` is where others look for it.
pub async fn run(bluetooth: &Bluetooth, module: &str, ready: Ready) -> Result<()> {
    let session = &bluetooth.session;
    let mut tree = Tree::new(session, OBEX, "/", PAUSE).await?;
    let sessions = Arc::new(Mutex::new(Sessions::default()));
    let _files = Offer::new(session, module, Files { bluetooth: bluetooth.clone(), is_there: tree.known(), sessions: sessions.clone() }).await?;
    let _agent = Offer::new(session, AGENT, Agent { bluetooth: bluetooth.clone(), last: Last::default(), end: End::default() }).await?;
    drop(ready);
    let mut place = SignUp::default();
    let mut signed_up = SignedUp { bus: session.clone(), with: None };
    loop {
        place.wait(&mut tree).await?;
        let known = tree.known();
        let (step, owner) = {
            let known = locked(&known);
            locked(&sessions).open.retain(|_, path| known.objects.contains_key(path));
            (place.step(&known), known.owner.clone())
        };
        match step {
            Some(Step::Start) => {
                signed_up.with = None;
                // Not everybody has it.
                let _ = service::tell(session, DAEMON, "StartServiceByName", &(OBEX, 0u32)).await;
            }
            Some(Step::SignUp { .. }) => {
                let agent = ObjectPath::from_static_str(AGENT)?;
                let done = service::ask(session, AGENTS, "RegisterAgent", &agent).await;
                signed_up.with = owner;
                if let Err(e) = place.done(done) {
                    eprintln!("nobody receives files: {e}");
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(["a.b", "../../.bashrc", "a/..", "", "x\0y"].map(plain), ["a.b", ".bashrc", "bluetooth", "bluetooth", "y"]);
        assert_eq!(["a.tar.gz", "a", ".profile", ".a.b"].map(|n| numbered(n, 2)), ["a (2).tar.gz", "a (2)", ".profile (2)", ".a (2).b"]);
        assert_eq!(local("file:///home/a%20b%C3%BC"), Some("/home/a bü".into()));
        assert_eq!((local("/x"), local("sftp://x/y")), (Some("/x".into()), None));
    }

    #[test]
    fn nothing_gets_lost() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let to = folder.path().join("to");
        for (i, name) in ["a.txt", "a (1).txt", "a (2).txt"].into_iter().enumerate() {
            let from = folder.path().join("from");
            fs::write(&from, i.to_string())?;
            assert_eq!(store(&from, &to, "a.txt")?, to.join(name));
            assert_eq!((fs::read_to_string(to.join(name))?, from.exists()), (i.to_string(), false));
        }
        assert!(store(&folder.path().join("nothing"), &to, "b").is_err() && !to.join("b").exists());
        Ok(())
    }
}
