// SPDX-FileCopyrightText: 2006, 2007 Thomas Braxton <kde.braxton@gmail.com>
// SPDX-FileCopyrightText: 1999 Preston Brown <pbrown@kde.org>
// SPDX-FileCopyrightText: 1997-1999 Matthias Kalle Dalheimer <kalle@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's settings files. The system's files give the defaults, the user's file overrides them, `[$i]` forbids that.
//! Saving reads the user's file again and changes only what was set here, so nobody's changes get lost.
use crate::qt;
use crate::text::languages;
use anyhow::{Context, Result, bail};
use async_channel::{Receiver, Sender};
use rustix::fs::FlockOperation;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt, PermissionsExt, fchown};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use std::{env, thread};

/// Separates the names of groups inside groups.
pub const INSIDE: char = '\x1d';
const NO_GROUP: &str = "<default>";
/// What all programs share. The system has two files for that, the second wins.
const SHARED: [&str; 2] = ["system.kdeglobals", "kdeglobals"];
/// Only knows what has been read and written with it.
const VERSION: &str = "$Version";
/// The languages that Qt knows, each with its countries, the most usual one first
const PLACES: &str = include_str!("config/places");
/// Old names of languages
const OLD: [(&str, &str); 7] = [("in", "id"), ("iw", "he"), ("ji", "yi"), ("mo", "ro"), ("no", "nb"), ("sh", "sr"), ("tl", "fil")];

#[derive(Clone, Debug, Default, PartialEq)]
struct Entry {
    /// Nothing if a file says that the key is deleted.
    value: Option<Vec<u8>>,
    immutable: bool,
    expand: bool,
    /// For one country, not for everybody with that language
    country: bool,
}

#[derive(Clone, Debug, Default)]
struct Group {
    immutable: bool,
    entries: BTreeMap<Name, Entry>,
}

/// In this order in a file, if the key is the same
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Language {
    /// The user's
    Own,
    /// It is a part of the key then, as in `Name[fr]`.
    Other,
    #[default]
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Name {
    key: Vec<u8>,
    language: Language,
}

impl Name {
    fn own(key: &str) -> Self { Self { key: key.into(), language: Language::Own } }
}

impl From<&str> for Name {
    fn from(key: &str) -> Self { Self { key: key.into(), language: Language::None } }
}

#[derive(Clone, Debug, Default)]
struct Map {
    immutable: bool,
    groups: BTreeMap<String, Group>,
    /// Whether it is what counts without the user's changes, and also knows what the system takes away
    usual: bool,
    /// What the system takes away for good without having had it. Its own files can't bring it back, but the user can.
    gone: BTreeSet<(String, Name)>,
    /// Whether it is written again, so that names of groups with bytes that aren't text have to stay what they are
    is_exact: bool,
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
    user: PathBuf,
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
    let list = env::var_os("XDG_CONFIG_DIRS").unwrap_or_default();
    let all: Vec<_> = env::split_paths(&list).filter(|p| p.is_absolute()).collect();
    if all.is_empty() { vec!["/etc/xdg".into()] } else { all }
}

/// The language and the country of the settings, as in `Name[de_DE]`. Not always those from the variables: Qt takes the
/// usual country if it doesn't know this one, and calls everything unknown "C".
pub fn place(name: &str) -> String {
    let (language, others) = parts(name);
    let Some(countries) = PLACES.lines().find_map(|l| l.strip_prefix(&*language)?.strip_prefix(' ')) else { return "C".into() };
    let wanted = others.iter().find(|p| countries.split(' ').any(|c| c == **p));
    format!("{language}_{}", wanted.map(|w| &**w).or(countries.split(' ').next()).unwrap_or_default())
}

/// The language by its present name, and everything else, like the country
fn parts(name: &str) -> (String, Vec<String>) {
    let mut parts = name.split(['.', '@']).next().unwrap_or_default().split(['_', '-']);
    let language = parts.next().unwrap_or_default().to_lowercase();
    let language = OLD.iter().find(|(old, _)| *old == language).map_or(language, |(_, new)| (*new).into());
    (language, parts.map(str::to_uppercase).collect())
}

/// Whether the second name says all that the first one does, like `de_AT` and `de`
fn is_said_by(short: &str, long: &str) -> bool {
    let ((language, wanted), (other, there)) = (parts(short), parts(long));
    let is_country = |p: &&String| PLACES.lines().any(|l| l.split(' ').skip(1).any(|c| c == **p));
    language == other && wanted.iter().filter(is_country).all(|p| there.contains(p))
}

/// The user's language and country, as in `Name[de_DE]`, or "C" for none
pub fn own_place() -> &'static str {
    static PLACE: LazyLock<String> = LazyLock::new(|| {
        let set = |name| env::var(name).ok().filter(|v| !v.is_empty());
        match ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set) {
            // With `LANGUAGE=de`, somebody in Austria stays there.
            Some(first) if !["C", "POSIX"].contains(&&*first) => {
                let list = set("LANGUAGE").unwrap_or_default();
                place(list.split(':').next().filter(|l| !l.is_empty() && !is_said_by(l, &first)).unwrap_or(&first))
            }
            _ => "C".into(),
        }
    });
    &PLACE
}

