// SPDX-FileCopyrightText: 2016 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Finds files for the launcher and KRunner while somebody is typing, in place of KDE's `baloorunner`. A process of its
//! own: the one that writes the index lets everybody else go first, and nobody wants to wait for that while typing.
use crate::find;
use crate::index::{Id, Known};
use crate::folders::Settings;
use crate::query::parse;
use crate::store::{Look, Store};
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Timer;
use blocking::unblock;
use futures_lite::future;
use saphirre_kde::ask::{Ask, Window};
use saphirre_kde::config::Config;
use saphirre_kde::mime::Types;
use saphirre_kde::service;
use saphirre_kde::text::Texts;
use std::collections::{BTreeSet, HashMap};
use std::ffi::OsStr;
use std::fmt::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{env, thread};
use zbus::fdo::RequestNameFlags;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, fdo};

const NAME: &str = "org.kde.runners.baloo";
const PATH: &str = "/runner";
/// Shows the folder that a file is in.
const FOLDER: &str = "openParentDir";
const FILES: service::Place = ["org.freedesktop.FileManager1", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1"];
/// So many of each group
const MOST: usize = 10;
/// The launcher asks with every letter. After so long, nobody is typing any more.
const IDLE: Duration = Duration::from_mins(1);
/// For calls that were on their way when we gave the name back
const LAST: Duration = Duration::from_secs(1);

/// What the groups are called, and what is in them. A file is only in the first one.
const GROUPS: [(&str, &str, &str); 10] = [
    ("audio", "Audio files; translate this as a plural noun in languages with a plural form of the word", "Audio"),
    ("image", "", "Images"),
    ("video", "", "Videos"),
    ("spreadsheet", "", "Spreadsheets"),
    ("presentation", "", "Presentations"),
    ("folder", "", "Folders"),
    ("document", "", "Documents"),
    ("archive", "", "Archives"),
    ("text", "", "Texts"),
    ("", "", "Files"),
];

/// Its address, name and icon, how well it fits, and more about it
type Match = (String, String, String, i32, f64, HashMap<&'static str, OwnedValue>);

/// The address of a file. Qt writes it in two ways: for programs, and for people.
fn address(path: &[u8], for_people: bool) -> String {
    let mut address = String::from("file://");
    for chunk in path.utf8_chunks() {
        for c in chunk.valid().chars() {
            let is_plain = match c {
                '%' | '?' | '#' | '\0'..='\x1f' | '\x7f' => false,
                ' ' | '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}' => for_people,
                c => for_people || c.is_ascii(),
            };
            if is_plain {
                address.push(c);
            } else {
                c.encode_utf8(&mut [0; 4]).bytes().for_each(|b| _ = write!(address, "%{b:02X}"));
            }
        }
        chunk.invalid().iter().for_each(|b| _ = write!(address, "%{b:02X}"));
    }
    address
}

fn path(address: &str) -> Option<PathBuf> {
    let (mut path, mut rest) = (Vec::new(), address.strip_prefix("file://")?.as_bytes());
    while let Some((first, after)) = rest.split_first() {
        let code = (*first == b'%').then(|| after.split_first_chunk::<2>()).flatten().and_then(|(code, after)| Some((u8::from_str_radix(str::from_utf8(code).ok()?, 16).ok()?, after)));
        let (byte, after) = code.unwrap_or((*first, after));
        path.push(byte);
        rest = after;
    }
    path.starts_with(b"/").then(|| OsStr::from_bytes(&path).into())
}

/// The same letters for large and small ones
fn small(text: &str) -> String {
    let one = |c: char| {
        let mut all = c.to_lowercase();
        if all.len() == 1 { all.next().unwrap_or(c) } else { c }
    };
    text.chars().map(one).collect()
}

/// How well a name fits: exactly, a part of it, or only something else about the file
fn fits(name: &str, query: &str) -> i32 {
    let (name, query) = (small(name), small(query));
    let start = name.rsplit_once('.').map_or(&*name, |(start, _)| start);
    if name == query || start == query { 100 } else if name.contains(&query) { 70 } else { 30 }
}

/// The best ones for each of the groups, with the number of the group
fn found(look: &Look, query: &str) -> Result<Vec<(usize, Vec<u8>)>> {
    let ids = find::files(look, &parse(query))?;
    let mut newest = ids.iter().map(|id| Ok((look.times(*id)?.content, *id))).collect::<Result<Vec<_>>>()?;
    newest.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    let (mut all, mut known) = (Vec::new(), BTreeSet::new());
    for (group, (kind, ..)) in GROUPS.iter().enumerate() {
        let of_type = if kind.is_empty() { Vec::new() } else { find::both(&ids, &find::of_type(look, kind)?) };
        let is_in = |id: &Id| kind.is_empty() || of_type.binary_search(id).is_ok();
        for (_, id) in newest.iter().filter(|(_, id)| is_in(id)).take(MOST) {
            if known.insert(*id)
                && let Some(path) = look.path(*id)?
            {
                all.push((group, path));
            }
        }
    }
    Ok(all)
}

/// What every call needs. As long as somebody else has it, we don't end.
struct Tools {
    types: Types,
    /// Opened when somebody wants to know something. One process may do that only once.
    store: Mutex<Option<Arc<Store>>>,
}

impl Tools {
    fn find(&self, query: &str) -> Result<Vec<(usize, Vec<u8>)>> {
        let folder = crate::data()?;
        let store = {
            let mut store = locked(&self.store);
            if store.is_none() && folder.join("index").exists() {
                *store = Some(Arc::new(Store::open_to_look(&folder)?));
            }
            store.clone()
        };
        store.map_or_else(|| Ok(Vec::new()), |store| found(&store.look()?, query))
    }
}

fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> { lock.lock().unwrap_or_else(PoisonError::into_inner) }

struct Launcher {
    tools: Arc<Tools>,
    texts: Texts,
    token: Mutex<String>,
    /// Hears of each call, and whether the next one can come to us, too.
    calls: Sender<bool>,
}

impl Launcher {
    /// Somebody calls. The user may have switched the search off meanwhile.
    fn begin(&self) -> fdo::Result<Arc<Tools>> {
        let _ = self.calls.try_send(true);
        if Settings::load().is_on { Ok(self.tools.clone()) } else { Err(fdo::Error::NotSupported("Searching for files is switched off.".into())) }
    }

    fn describe(&self, types: &Types, found: Vec<(usize, Vec<u8>)>, query: &str) -> Vec<Match> {
        let home = env::var_os("HOME").map(PathBuf::from).filter(|h| h.has_root());
        let (mut all, mut before, mut worth) = (Vec::new(), None, 0.75f32);
        for (group, path) in found {
            if before.replace(group) != Some(group) {
                worth = 0.75;
            }
            let file = Path::new(OsStr::from_bytes(&path));
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let folder = file.parent().unwrap_or(file);
            let folder = match home.as_ref().and_then(|h| folder.strip_prefix(h).ok()) {
                Some(rest) if rest.as_os_str().is_empty() => "~".into(),
                Some(rest) => format!("~/{}", rest.to_string_lossy()),
                None => folder.to_string_lossy().into_owned(),
            };
            let (_, context, text) = GROUPS[group];
            let about = [("urls", Value::from(vec![address(&path, false)])), ("subtext", folder.into()), ("category", self.texts.get(context, text).into())];
            // None of them has a file descriptor, so this always works.
            let about = about.into_iter().filter_map(|(key, value)| Some((key, value.try_into_owned().ok()?))).collect();
            all.push((address(&path, true), name.clone(), types.icon(&types.of(file)), fits(&name, query), worth.into(), about));
            worth -= 0.05;
        }
        all
    }
}

#[zbus::interface(name = "org.kde.krunner1")]
impl Launcher {
    fn config(&self) -> HashMap<String, OwnedValue> { HashMap::new() }

    fn actions(&self) -> fdo::Result<Vec<(String, String, String)>> {
        self.begin()?;
        Ok(vec![(FOLDER.into(), self.texts.get("", "Open Containing Folder"), "document-open-folder".into())])
    }

    #[zbus(name = "Match")]
    async fn find(&self, query: String) -> fdo::Result<Vec<Match>> {
        let tools = self.begin()?;
        // Something to calculate
        if query.starts_with('=') {
            return Ok(Vec::new());
        }
        let work = {
            let (tools, query) = (tools.clone(), query.clone());
            unblock(move || tools.find(&query))
        };
        let found = work.await.map_err(|e| {
            // Perhaps there is a new index, and only a new process can open that.
            let _ = self.calls.try_send(false);
            fdo::Error::Failed(format!("{e:#}"))
        })?;
        Ok(self.describe(&tools.types, found, &query))
    }

    async fn run(&self, #[zbus(connection)] bus: &Connection, id: &str, action: &str) -> fdo::Result<()> {
        let _ = self.calls.try_send(true);
        let (token, tools) = (std::mem::take(&mut *locked(&self.token)), self.tools.clone());
        if action == FOLDER {
            return Ok(service::tell(bus, FILES, "ShowItems", &(vec![id], token)).await?);
        }
        let file = path(id).ok_or_else(|| fdo::Error::InvalidArgs("not a file".into()))?;
        // It may ask something, and nobody should wait for that.
        let opened = async move {
            if let Err(e) = open(&tools.types, &file, token).await {
                eprintln!("{} doesn't open: {e:#}", file.display());
            }
        };
        bus.executor().spawn(opened, "open").detach();
        Ok(())
    }

    fn set_activation_token(&self, token: String) { *locked(&self.token) = token; }

    fn teardown(&self) {}
}

#[derive(Debug, PartialEq)]
enum Program {
    /// A text that the system runs
    Script,
    Binary,
}

/// What would happen if somebody opened it, as KDE's `OpenUrlJob` sees it
fn program(types: &Types, kind: &str, file: &Path) -> Option<Program> {
    let is = |other| types.is(kind, other);
    if is("application/x-desktop") {
        let entry = Config::at(file.file_name()?.to_str()?, file.parent()?.into(), Vec::new(), false);
        let text = |key| entry.text("Desktop Entry", key).unwrap_or_default();
        return (matches!(&*text("Type"), "Application" | "Service") && !text("Exec").is_empty()).then_some(Program::Script);
    }
    if is("application/x-executable") && (is("text/plain") || kind.starts_with("text/")) {
        return rustix::fs::access(file, rustix::fs::Access::EXEC_OK).is_ok().then_some(Program::Script);
    }
    (is("application/x-executable") || is("application/x-ms-dos-executable")).then_some(Program::Binary)
}

/// Opens a file. Programs only run if the user says so.
async fn open(types: &Types, file: &Path, token: String) -> Result<()> {
    let kind = types.of(file);
    let mut command = "kde-open";
    if let Some(program) = program(types, &kind, file) {
        let texts = Texts::load("kio6");
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let (open, launch) = (texts.get("@action:button", "&Open"), texts.get("@action:button Launch script", "&Launch"));
        let ask = Ask { title: name.clone().into(), icon: types.icon(&kind), careful: true, ..Ask::default() };
        let is_script = program == Program::Script;
        let ask = if is_script { Ask { text: texts.get("", "What do you wish to do with this file?"), yes: open, other: launch, ..ask } } else { Ask { text: file.to_string_lossy().into(), yes: launch, ..ask } };
        let Some(reply) = Window::open(&ask, Some(&token).filter(|t| !t.is_empty()).map(|t| &**t)).await?.reply().await else { return Ok(()) };
        if reply.other || !is_script {
            command = "kioclient";
        }
    }
    let mut start = Command::new(command);
    if command == "kioclient" {
        start.arg("exec");
    }
    if !token.is_empty() {
        start.env("XDG_ACTIVATION_TOKEN", token);
    }
    let mut child = start.arg(address(file.as_os_str().as_bytes(), false)).stdin(Stdio::null()).spawn().context(command)?;
    thread::spawn(move || child.wait());
    Ok(())
}

pub async fn run() -> Result<()> {
    let bus = service::session().await?;
    let (tell, calls) = async_channel::unbounded();
    let tools = Arc::new(Tools { types: Types::load(), store: Mutex::default() });
    let launcher = Launcher { tools: tools.clone(), texts: Texts::load("plasma_runner_baloosearch"), token: Mutex::default(), calls: tell };
    let is_busy = || Arc::strong_count(&tools) > 2;
    service::drive(&bus, async {
        bus.object_server().at(PATH, launcher).await?;
        bus.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into()).await?;
        // True after a call, false if there can't be another one, and nothing if none came
        while future::or(async { calls.recv().await.ok() }, async { Timer::after(IDLE).await; None }).await.unwrap_or_else(is_busy) {}
        bus.release_name(NAME).await?;
        Timer::after(LAST).await;
        while is_busy() {
            Timer::after(LAST).await;
        }
        Ok(())
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let strange = "/a b/ü%?#\"x\n".as_bytes();
        assert_eq!(address(strange, true), "file:///a b/ü%25%3F%23\"x%0A");
        assert_eq!(address(strange, false), "file:///a%20b/%C3%BC%25%3F%23%22x%0A");
        for all in [strange, b"/\xff%41", b"/"] {
            for for_people in [true, false] {
                assert_eq!(path(&address(all, for_people)).unwrap().as_os_str().as_bytes(), all);
            }
        }
        assert_eq!(path("https://kde.org"), None);
        assert_eq!(path("file://host/a"), None);
        assert_eq!(path("file:///a%2"), Some("/a%2".into()));
    }

    #[test]
    fn names() {
        assert_eq!([fits("Cat.jpg", "cat"), fits("Cat.jpg", "CAT.JPG"), fits("My cat.jpg", "cat"), fits("dog.jpg", "cat")], [100, 100, 70, 30]);
    }
}
