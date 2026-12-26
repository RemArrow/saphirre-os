// SPDX-FileCopyrightText: 2006, 2007 Thomas Braxton <kde.braxton@gmail.com>
// SPDX-FileCopyrightText: 1999 Preston Brown <pbrown@kde.org>
// SPDX-FileCopyrightText: 1997-1999 Matthias Kalle Dalheimer <kalle@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's settings files. The system's files give the defaults, the user's file overrides them, `[$i]` forbids that.
//! Saving reads the user's file again and changes only what was set here, so nobody's changes get lost.
use crate::text::languages;
use anyhow::{Context, Result, bail};
use async_channel::{Receiver, Sender};
use rustix::fs::FlockOperation;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use std::{env, thread};

/// Separates the names of groups inside groups.
pub const INSIDE: char = '\x1d';
const NO_GROUP: &str = "<default>";
/// What all programs share. The system has two files for that, the second wins.
const SHARED: [&str; 2] = ["system.kdeglobals", "kdeglobals"];

#[derive(Clone, Debug, Default, PartialEq)]
struct Entry {
    /// Nothing if a file says that the key is deleted.
    value: Option<Vec<u8>>,
    immutable: bool,
    expand: bool,
}

#[derive(Clone, Debug, Default)]
struct Group {
    immutable: bool,
    entries: BTreeMap<Name, Entry>,
}

/// Translations have the same key, and a language.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Name {
    key: Vec<u8>,
    language: Vec<u8>,
}

impl From<&str> for Name {
    fn from(key: &str) -> Self { Self { key: key.into(), language: Vec::new() } }
}

#[derive(Clone, Debug, Default)]
struct Map {
    immutable: bool,
    groups: BTreeMap<String, Group>,
}

/// Text that a program can write into a settings file and read back.
pub trait Value: Sized {
    fn read(text: &str) -> Option<Self>;
    fn text(&self) -> String;
}

macro_rules! numbers {
    ($($t:ty)*) => { $(impl Value for $t {
        fn read(text: &str) -> Option<Self> { text.trim().parse().ok() }
        fn text(&self) -> String { self.to_string() }
    })* };
}
numbers!(i32 u32 i64 u64);

impl Value for f64 {
    fn read(text: &str) -> Option<Self> { text.trim().parse().ok() }

    fn text(&self) -> String {
        if *self == 0. || (1e-4..1e17).contains(&self.abs()) {
            return self.to_string();
        }
        // C++ wants a sign and two digits.
        let text = format!("{self:e}");
        let Some((digits, power)) = text.split_once('e') else { return text };
        let (sign, power) = power.strip_prefix('-').map_or(('+', power), |p| ('-', p));
        format!("{digits}e{sign}{power:0>2}")
    }
}

impl Value for bool {
    fn read(text: &str) -> Option<Self> { Some(!["false", "no", "off", "0"].iter().any(|no| text.eq_ignore_ascii_case(no))) }
    fn text(&self) -> String { self.to_string() }
}

impl Value for String {
    fn read(text: &str) -> Option<Self> { Some(text.into()) }
    fn text(&self) -> String { self.clone() }
}

/// Separated by commas. A backslash comes before those that belong to a part. `\0` is a list with one empty text.
impl Value for Vec<String> {
    fn read(text: &str) -> Option<Self> {
        if text.is_empty() {
            return Some(Vec::new());
        } else if text == "\\0" {
            return Some(vec![String::new()]);
        }
        let (mut all, mut escaped) = (vec![String::new()], false);
        for c in text.chars() {
            if !escaped && c == ',' {
                all.push(String::new());
            } else if escaped || c != '\\' {
                all.last_mut()?.push(c);
            }
            escaped = !escaped && c == '\\';
        }
        Some(all)
    }

    fn text(&self) -> String {
        let text = self.iter().map(|p| p.replace('\\', "\\\\").replace(',', "\\,")).collect::<Vec<_>>().join(",");
        if text.is_empty() && !self.is_empty() { "\\0".into() } else { text }
    }
}