/// Whether what is for this language is for the user. "C" means American English there.
fn is_own(language: &[u8]) -> bool {
    let own = own_place();
    language == own.as_bytes() || own.split('_').next().is_some_and(|l| l.as_bytes() == language) || own == "en_US" && language.starts_with(b"C")
}

impl Config {
    /// The settings `name`, on top of those that all programs share (kdeglobals).
    pub fn open(name: &str) -> Self { Self::at(name, user_folder(), system_folders(), true) }

    pub fn without_globals(name: &str) -> Self { Self::at(name, user_folder(), system_folders(), false) }

    /// What a program wants to remember and nobody sets.
    pub fn state(name: &str) -> Self { Self::at(name, folder("XDG_STATE_HOME", ".local/state"), Vec::new(), false) }

    /// Folders that somebody else chose. The first of the system's wins. With a whole path as its name, only this file counts.
    pub fn at(name: &str, user: PathBuf, system: Vec<PathBuf>, globals: bool) -> Self {
        let mut config = Self {
            name: name.into(),
            file: user.join(name),
            user,
            system,
            globals,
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
        files.iter().for_each(|f| config.now.read(f, false));
        config
    }

    /// The text of a whole file, for whoever has no file
    pub fn parse(text: &str) -> Self {
        let mut config = Self::of(&[]);
        config.now.parse(text.as_bytes(), false);
        config
    }

    /// All that is in a file, by group and key. Without a value if there is more to it: a language, a lock, variables, or
    /// that it's deleted.
    pub fn all(&self) -> Vec<(String, String, Option<String>)> {
        let one = |group: &String, name: &Name, entry: &Entry| {
            let is_plain = name.language == Language::None && !entry.immutable && !entry.expand;
            let value = entry.value.as_ref().filter(|_| is_plain).and_then(|v| String::from_utf8(v.clone()).ok());
            (group.clone(), String::from_utf8_lossy(&name.key).into_owned(), value)
        };
        self.now.groups.iter().flat_map(|(group, g)| g.entries.iter().map(move |(name, entry)| one(group, name, entry))).collect()
    }

    /// What a file with all of this has in it
    pub fn written(&self) -> Vec<u8> { self.now.write() }

    /// Read everything again. Forgets what has not been saved.
    pub fn reload(&mut self) {
        self.changes.clear();
        self.reverted.clear();
        self.global = Map::default();
        let mut maps = [Map::default(), Map { usual: true, ..Map::default() }];
        let read = |maps: &mut [Map; 2], file: PathBuf| maps.iter_mut().for_each(|m| m.read(&file, true));
        let system = |maps: &mut [Map; 2], name: &str| self.system.iter().rev().for_each(|d| read(maps, d.join(name)));
        let unlock = |maps: &mut [Map; 2]| maps.each_mut().map(|m| std::mem::take(&mut m.immutable))[0];

        let is_whole = Path::new(&self.name).is_absolute();
        let file = if is_whole { fs::canonicalize(&self.file).ok() } else { None };
        let is_shared = file.as_ref().unwrap_or(&self.file).as_os_str() == self.user.join(SHARED[1]).as_os_str();
        if is_shared || self.globals {
            SHARED.iter().for_each(|name| system(&mut maps, name));
        }
        // Who locks what all programs share doesn't lock the settings of each one.
        let are_globals_locked = !is_shared && unlock(&mut maps);
        if !is_shared && !is_whole {
            system(&mut maps, &self.name);
        }
        let mut is_locked = unlock(&mut maps);
        if (is_shared && !is_locked) || (self.globals && !is_shared && !are_globals_locked) {
            read(&mut maps, self.user.join(SHARED[0]));
            if is_shared {
                is_locked = unlock(&mut maps);
            } else {
                let theirs = self.user.join(SHARED[1]);
                self.global.read(&theirs, false);
                maps[0].read(&theirs, false);
                unlock(&mut maps);
            }
        }
        [self.now, self.defaults] = maps;
        self.now.immutable = is_locked;
        self.now.read(&self.file, false);
    }

    pub fn text(&self, group: &str, key: &str) -> Option<String> { self.now.text(group, &key.into()) }

    /// For people to read: in their language, if the file has it.
    pub fn translated(&self, group: &str, key: &str) -> Option<String> {
        let one = |language: String| {
            let other = || Name { key: format!("{key}[{language}]").into(), language: Language::Other };
            self.now.text(group, &if is_own(language.as_bytes()) { Name::own(key) } else { other() })
        };
        languages().into_iter().find_map(one).or_else(|| self.text(group, key))
    }

    /// All groups with something in them, without those inside others.
    pub fn groups(&self) -> Vec<String> {
        let full = self.now.groups.iter().filter(|(_, g)| g.entries.values().any(|e| e.value.is_some()));
        let mut all: Vec<_> = full.filter_map(|(name, _)| name.split(INSIDE).next()).filter(|g| *g != NO_GROUP).map(str::to_owned).collect();
        all.dedup();
        all
    }

    /// The groups right inside this one that have something in them, also further inside.
    pub fn inside(&self, group: &str) -> Vec<String> {
        let full = self.now.groups.iter().filter(|(_, g)| g.entries.values().any(|e| e.value.is_some()));
        let mut all: Vec<_> = full.filter_map(|(name, _)| name.strip_prefix(group)?.strip_prefix(INSIDE)?.split(INSIDE).next()).map(str::to_owned).collect();
        all.dedup();
        all
    }

    /// All keys of a group that have a value, without translations.
    pub fn keys(&self, group: &str) -> Vec<String> {
        let entries = self.now.groups.get(group).into_iter().flat_map(|g| &g.entries);
        entries.filter(|(n, e)| n.language == Language::None && e.value.is_some()).map(|(n, _)| String::from_utf8_lossy(&n.key).into_owned()).collect()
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

    /// As it is in the file, maybe with variables like `$HOME`.
    pub fn set_raw(&mut self, group: &str, key: &str, value: String, has_variables: bool) { self.change(group, key, Some(value), has_variables); }

    /// Like `set`, but writes nothing where the program would come to the same value anyway. A key that the user has deleted has
    /// the value of the program, not of the system.
    pub fn set_unless<T: Value + PartialEq + Clone>(&mut self, group: &str, key: &str, value: &T, built_in: T) {
        // Ours read what is there for everybody, KDE's what is there for the user's language.
        let is_same = |text: Option<String>| text.and_then(|t| T::read(&t)).as_ref().unwrap_or(&built_in) == value;
        if self.is_fixed(group, key) || is_same(self.text(group, key)) && is_same(self.local(group, key)) {
            return;
        }
        // What the user has said for all programs would count as well if there was nothing here.
        let has_default = [&self.defaults, &self.global].iter().any(|m| m.groups.get(group).and_then(|g| g.find(key)?.raw()).is_some());
        if has_default || built_in != *value { self.set(group, key, value) } else { _ = self.revert(group, key) }
    }

    /// Takes the user's value away, so that the one of the system counts again. Also one that a lock of the system has made
    /// useless, but not one that is locked in the user's own file. Returns whether there was a value at all: KDE's programs tell
    /// the others then.
    pub fn revert(&mut self, group: &str, key: &str) -> bool {
        if self.is_fixed(group, key) && !self.defaults.is_fixed(group, key, &[]) {
            return false;
        }
        let key = Name::from(key);
        let Some(entries) = self.now.groups.get_mut(group).map(|g| &mut g.entries) else { return false };
        if self.now.immutable || !entries.contains_key(&key) {
            return false;
        }
        match self.defaults.groups.get(group).and_then(|g| g.entries.get(&key)) {
            Some(usual) => _ = entries.insert(key.clone(), usual.clone()),
            None => _ = entries.remove(&key),
        }
        self.changes.remove(&(group.into(), key.clone()));
        self.reverted.insert((group.into(), key))
    }

    pub fn delete(&mut self, group: &str, key: &str) { self.change(group, key, None, false); }

    /// With everything in it, in all languages, and the groups inside
    pub fn delete_group(&mut self, group: &str) {
        let inside = |n: &str| n.strip_prefix(group).is_some_and(|rest| rest.is_empty() || rest.starts_with(INSIDE));
        let all: Vec<_> = self.now.groups.iter().filter(|(n, _)| inside(n)).flat_map(|(n, g)| g.entries.keys().map(|k| (n.clone(), k.clone()))).collect();
        for (group, name) in all {
            if self.is_fixed(&group, &String::from_utf8_lossy(&name.key)) {
                continue;
            }
            let entry = Entry::default();
            self.now.groups.get_mut(&group).map(|g| g.entries.insert(name.clone(), entry.clone()));
            self.reverted.remove(&(group.clone(), name.clone()));
            self.changes.insert((group, name), entry);
        }
    }

    fn change(&mut self, group: &str, key: &str, value: Option<String>, expand: bool) {
        if key.is_empty() || self.is_fixed(group, key) {
            return;
        }
        let (name, value) = (Name::from(key), value.map(String::into_bytes));
        let old = self.now.groups.get(group).and_then(|g| g.entries.get(&name));
        if old.map_or(value.is_none(), |e| e.value == value && e.expand == expand) {
            return;
        }
        let entry = Entry { value, expand, ..Entry::default() };
        self.now.put(group, name.clone(), entry.clone(), false);
        self.reverted.remove(&(group.into(), name.clone()));
        self.changes.insert((group.into(), name), entry);
    }

    /// Whether nobody may change this key, or add it
    pub fn is_fixed(&self, group: &str, key: &str) -> bool { self.now.is_fixed(group, key, &[]) }

    /// Whether the user's file can be written, or made if there is none
    pub fn is_writable(&self) -> bool {
        let may_write = |path: &Path| rustix::fs::access(path, rustix::fs::Access::WRITE_OK).is_ok();
        match fs::metadata(&self.file) {
            // A folder with this name isn't looked at, unless somebody has said that it is this one.
            Ok(about) => may_write(&self.file) && if about.is_file() { File::open(&self.file).is_ok() } else { !about.is_dir() || Path::new(&self.name).is_relative() },
            Err(_) => self.file.ancestors().skip(1).find(|p| p.exists()).is_some_and(|p| p.is_dir() && may_write(p)),
        }
    }

    /// What KDE's programs read: for the user's language if there is something, and as it is in the file. Whether it has
    /// variables in it comes along.
    pub fn raw(&self, group: &str, key: &str) -> Option<(&[u8], bool)> { self.now.groups.get(group)?.find(key)?.raw() }

    /// The same as text
    pub fn local(&self, group: &str, key: &str) -> Option<String> { self.now.groups.get(group)?.find(key)?.text() }

    /// What is in the file for everybody, also if there is something for the user's language
    pub fn plain(&self, group: &str, key: &str) -> Option<(Vec<u8>, bool)> { self.now.groups.get(group)?.entries.get(&key.into())?.raw().map(|(value, has_variables)| (value.into(), has_variables)) }

    /// Groups with all that is in them, for people. Only the outer ones, as in KDE's. With `usual`, only what the system has,
    /// and its value.
    pub fn list(&self, usual: bool) -> Vec<(String, Vec<(String, String)>)> {
        let mut all = BTreeMap::<Vec<u16>, (String, Vec<_>)>::new();
        for (name, group) in self.now.groups.iter().chain(&self.defaults.groups) {
            let outer = name.split(INSIDE).next().unwrap_or_default();
            if group.entries.iter().any(|(n, e)| n.language != Language::Other && e.value.is_some()) && !["", NO_GROUP, VERSION].contains(&&**name) {
                all.entry(outer.encode_utf16().collect()).or_insert_with(|| (outer.into(), self.pairs(outer, usual)));
            }
        }
        all.into_values().collect()
    }

    /// All that is in a group, for the user's language if there is something. Here, a byte with the number zero is the end, and
    /// the first of two keys counts that are the same as text.
    pub fn entries(&self, group: &str) -> Vec<(String, String)> {
        let cut = |text: String| text.split('\0').next().unwrap_or_default().to_owned();
        let mut all = BTreeMap::new();
        for (name, entry) in self.now.groups.get(group).into_iter().flat_map(|g| &g.entries).filter(|(n, _)| n.language != Language::Other) {
            if let Some(text) = entry.text() {
                let key = cut(qt::text(&name.key));
                all.entry(key.encode_utf16().collect::<Vec<_>>()).or_insert((key, cut(text)));
            }
        }
        all.into_values().collect()
    }

    fn pairs(&self, group: &str, usual: bool) -> Vec<(String, String)> {
        let entries = self.now.groups.get(group).into_iter().flat_map(|g| &g.entries);
        let keys: BTreeSet<Vec<u16>> = entries.filter(|(n, e)| n.language != Language::Other && e.value.is_some()).map(|(n, _)| qt::text(&n.key).encode_utf16().collect()).collect();
        let from = if usual { &self.defaults } else { &self.now };
        let value = |key: &str| from.groups.get(group)?.find(key)?.text();
        keys.iter().filter_map(|k| {
            let key = String::from_utf16_lossy(k);
            // What isn't text in the file is another key as text, and that one has no value.
            let text = value(&key).or_else(|| (!usual).then(String::new))?;
            Some((key, text))
        }).collect()
    }

    /// Groups and keys that have got another value here, or none, and were not saved yet.
    pub fn changed(&self) -> Vec<(String, String)> {
        let all: BTreeSet<_> = self.changes.keys().chain(&self.reverted).collect();
        all.into_iter().map(|(group, name)| (group.clone(), String::from_utf8_lossy(&name.key).into_owned())).collect()
    }

    pub fn save(&mut self) -> Result<()> {
        if self.changes.is_empty() && self.reverted.is_empty() {
            return Ok(());
        }
        // Some people take the right to write away from their own files, so that no program changes them.
        if !self.is_writable() {
            bail!("{} may not be changed", self.file.display());
        }
        let file = fs::canonicalize(&self.file).unwrap_or_else(|_| self.file.clone());
        // A name can end with a slash. KDE makes this folder too, before it finds out that nothing fits in there.
        if let Some((folder, _)) = file.to_string_lossy().rsplit_once('/') {
            fs::create_dir_all(folder)?;
        }
        let _lock = Lock::new(&file, Duration::from_secs(45))?;
        // That can have taken a while.
        if !self.is_writable() {
            bail!("{} may not be changed", self.file.display());
        }
        let mut map = Map { is_exact: true, ..Map::default() };
        match fs::read(&file) {
            Ok(bytes) => map.parse(&bytes, false),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            // It would lose everything that is in there.
            Err(e) => return Err(e).with_context(|| format!("can't read {}", file.display())),
        }
        if map.immutable {
            bail!("{} may not be changed", file.display());
        }
        // Somebody can have locked a key since we have looked. It stays, and everything else is written.
        let others = [&self.defaults, &self.global];
        let locked: BTreeSet<_> = self.changes.keys().chain(&self.reverted).filter(|(group, name)| map.is_fixed(group, &String::from_utf8_lossy(&name.key), &others)).cloned().collect();
        for (group, key) in self.reverted.difference(&locked) {
            map.groups.get_mut(group).map(|g| g.entries.remove(key));
        }
        for ((group, key), entry) in self.changes.iter().filter(|(place, _)| !locked.contains(place)) {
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
        if let Some((_, name)) = locked.first() {
            bail!("{} may not be changed in {}", String::from_utf8_lossy(&name.key), file.display());
        }
        Ok(())
    }

    /// The same, while everything else goes on: another program can have the file for a long time.
    pub async fn saved(self) -> Result<()> { self.save_soon().recv().await? }

    /// Without waiting for it. One file is written after the other.
    pub fn save_soon(mut self) -> Receiver<Result<()>> { soon(move || self.save()) }

    /// Where D-Bus says that somebody changed these settings: a signal `ConfigChanged` of `org.kde.kconfig.notify`.
    pub fn bus_path(&self) -> String {
        let letter = |c: u16| char::from_u32(c.into()).filter(|c| c.is_ascii_alphanumeric() || *c == '/').unwrap_or('_');
        format!("/{}", self.name.encode_utf16().map(letter).collect::<String>())
    }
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

/// Nobody ever sees half of the new text. If there is neither a file nor a text, it stays that way. A link stays, because
/// some people keep their settings somewhere else.
pub fn replace(file: &Path, text: &[u8]) -> Result<()> {
    let is_link = file.is_symlink();
    let file = &end_of(file);
    if is_link && let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let old = fs::metadata(file).ok();
    let me = rustix::process::getuid();
    let theirs = old.as_ref().filter(|m| m.uid() != me.as_raw()).map(|m| (m.uid(), m.gid()));
    if old.as_ref().is_some_and(|m| !m.is_file()) {
        // There is nothing to lose in something like /dev/null, but it has to stay.
        return Ok(fs::write(file, text)?);
    } else if theirs.is_some() && !me.is_root() {
        return write_over(file, text);
    }
    let is_for_all = file.starts_with("/etc/xdg");
    if text.is_empty() && old.is_none() && !is_for_all {
        return Ok(());
    }
    // The administrator may write everywhere, and Qt takes that for a right of the owner.
    let always = if me.is_root() && theirs.is_none() { 0o600 } else { 0 };
    let mode = old.map_or(if is_for_all { 0o644 } else { 0o600 }, |m| m.permissions().mode() & 0o777 | always);
    let (mut f, new) = beside(file)?;
    let written = (|| {
        f.write_all(text)?;
        // Only the administrator gets here with a file of somebody else, and gives the new one to them, too.
        if let Some((user, group)) = theirs {
            fchown(&f, Some(user), Some(group))?;
        }
        f.set_permissions(fs::Permissions::from_mode(mode))?;
        f.sync_all()?;
        fs::rename(&new, file)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&new);
    }
    Ok(written?)
}

/// A new file next to this one, with a name that nobody has yet: not even as a link, which would lead somewhere else.
fn beside(file: &Path) -> std::io::Result<(File, PathBuf)> {
    let mut n = 0;
    loop {
        let mut name = file.as_os_str().to_owned();
        name.push(format!(".{}", std::process::id()));
        if n > 0 {
            name.push(format!(".{n}"));
        }
        match File::options().write(true).create_new(true).mode(0o600).open(&name) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists && n < 99 => n += 1,
            new => return Ok((new?, name.into())),
        }
    }
}

/// For a file of somebody else, because a new one would be ours. If it doesn't work, what was there comes back.
fn write_over(file: &Path, text: &[u8]) -> Result<()> {
    let mut f = File::options().read(true).write(true).open(file)?;
    let mut old = Vec::new();
    f.read_to_end(&mut old)?;
    let write = |text: &[u8]| {
        f.write_all_at(text, 0)?;
        f.set_len(text.len() as u64)?;
        f.sync_all()
    };
    let written = write(text);
    if written.is_err() {
        let _ = write(&old);
    }
    Ok(written?)
}

/// Nobody else changes the file until what this gives back is gone.
pub fn lock(file: &Path, patience: Duration) -> Result<impl Drop> { Lock::new(file, patience) }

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
        let program = env::current_exe().map(|p| program_name(&p)).unwrap_or_default();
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

/// Also after an update has replaced its file
fn program_name(exe: &Path) -> String { exe.file_name().unwrap_or_default().to_string_lossy().trim_end_matches(" (deleted)").into() }

/// Nobody needs it for long. Who does has crashed, or the computer has.
fn remove_if_left(lock: &Path) {
    let Ok(open) = File::open(lock) else { return };
    let age = open.metadata().and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_else(|e| e.duration()));
    let text = fs::read_to_string(lock).unwrap_or_default();
    let is_gone = match text.lines().collect::<Vec<_>>()[..] {
        [owner, program, _, machine, boot, ..] => {
            let (now, process) = (this_start(), Path::new("/proc").join(owner));
            // Another program can have got its number.
            let is_other = fs::read_link(process.join("exe")).is_ok_and(|exe| program_name(&exe) != program);
            machine == now[0] && (boot != now[1] || !process.exists() || is_other)
        }
        _ => false,
    };
    if (is_gone || age.is_ok_and(|a| a > Duration::from_secs(20))) && is_free(&open) && is_at(&open, lock) {
        let _ = fs::remove_file(lock);
    }
}

impl Drop for Lock {
    fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
}

impl Entry {
    fn raw(&self) -> Option<(&[u8], bool)> { Some((self.value.as_ref()?, self.expand)) }

    fn text(&self) -> Option<String> {
        let (value, has_variables) = self.raw()?;
        Some(if has_variables { expanded(&qt::text(value)) } else { qt::text(value) })
    }
}

impl Group {
    /// For the user's language if there is something
    fn find(&self, key: &str) -> Option<&Entry> { self.entries.get(&Name::own(key)).or_else(|| self.entries.get(&key.into())) }
}

impl Map {
    /// `system` if it isn't the user's file. Then the system's other files may still change what it locks.
    fn read(&mut self, file: &Path, system: bool) {
        // A pipe or a link to a device in one of the folders would make everybody wait for good.
        let is_endless = !["/dev/stdin", "/dev/fd", "/proc/self/fd"].iter().any(|f| file.starts_with(f)) && file.metadata().is_ok_and(|m| !m.is_file());
        if self.immutable || is_endless {
            return;
        }
        if let Ok(bytes) = fs::read(file) {
            self.parse(&bytes, system);
        }
    }

    fn text(&self, group: &str, key: &Name) -> Option<String> { self.groups.get(group)?.entries.get(key)?.text() }

    /// A group that is in the `others` is there, too.
    fn is_fixed(&self, group: &str, key: &str, others: &[&Map]) -> bool {
        let mut is_locked = self.immutable;
        let marked = |group: &str| self.groups.get(group).is_some_and(|g| g.immutable);
        // Who locks a group also means those that somebody adds inside. Existing ones have a lock of their own.
        for end in group.match_indices(INSIDE).map(|(at, _)| at).chain([group.len()]) {
            if self.is_there(&group[..end]) || others.iter().any(|m| m.is_there(&group[..end])) {
                is_locked = self.immutable || marked(&group[..end]);
            }
        }
        let entry = self.groups.get(group).and_then(|g| g.find(key));
        // KDE's doesn't write into a locked group without anything in it, either, but says that it did.
        is_locked || marked(group) || entry.is_some_and(|e| e.immutable)
    }

    /// Whether a group, or one inside, has something in it
    fn is_there(&self, name: &str) -> bool {
        let inside = |n: &str| n.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with(INSIDE));
        let has_some = |g: &Group| g.entries.iter().any(|(n, e)| n.language != Language::Other && e.value.is_some());
        self.groups.range(name.to_owned()..).take_while(|(n, _)| n.starts_with(name)).any(|(n, g)| inside(n) && has_some(g))
    }

    fn put(&mut self, group: &str, name: Name, entry: Entry, system: bool) {
        if system && self.gone.contains(&(group.into(), name.clone())) {
            return;
        }
        let place = group;
        let group = self.groups.entry(group.into()).or_default();
        let Some(old) = group.entries.get_mut(&name) else {
            // What the system takes away without having it doesn't count, not even with a lock.
            if !group.immutable && (!system || self.usual || entry.value.is_some()) {
                group.entries.insert(name, entry);
            } else if entry.immutable && entry.value.is_none() {
                self.gone.insert((place.into(), name));
            }
            return;
        };
        if old.immutable || name.language != Language::None && old.country && !entry.country {
            return;
        }
        *old = entry;
        // It was the translation of another value. A key can also be called like a translation, `Name[fr]`: KDE confuses the two.
        if name.language == Language::None {
            for language in [Language::Own, Language::Other] {
                group.entries.remove(&Name { language, ..name.clone() });
            }
        }
    }

    /// Add what a file says to what is already known.
    fn parse(&mut self, bytes: &[u8], system: bool) {
        // Some editors put this mark at the start. The first group would not be one with it.
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let (mut file_fixed, mut fixed, mut skip) = (false, false, false);
        let (mut group, mut closed) = (NO_GROUP.to_owned(), Vec::new());
        'lines: for line in bytes.split(|&b| b == b'\n').map(trim) {
            if line.is_empty() || line[0] == b'#' {
                continue;
            }
            if line[0] == b'[' {
                fixed = file_fixed;
                let Some((name, is_fixed)) = header(line) else { continue };
                // Without a name it is about the whole file.
                file_fixed |= is_fixed && name.is_empty();
                fixed |= is_fixed && !name.is_empty();
                group = if self.is_exact { with_odd(&name) } else { qt::text(&name) };
                skip = !system && self.groups.get(&group).is_some_and(|g| g.immutable);
                if fixed && !skip {
                    closed.push(group.clone());
                }
                continue;
            }
            if skip {
                continue;
            }
            let (mut key, value) = match line.iter().position(|&b| b == b'=') {
                Some(at) => (trim(&line[..at]), Some(trim(&line[at + 1..]))),
                None => (line, None),
            };
            let (mut entry, mut language) = (Entry { immutable: fixed, ..Entry::default() }, None);
            // `key[language][$options]`
            while let Some(start) = key.iter().rposition(|&b| b == b'[') {
                let Some(end) = key[start..].iter().position(|&b| b == b']') else { continue 'lines };
                let inside = &key[start + 1..start + end];
                key = &key[..start];
                if let Some(options) = inside.strip_prefix(b"$") {
                    // KDE's writes `[$di]` and forgets the lock when it reads that.
                    entry.immutable |= options.contains(&b'i');
                    entry.expand |= options.contains(&b'e');
                    // Nothing before it counts: a language belongs to the key.
                    if options.contains(&b'd') {
                        let name = Name { key: unescape(key), language: Language::None };
                        if !name.key.is_empty() {
                            self.put(&group, name, Entry { expand: false, ..entry }, system);
                        }
                        continue 'lines;
                    }
                } else if language.replace(inside).is_some() {
                    continue 'lines;
                }
            }
            let (Some(value), mut key) = (value, unescape(key)) else { continue };
            if key.is_empty() {
                continue;
            }
            entry.value = Some(unescape(value));
            entry.country = language.is_some_and(|l| l.contains(&b'_'));
            let language = match language {
                None => Language::None,
                Some(l) if l.is_empty() || is_own(l) => Language::Own,
                Some(l) => {
                    key.extend([b"[", l, b"]"].concat());
                    Language::Other
                }
            };
            self.put(&group, Name { key, language }, entry, system);
        }
        for group in closed {
            self.groups.entry(group).or_default().immutable = true;
        }
        self.immutable |= file_fixed;
    }

    fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        // Also a lock on nothing means something.
        let mut groups: Vec<_> = self.groups.iter().filter(|(_, g)| !g.entries.is_empty() || g.immutable).collect();
        groups.sort_by_cached_key(|(name, _)| (*name != NO_GROUP, name.encode_utf16().collect::<Vec<_>>()));
        for (name, group) in groups {
            // KDE loses `[]` as well.
            if name != NO_GROUP && !name.is_empty() {
                if !out.is_empty() {
                    out.push(b'\n');
                }
                let mut parts = name.split(INSIDE).peekable();
                while let Some(part) = parts.next() {
                    out.push(b'[');
                    // At the end it would look like an option.
                    let option = part.strip_prefix('$').filter(|p| parts.peek().is_none() && p.len() < 10 && p.bytes().all(|b| b.is_ascii_lowercase()));
                    out.extend(option.map_or(b"" as &[u8], |_| b"\\x24"));
                    escape(&without_odd(option.unwrap_or(part)), Kind::Group, &mut out);
                    out.push(b']');
                }
                out.extend(if group.immutable { b"[$i]\n" as &[u8] } else { b"\n" });
            }
            for (Name { key, language }, entry) in &group.entries {
                // Where the language begins
                let end = key.iter().rposition(|&b| b == b'[').filter(|_| *language == Language::Other).unwrap_or(key.len());
                escape(&key[..end], Kind::Key, &mut out);
                out.extend(&key[end..]);
                if *language == Language::Own && own_place() != "C" {
                    out.extend(format!("[{}]", own_place()).bytes());
                }
                let flag = |on, letter: &'static str| if on { letter } else { "" };
                let options = [flag(entry.immutable, "i"), flag(entry.value.is_none(), "d"), flag(entry.expand, "e")].concat();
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

/// Without space at the ends. For KDE more counts as space than for Rust.
fn trim(text: &[u8]) -> &[u8] {
    let is_ink = |b: &u8| !b.is_ascii_whitespace() && *b != 0x0b;
    let start = text.iter().position(is_ink).unwrap_or(text.len());
    &text[start..text.iter().rposition(is_ink).map_or(start, |end| end + 1)]
}

/// `[group][inside][$i]`: the name, and whether it may be changed
fn header(line: &[u8]) -> Option<(Vec<u8>, bool)> {
    let (mut name, mut fixed, mut rest) = (Vec::new(), false, line);
    while let Some(part) = rest.strip_prefix(b"[") {
        let end = part.iter().position(|&b| b == b']')?;
        rest = &part[end + 1..];
        if &part[..end] == b"$i" && rest.is_empty() {
            fixed = true;
        } else {
            if !name.is_empty() {
                name.push(INSIDE as u8);
            }
            name.extend(unescape(&part[..end]));
        }
    }
    Some((name, fixed))
}

/// Unicode has the last 256 of these for nobody. Here they are bytes that aren't text.
const ODD: u32 = 0x10_ff00;

/// As text for everybody, two names with different odd bytes would be the same.
fn with_odd(name: &[u8]) -> String {
    let odd = |bytes: &[u8]| bytes.iter().filter_map(|b| char::from_u32(ODD + u32::from(*b))).collect::<String>();
    name.utf8_chunks().map(|c| c.valid().to_owned() + &odd(c.invalid())).collect()
}

fn without_odd(name: &str) -> Vec<u8> {
    let mut letter = [0; 4];
    name.chars().flat_map(|c| u32::from(c).checked_sub(ODD).map_or_else(|| c.encode_utf8(&mut letter).as_bytes().to_vec(), |b| vec![b as u8])).collect()
}

fn unescape(text: &[u8]) -> Vec<u8> {
    if !text.contains(&b'\\') {
        return text.into();
    }
    let text = trim(text);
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
            Some(b'\\') => out.push(b'\\'),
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
                // KDE gives up here, and what is already done has moved to the front. Its programs all see this.
                out.push(b'\\');
                out.extend(&text[out.len()..]);
                break;
            }
            None => {}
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

/// How many bytes the first letter has, and whether it is one. The halves of letters from other encodings count.
fn letter(text: &[u8]) -> (usize, bool) {
    let first = text[0];
    let len = match first {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return (1, first < 0x80),
    };
    let fits = |at: usize, b: u8| b & 0xc0 == 0x80 && (at > 1 || !matches!((first, b), (0xe0, ..0xa0) | (0xf0, ..0x90) | (0xf4, 0x90..)));
    let count = 1 + text.iter().enumerate().skip(1).take(len - 1).take_while(|(at, b)| fits(*at, **b)).count();
    (count, count == len)
}

fn escape(text: &[u8], kind: Kind, out: &mut Vec<u8>) {
    let (start, mut rest) = (out.len(), text);
    while let Some(&first) = rest.first() {
        let (count, is_letter) = letter(rest);
        let (now, later) = rest.split_at(count);
        rest = later;
        let is_hidden = match first {
            b'=' => kind == Kind::Key,
            b'[' | b']' => kind != Kind::Value,
            0x7f => kind == Kind::Value,
            // Only values can be something else than text.
            0x80..=0xc1 | 0xf5.. => kind == Kind::Value,
            _ => !is_letter || first < b' ',
        };
        match first {
            b'\n' => out.extend(b"\\n"),
            b'\t' => out.extend(b"\\t"),
            b'\r' => out.extend(b"\\r"),
            b'\\' => out.extend(b"\\\\"),
            _ if is_hidden => out.extend(now.iter().flat_map(|b| format!("\\x{b:02x}").into_bytes())),
            _ => out.extend(now),
        }
    }
    if kind == Kind::Key && out.get(start) == Some(&b'#') {
        // The line would be a comment.
        out.splice(start..=start, *b"\\x23");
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

/// With the variables in it
pub fn expanded(text: &str) -> String { expand(text, |v| env::var_os(v).map(|v| qt::text(v.as_encoded_bytes()))) }

/// What `expand` turns into this path.
fn below_home(path: &str, home: &str) -> String { with_home(&path.replace('$', "$$"), home) }

fn with_home(path: &str, home: &str) -> String {
    match path.strip_prefix(home) {
        Some(rest) if home.starts_with('/') && (rest.is_empty() || rest.starts_with('/')) => format!("$HOME{rest}"),
        _ => path.into(),
    }
}

/// With `$HOME` in place of the user's folder, for `set_raw`
pub fn from_home(path: &str) -> String { with_home(path, &env::var("HOME").unwrap_or_default()) }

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
                let end = after.find(|c: char| !(c.is_alphanumeric() && c <= '\u{ffff}' || c == '_')).unwrap_or(after.len());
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