#[derive(Clone)]
pub struct Config {
    name: String,
    file: PathBuf,
    system: Vec<PathBuf>,
    globals: bool,
    defaults: Map,
    global: Map,
    now: Map,
    changes: BTreeMap<(String, Name), Entry>,
    reverted: BTreeSet<(String, Name)>,
}

fn folder(variable: &str, below_home: &str) -> PathBuf {
    env::var_os(variable).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| env::home_dir().unwrap_or_default().join(below_home))
}

/// Where programs keep the user's settings: usually ~/.config.
pub fn user_folder() -> PathBuf { folder("XDG_CONFIG_HOME", ".config") }

/// Where the system keeps what holds for everyone, first the most important.
pub fn system_folders() -> Vec<PathBuf> {
    let list = env::var_os("XDG_CONFIG_DIRS").filter(|l| !l.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
    env::split_paths(&list).filter(|p| p.is_absolute()).collect()
}

impl Config {
    /// The settings `name`, on top of those that all programs share (kdeglobals).
    pub fn open(name: &str) -> Self { Self::at(name, user_folder(), system_folders(), true) }

    pub fn without_globals(name: &str) -> Self { Self::at(name, user_folder(), system_folders(), false) }

    /// What a program wants to remember and nobody sets.
    pub fn state(name: &str) -> Self { Self::at(name, folder("XDG_STATE_HOME", ".local/state"), Vec::new(), false) }

    /// Folders that somebody else chose. The first of the system's wins.
    pub fn at(name: &str, user: PathBuf, system: Vec<PathBuf>, globals: bool) -> Self {
        let mut config = Self {
            name: name.into(),
            file: user.join(name),
            system,
            globals: globals && name != SHARED[1],
            defaults: Map::default(),
            global: Map::default(),
            now: Map::default(),
            changes: BTreeMap::new(),
            reverted: BTreeSet::new(),
        };
        config.reload();
        config
    }

    /// What these files say together. The last one wins.
    pub fn of(files: &[PathBuf]) -> Self {
        let mut config = Self::at("", PathBuf::new(), Vec::new(), false);
        files.iter().for_each(|f| config.now.read(f));
        config
    }

    /// Read everything again. Forgets what has not been saved.
    pub fn reload(&mut self) {
        self.changes.clear();
        self.reverted.clear();
        self.defaults = Map::default();
        let mut map = Map::default();
        if self.globals {
            for name in SHARED {
                self.system.iter().rev().for_each(|d| map.read(&d.join(name)));
            }
            self.defaults = map.clone();
            map.read(&self.file.with_file_name(SHARED[1]));
            self.global = map.clone();
            (map.immutable, self.defaults.immutable) = (false, false);
        }
        let names = if self.name == SHARED[1] { SHARED.to_vec() } else { vec![&*self.name] };
        for name in names {
            for file in self.system.iter().rev().map(|d| d.join(name)) {
                self.defaults.read(&file);
                map.read(&file);
            }
        }
        map.read(&self.file);
        self.now = map;
    }

    pub fn text(&self, group: &str, key: &str) -> Option<String> { self.now.text(group, &key.into()) }

    /// For people to read: in their language, if the file has it.
    pub fn translated(&self, group: &str, key: &str) -> Option<String> {
        let one = |language: String| self.now.text(group, &Name { key: key.into(), language: language.into() });
        languages().into_iter().find_map(one).or_else(|| self.text(group, key))
    }

    /// All groups with something in them, without those inside others.
    pub fn groups(&self) -> Vec<String> {
        let full = self.now.groups.iter().filter(|(_, g)| g.entries.values().any(|e| e.value.is_some()));
        let mut all: Vec<_> = full.filter_map(|(name, _)| name.split(INSIDE).next()).filter(|g| *g != NO_GROUP).map(str::to_owned).collect();
        all.dedup();
        all
    }

    /// All keys of a group that have a value, without translations.
    pub fn keys(&self, group: &str) -> Vec<String> {
        let entries = self.now.groups.get(group).into_iter().flat_map(|g| &g.entries);
        entries.filter(|(n, e)| n.language.is_empty() && e.value.is_some()).map(|(n, _)| String::from_utf8_lossy(&n.key).into_owned()).collect()
    }

    /// The value, or `other` if there is none or it makes no sense.
    pub fn get<T: Value>(&self, group: &str, key: &str, other: T) -> T { self.text(group, key).and_then(|t| T::read(&t)).unwrap_or(other) }

    pub fn set<T: Value>(&mut self, group: &str, key: &str, value: &T) { self.change(group, key, Some(value.text()), false); }

    /// Paths stay right if the user's folder moves.
    pub fn set_paths(&mut self, group: &str, key: &str, paths: &[String]) {
        let home = env::var("HOME").unwrap_or_default();
        let paths: Vec<_> = paths.iter().map(|p| below_home(p, &home)).collect();
        self.change(group, key, Some(paths.text()), true);
    }

    /// Like `set`, but writes nothing where the program would come to the same value anyway.
    pub fn set_unless<T: Value + PartialEq + Clone>(&mut self, group: &str, key: &str, value: &T, built_in: T) {
        let default = self.defaults.text(group, &key.into());
        if self.get(group, key, default.as_deref().and_then(T::read).unwrap_or_else(|| built_in.clone())) == *value {
            return;
        }
        if default.is_none() && built_in == *value { self.delete(group, key) } else { self.set(group, key, value) }
    }

    /// Takes the user's value away, so that the one of the system counts again.
    pub fn revert(&mut self, group: &str, key: &str) {
        let key = Name::from(key);
        let Some(entries) = self.now.groups.get_mut(group).filter(|g| !g.immutable).map(|g| &mut g.entries) else { return };
        if self.now.immutable || entries.get(&key).is_none_or(|e| e.immutable) {
            return;
        }
        match self.defaults.groups.get(group).and_then(|g| g.entries.get(&key)) {
            Some(usual) => _ = entries.insert(key.clone(), usual.clone()),
            None => _ = entries.remove(&key),
        }
        self.changes.remove(&(group.into(), key.clone()));
        self.reverted.insert((group.into(), key));
    }

    pub fn delete(&mut self, group: &str, key: &str) { self.change(group, key, None, false); }

    fn change(&mut self, group: &str, key: &str, value: Option<String>, expand: bool) {
        let value = value.map(String::into_bytes);
        let (key, map) = (Name::from(key), &mut self.now);
        let entry = map.groups.get(group).and_then(|g| g.entries.get(&key));
        // Who locks a group also means those that somebody adds inside. Existing ones have a lock of their own.
        let outer = group.match_indices(INSIDE).map(|(at, _)| &group[..at]).filter_map(|g| map.groups.get(g));
        let exists = |g: &Group| g.entries.iter().any(|(n, e)| n.language.is_empty() && e.value.is_some());
        let locked = match map.groups.get(group) {
            Some(g) if g.immutable || exists(g) => g.immutable,
            _ => outer.rev().find(|g| exists(g)).is_some_and(|g| g.immutable),
        };
        let fixed = map.immutable || locked || entry.is_some_and(|e| e.immutable);
        if fixed || entry.is_none_or(|e| e.value == value && e.expand == expand) && (entry.is_some() || value.is_none()) {
            return;
        }
        let entry = Entry { value, expand, ..Entry::default() };
        map.groups.entry(group.into()).or_default().entries.insert(key.clone(), entry.clone());
        self.reverted.remove(&(group.into(), key.clone()));
        self.changes.insert((group.into(), key), entry);
    }

    /// Groups and keys that have got another value here, or none, and were not saved yet.
    pub fn changed(&self) -> Vec<(String, String)> {
        self.changes.keys().map(|(group, name)| (group.clone(), String::from_utf8_lossy(&name.key).into_owned())).collect()
    }

    pub fn save(&mut self) -> Result<()> {
        if self.changes.is_empty() && self.reverted.is_empty() {
            return Ok(());
        }
        let file = fs::canonicalize(&self.file).unwrap_or_else(|_| self.file.clone());
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let _lock = Lock::new(&file, Duration::from_secs(45))?;
        let mut map = Map::default();
        match fs::read(&file) {
            Ok(bytes) => map.parse(&bytes),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            // It would lose everything that is in there.
            Err(e) => return Err(e).with_context(|| format!("can't read {}", file.display())),
        }
        if map.immutable {
            bail!("{} may not be changed", file.display());
        }
        for (group, key) in &self.reverted {
            map.groups.get_mut(group).map(|g| g.entries.remove(key));
        }
        for ((group, key), entry) in &self.changes {
            let known = |m: &Map| m.groups.get(group).is_some_and(|g| g.entries.contains_key(key));
            let hide = known(&self.defaults) || known(&self.global);
            let entries = &mut map.groups.entry(group.clone()).or_default().entries;
            if entry.value.is_some() || hide {
                entries.insert(key.clone(), entry.clone());
            } else {
                entries.remove(key);
            }
        }
        replace(&file, &map.write()).with_context(|| format!("can't write {}", file.display()))?;
        self.changes.clear();
        self.reverted.clear();
        Ok(())
    }

    /// The same, while everything else goes on: another program can have the file for a long time.
    pub async fn saved(self) -> Result<()> { self.save_soon().recv().await? }

    /// Without waiting for it. One file is written after the other.
    pub fn save_soon(mut self) -> Receiver<Result<()>> { soon(move || self.save()) }

    /// Where D-Bus says that somebody changed these settings: a signal `ConfigChanged` of `org.kde.kconfig.notify`.
    pub fn bus_path(&self) -> String { format!("/{}", self.name.replace(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '/', "_")) }
}

type Job = (Box<dyn FnOnce() -> Result<()> + Send>, Sender<Result<()>>);

/// Writes something after everything else that is to be written. A disk can hang, and nobody else has to wait for it.
pub fn soon(work: impl FnOnce() -> Result<()> + Send + 'static) -> Receiver<Result<()>> {
    static WRITER: LazyLock<Sender<Job>> = LazyLock::new(|| {
        let (sender, jobs) = async_channel::unbounded::<Job>();
        thread::spawn(move || {
            while let Ok((work, done)) = jobs.recv_blocking() {
                if let Err(e) = done.try_send(work()) && let Err(e) = e.into_inner() {
                    eprintln!("the settings aren't saved: {e:#}");
                }
            }
        });
        sender
    });
    let (sender, done) = async_channel::bounded(1);
    let _ = WRITER.try_send((Box::new(work), sender));
    done
}

/// Waits until all settings are written, before the program ends.
pub async fn written() { let _ = soon(|| Ok(())).recv().await; }

/// Where a link leads, and what that leads to, also if there is nothing yet
fn end_of(file: &Path) -> PathBuf {
    let mut file = file.to_owned();
    for _ in 0..40 {
        let Ok(next) = fs::read_link(&file) else { break };
        file = file.parent().unwrap_or(Path::new("/")).join(next);
    }
    file
}

/// Nobody ever sees half of the new text. An empty file is removed. A link stays, because some people keep their settings
/// somewhere else.
pub fn replace(file: &Path, text: &[u8]) -> Result<()> {
    let is_link = file.is_symlink();
    let file = &end_of(file);
    if is_link && let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let old = fs::metadata(file).ok();
    let mine = old.as_ref().is_none_or(|m| m.uid() == rustix::process::getuid().as_raw());
    if !mine {
        return Ok(fs::write(file, text)?);
    }
    let mode = old.map_or(0o600, |m| m.permissions().mode() & 0o7777);
    if text.is_empty() && mode == 0o600 && !is_link {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    let mut name = file.as_os_str().to_owned();
    name.push(format!(".{}", std::process::id()));
    let new = PathBuf::from(name);
    let written = (|| {
        let mut f = File::options().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
        f.write_all(text)?;
        f.set_permissions(fs::Permissions::from_mode(mode))?;
        f.sync_all()?;
        fs::rename(&new, file)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&new);
    }
    Ok(written?)
}

/// KDE's programs wait for the same file. Whoever has it keeps it open and locked, which ends with the program.
struct Lock(PathBuf, File);

impl Lock {
    fn new(file: &Path, patience: Duration) -> Result<Self> {
        let mut name = file.as_os_str().to_owned();
        name.push(".lock");
        let lock = PathBuf::from(name);
        let start = Instant::now();
        loop {
            match File::options().write(true).create_new(true).mode(0o644).open(&lock) {
                Ok(f) => {
                    let mine = Self(lock.clone(), f);
                    // Somebody may have thought it was an old one, and taken it away.
                    if is_free(&mine.1) {
                        mine.sign().with_context(|| format!("can't lock {}", file.display()))?;
                        if is_at(&mine.1, &lock) {
                            return Ok(mine);
                        }
                    }
                    std::mem::forget(mine);
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => remove_if_left(&lock),
                Err(e) => return Err(e).with_context(|| format!("can't lock {}", file.display())),
            }
            if start.elapsed() > patience {
                bail!("{} stays locked", file.display());
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn sign(&self) -> std::io::Result<()> {
        let program = env::current_exe().ok().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
        let host = rustix::system::uname().nodename().to_string_lossy().into_owned();
        let [machine, boot] = this_start();
        (&self.1).write_all(format!("{}\n{program}\n{host}\n{machine}\n{boot}\n", std::process::id()).as_bytes())
    }
}

/// The computer, and since when it runs.
fn this_start() -> [String; 2] { ["/etc/machine-id", "/proc/sys/kernel/random/boot_id"].map(|f| fs::read_to_string(f).unwrap_or_default().trim().to_owned()) }

/// Whether nobody else has it, from now on. Some file systems can't say.
fn is_free(lock: &File) -> bool { rustix::fs::flock(lock, FlockOperation::NonBlockingLockExclusive) != Err(rustix::io::Errno::WOULDBLOCK) }

fn is_at(open: &File, path: &Path) -> bool {
    let same = |a: fs::Metadata, b: fs::Metadata| (a.dev(), a.ino()) == (b.dev(), b.ino());
    open.metadata().and_then(|a| Ok(same(a, fs::metadata(path)?))).unwrap_or(false)
}

/// Nobody needs it for long. Who does has crashed, or the computer has.
fn remove_if_left(lock: &Path) {
    let Ok(open) = File::open(lock) else { return };
    let age = open.metadata().and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_else(|e| e.duration()));
    let text = fs::read_to_string(lock).unwrap_or_default();
    let is_gone = match text.lines().collect::<Vec<_>>()[..] {
        [owner, _, _, machine, boot, ..] => {
            let now = this_start();
            machine == now[0] && (boot != now[1] || !Path::new("/proc").join(owner).exists())
        }
        _ => false,
    };
    if (is_gone || age.is_ok_and(|a| a > Duration::from_secs(30))) && is_free(&open) && is_at(&open, lock) {
        let _ = fs::remove_file(lock);
    }
}

impl Drop for Lock {
    fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
}

impl Map {
    fn read(&mut self, file: &Path) {
        if self.immutable {
            return;
        }
        if let Ok(bytes) = fs::read(file) {
            self.parse(&bytes);
        }
    }

    fn text(&self, group: &str, key: &Name) -> Option<String> {
        let entry = self.groups.get(group)?.entries.get(key)?;
        let text = String::from_utf8_lossy(entry.value.as_ref()?).into_owned();
        Some(if entry.expand { expand(&text, |v| env::var(v).ok()) } else { text })
    }

    /// Add what a file says to what is already known.
    fn parse(&mut self, bytes: &[u8]) {
        let (mut file_fixed, mut fixed, mut skip) = (false, false, false);
        let (mut group, mut closed) = (NO_GROUP.to_owned(), Vec::new());
        for line in bytes.split(|&b| b == b'\n').map(<[u8]>::trim_ascii) {
            if line.is_empty() || line[0] == b'#' {
                continue;
            }
            if line[0] == b'[' {
                let Some((name, header)) = header(line) else { continue };
                match (name, header) {
                    (None, all) => file_fixed |= all,
                    (Some(name), only) => {
                        group = name;
                        fixed = file_fixed || only;
                        skip = self.groups.get(&group).is_some_and(|g| g.immutable);
                        if fixed && !skip {
                            closed.push(group.clone());
                        }
                    }
                }
                continue;
            }
            if skip {
                continue;
            }
            let (key, value) = match line.iter().position(|&b| b == b'=') {
                Some(at) => (line[..at].trim_ascii(), Some(line[at + 1..].trim_ascii())),
                None => (line, None),
            };
            let Some((name, options)) = key_name(key) else { continue };
            let deleted = options.contains(&b'd');
            if name.key.is_empty() || (value.is_none() && !deleted) {
                continue;
            }
            let entry = Entry {
                value: if deleted { None } else { value.map(unescape) },
                immutable: fixed || options.contains(&b'i'),
                expand: !deleted && options.contains(&b'e'),
            };
            let old = self.groups.entry(group.clone()).or_default().entries.entry(name).or_default();
            if !old.immutable {
                *old = entry;
            }
        }
        for group in closed {
            self.groups.entry(group).or_default().immutable = true;
        }
        self.immutable |= file_fixed;
    }

    fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let first = self.groups.get_key_value(NO_GROUP);
        for (name, group) in first.into_iter().chain(self.groups.iter().filter(|(n, _)| *n != NO_GROUP)) {
            if group.entries.is_empty() {
                continue;
            }
            if name != NO_GROUP {
                if !out.is_empty() {
                    out.push(b'\n');
                }
                let mut parts = name.split(INSIDE).peekable();
                while let Some(part) = parts.next() {
                    out.push(b'[');
                    // At the end it would look like an option.
                    let option = part.strip_prefix('$').filter(|p| parts.peek().is_none() && p.len() < 10 && p.bytes().all(|b| b.is_ascii_lowercase()));
                    out.extend(option.map_or(b"" as &[u8], |_| b"\\x24"));
                    escape(option.unwrap_or(part).as_bytes(), Kind::Group, &mut out);
                    out.push(b']');
                }
                out.extend(if group.immutable { b"[$i]\n" as &[u8] } else { b"\n" });
            }
            for (Name { key, language }, entry) in &group.entries {
                escape(key, Kind::Key, &mut out);
                if !language.is_empty() {
                    out.extend([b"[", &**language, b"]"].concat());
                }
                let flag = |on, letter: &'static str| if on { letter } else { "" };
                let options = [flag(entry.value.is_none(), "d"), flag(entry.immutable, "i"), flag(entry.expand, "e")].concat();
                if !options.is_empty() {
                    out.extend(format!("[${options}]").bytes());
                }
                if let Some(value) = &entry.value {
                    out.push(b'=');
                    escape(value, Kind::Value, &mut out);
                }
                out.push(b'\n');
            }
        }
        out
    }
}

/// `[group][inside][$i]`: the name, and whether it may be changed. Without a name it is about the whole file.
fn header(line: &[u8]) -> Option<(Option<String>, bool)> {
    let (mut name, mut fixed, mut rest) = (None::<Vec<u8>>, false, line);
    while let Some(part) = rest.strip_prefix(b"[") {
        let end = part.iter().position(|&b| b == b']')?;
        rest = &part[end + 1..];
        if &part[..end] == b"$i" && rest.is_empty() {
            fixed = true;
        } else if let Some(name) = &mut name {
            name.push(INSIDE as u8);
            name.extend(unescape(&part[..end]));
        } else {
            name = Some(unescape(&part[..end]));
        }
    }
    Some((name.map(|n| String::from_utf8_lossy(&n).into_owned()), fixed))
}

/// `key[language][$options]`
fn key_name(mut key: &[u8]) -> Option<(Name, Vec<u8>)> {
    let (mut options, mut language) = (Vec::new(), None);
    while let Some(start) = key.iter().rposition(|&b| b == b'[') {
        let inside = &key[start + 1..];
        let inside = &inside[..inside.iter().position(|&b| b == b']')?];
        if let Some(o) = inside.strip_prefix(b"$") {
            options.extend(o);
        } else if language.replace(inside).is_some() {
            return None;
        }
        key = &key[..start];
    }
    Some((Name { key: unescape(key), language: language.unwrap_or_default().into() }, options))
}

fn unescape(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.iter().copied();
    while let Some(b) = rest.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match rest.next() {
            Some(b's') => out.push(b' '),
            Some(b't') => out.push(b'\t'),
            Some(b'n') => out.push(b'\n'),
            Some(b'r') => out.push(b'\r'),
            Some(b'\\') | None => out.push(b'\\'),
            // Lists separate their parts with these.
            Some(c @ (b';' | b',')) => out.extend([b'\\', c]),
            Some(b'x') => {
                let digit = |b: Option<u8>| b.and_then(|b| char::from(b).to_digit(16));
                let (Some(high), Some(low)) = (digit(rest.next()), digit(rest.next())) else {
                    out.push(b'x');
                    continue;
                };
                out.push((high * 16 + low) as u8);
            }
            Some(_) => {
                // KDE gives up here as well, and keeps the rest.
                return text.into();
            }
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Group,
    Key,
    Value,
}

fn escape(text: &[u8], kind: Kind, out: &mut Vec<u8>) {
    let start = out.len();
    let hex = |out: &mut Vec<u8>, b: u8| out.extend(format!("\\x{b:02x}").bytes());
    for chunk in text.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\n' => out.extend(b"\\n"),
                '\t' => out.extend(b"\\t"),
                '\r' => out.extend(b"\\r"),
                '\\' => out.extend(b"\\\\"),
                '=' if kind == Kind::Key => hex(out, b'='),
                '[' | ']' if kind != Kind::Value => hex(out, c as u8),
                '\x7f' if kind == Kind::Value => hex(out, 0x7f),
                '\0'..' ' => hex(out, c as u8),
                _ => out.extend(c.encode_utf8(&mut [0; 4]).bytes()),
            }
        }
        chunk.invalid().iter().for_each(|&b| hex(out, b));
    }
    if kind != Kind::Group {
        // Spaces at the ends would be lost.
        if out.len() > start && out.last() == Some(&b' ') {
            out.pop();
            out.extend(b"\\s");
        }
        if out.get(start) == Some(&b' ') {
            out.splice(start..=start, *b"\\s");
        }
    }
}

/// What `expand` turns into this path.
fn below_home(path: &str, home: &str) -> String {
    let path = path.replace('$', "$$");
    match path.strip_prefix(home) {
        Some(rest) if home.starts_with('/') && (rest.is_empty() || rest.starts_with('/')) => format!("$HOME{rest}"),
        _ => path,
    }
}

/// `$HOME` and `${HOME}` in values with `[$e]`. Two dollar signs are one.
fn expand(text: &str, find: impl Fn(&str) -> Option<String>) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once('$') {
        out.push_str(before);
        rest = after;
        if after.is_empty() {
            out.push('$');
        } else if let Some(r) = after.strip_prefix('$') {
            out.push('$');
            rest = r;
        } else {
            let name = if let Some(braces) = after.strip_prefix('{') {
                let end = braces.find('}').unwrap_or(braces.len());
                rest = braces.get(end + 1..).unwrap_or_default();
                &braces[..end]
            } else {
                let end = after.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(after.len());
                rest = &after[end..];
                &after[..end]
            };
            let known = || match name {
                "QT_DATA_HOME" => Some(folder("XDG_DATA_HOME", ".local/share")),
                "QT_CONFIG_HOME" => Some(folder("XDG_CONFIG_HOME", ".config")),
                "QT_CACHE_HOME" => Some(folder("XDG_CACHE_HOME", ".cache")),
                _ => None,
            };
            let value = find(name).filter(|v| !v.is_empty()).or_else(|| Some(known()?.to_string_lossy().into_owned()));
            out.push_str(&value.unwrap_or_default());
        }
    }
    out + rest
}

#[cfg(test)]
mod tests;
