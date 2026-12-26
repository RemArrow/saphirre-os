// SPDX-FileCopyrightText: 2002-2004 George Staikos <staikos@kde.org>
// SPDX-FileCopyrightText: 2008 Michael Leupold <lemma@confuego.org>
// SPDX-FileCopyrightText: 2021 Slava Aseev <nullptrnine@basealt.ru>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! All wallets with their entries, without anything of the bus or of windows.
//!
//! Programs know entries by numbers that only count until we end. A `place` is where one is in the file: its folder and
//! its name, with a slash between them.
use crate::file::{self, Attempt, DATA, Entry, Folders, Lock, PAIRS, Problem, SIZE, SMALLEST};
use crate::names;
use crate::notes::{About, Notes};
use anyhow::{Context, Result, bail, ensure};
use saphirre_kde::config;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};
use zeroize::Zeroizing;

/// What KDE's programs call an entry. Others can find theirs with anything.
pub const FOLDER: &str = "server";
pub const NAME: &str = "user";
pub const KIND: &str = "type";
/// Who has thought of these names
pub const SCHEMA: &str = "xdg:schema";

pub const FILE: &str = "kwl";
const SALT: &str = "salt";
const LOCKED: &str = "it's locked";

/// Where the wallets are, and the files of each
pub fn folder() -> PathBuf {
    let home = || std::env::home_dir().unwrap_or_default().join(".local/share");
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(home).join("kwalletd")
}

/// To see whether somebody else has written a file
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stamp(u64, u64, Option<SystemTime>);

/// Everything about the files of one wallet, for a thread that may take its time
#[derive(Clone, Debug, PartialEq)]
pub struct Files {
    folder: PathBuf,
    name: String,
}

pub struct Opened {
    pub folders: Folders,
    pub lock: Lock,
    /// It should be written again, in the new format.
    pub is_old: bool,
    pub stamp: Option<Stamp>,
}

impl Files {
    pub fn new(folder: &Path, wallet: &str) -> Self { Self { folder: folder.into(), name: names::to_file(wallet) } }

    pub fn path(&self, kind: &str) -> PathBuf { self.folder.join(format!("{}.{kind}", self.name)) }

    fn notes(&self) -> PathBuf { self.folder.join(format!("{}_attributes.json", self.name)) }

    pub fn stamp(&self) -> Option<Stamp> { fs::metadata(self.path(FILE)).ok().map(|m| Stamp(m.ino(), m.len(), m.modified().ok())) }

    /// Whether there is something in it
    pub fn is_wallet(&self) -> bool { fs::metadata(self.path(FILE)).is_ok_and(|m| m.len() >= SMALLEST) }

    pub fn open(&self, with: &Attempt) -> Result<Opened, Problem> {
        let stamp = self.stamp();
        let all = fs::read(self.path(FILE)).map_err(|_| Problem::CantRead)?;
        let salt = if matches!(with, Attempt::Password(_)) { fs::read(self.path(SALT)).unwrap_or_default() } else { Vec::new() };
        let (folders, mut lock, is_old) = file::open(&all, &salt, with)?;
        if let Attempt::Password(password) = with && is_old && salt.is_empty() && matches!(lock, Lock::Key(_)) {
            // It's from KDE 4, and in the new format nobody could open it without one.
            lock = self.key(password).map_err(|_| Problem::CantRead)?;
        }
        Ok(Opened { folders, lock, is_old, stamp })
    }

    /// The key for a password. The login makes the same from it, with the same salt.
    pub fn key(&self, password: &str) -> Result<Lock> {
        let path = self.path(SALT);
        let mut salt = fs::read(&path).unwrap_or_default();
        if salt.is_empty() {
            ensure!(!self.is_wallet() || self.is_old(), "{} is missing", path.display());
            salt = vec![0; SIZE];
            getrandom::fill(&mut salt)?;
            fs::create_dir_all(&self.folder)?;
            let mut file = File::options().write(true).create(true).truncate(true).mode(0o600).open(&path)?;
            file.write_all(&salt)?;
            // Without it, nobody can open the wallet.
            file.sync_all()?;
        }
        Ok(Lock::Key(file::key(password, &salt)))
    }

    /// Those from KDE 4 had no salt.
    fn is_old(&self) -> bool { fs::read(self.path(FILE)).is_ok_and(|all| all.get(13) == Some(&0)) }

    /// All or nothing. What was written is read again before it takes the place of what is there.
    pub fn write(&self, folders: &Folders, lock: &Lock) -> Result<Option<Stamp>> {
        let all = file::close(folders, lock)?;
        if let Lock::Key(_) = lock {
            let salt = self.path(SALT);
            ensure!(fs::metadata(&salt).is_ok_and(|m| m.len() > 0), "{} is missing", salt.display());
            let again = file::open(&all, &[], &Attempt::Lock(lock.clone()))?;
            ensure!(again.0 == *folders, "what is written isn't what it should be");
        }
        fs::create_dir_all(&self.folder)?;
        // It can be a link to somewhere else.
        let path = self.path(FILE);
        let path = fs::canonicalize(&path).unwrap_or(path);
        if let Ok(about) = fs::metadata(&path) && about.mode() & 0o77 != 0 {
            let _ = fs::set_permissions(&path, Permissions::from_mode(0o600));
        }
        config::replace(&path, &all)?;
        Ok(self.stamp())
    }

    pub fn write_notes(&self, text: &[u8]) -> Result<()> {
        fs::create_dir_all(&self.folder)?;
        Notes::write(&self.notes(), text)
    }

    /// At no time is there a wallet without its salt.
    fn rename(&self, new: &Self) -> Result<()> {
        ensure!(!new.path(FILE).exists(), "{} is there already", new.path(FILE).display());
        let salt = self.path(SALT);
        if salt.exists() {
            fs::copy(&salt, new.path(SALT))?;
            File::open(new.path(SALT))?.sync_all()?;
        }
        fs::rename(self.path(FILE), new.path(FILE))?;
        let _ = fs::rename(self.notes(), new.notes());
        let _ = fs::remove_file(salt);
        Ok(())
    }

    fn delete(&self) -> Result<()> {
        fs::remove_file(self.path(FILE))?;
        for file in [self.path(SALT), self.notes()] {
            match fs::remove_file(&file) {
                Err(e) if e.kind() != ErrorKind::NotFound => eprintln!("{}: {e}", file.display()),
                _ => {}
            }
        }
        Ok(())
    }
}

/// What a wallet has while it's open
pub struct Open {
    pub folders: Folders,
    pub lock: Lock,
    pub stamp: Option<Stamp>,
    pub used: Instant,
}

/// Where something is, whatever the slashes in it stand for
fn find<'a>(folders: &'a Folders, place: &str) -> Option<(&'a str, &'a str)> {
    place.match_indices('/').find_map(|(at, _)| {
        let (folder, entries) = folders.get_key_value(&place[..at])?;
        Some((&**folder, &**entries.get_key_value(&place[at + 1..])?.0))
    })
}

pub struct Wallet {
    pub name: String,
    pub notes: Notes,
    /// By number
    pub entries: BTreeMap<u32, String>,
    next: u32,
    pub open: Option<Open>,
    /// Since when there's something that isn't in the files
    pub changed: Option<Instant>,
}

/// What others want to hear about. Wallets are known by their path on the bus.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Wallet(String),
    /// With its name
    NoWallet(String, String),
    /// It's open now.
    Open(String),
    Locked(String),
    /// With what KDE's programs call it, and whether it's the first one in its folder
    Entry(String, u32, Called, bool),
    Changed(String, u32, Called),
    /// The last one of its folder?
    NoEntry(String, u32, Called, bool),
}

/// A folder and a name. Not all programs have that.
pub type Called = Option<(String, String)>;

impl Wallet {
    fn new(folder: &Path, name: &str) -> Self {
        let notes = Notes::read(&Files::new(folder, name).notes());
        let entries: BTreeMap<u32, String> = (0..).zip(notes.places().map(str::to_owned)).collect();
        Self { name: name.into(), next: entries.len() as u32, entries, notes, open: None, changed: None }
    }

    fn number(&self, place: &str) -> Option<u32> { self.entries.iter().find(|(_, p)| *p == place).map(|(n, _)| *n) }

    fn add(&mut self, place: String) -> u32 {
        self.next += 1;
        self.entries.insert(self.next - 1, place);
        self.next - 1
    }

    pub fn place(&self, number: u32) -> Result<&str> { Ok(self.entries.get(&number).context("no such entry")?) }

    pub fn called(&self, place: &str) -> Called { Some((self.notes.one(place, FOLDER)?.into(), self.notes.one(place, NAME)?.into())) }

    /// The folders that KDE's programs see
    pub fn folders(&self) -> BTreeSet<&str> { self.notes.places().filter_map(|p| self.notes.one(p, FOLDER)).collect() }

    pub fn names(&self, folder: &str) -> BTreeSet<&str> { self.notes.places().filter(|p| self.notes.one(p, FOLDER) == Some(folder)).filter_map(|p| self.notes.one(p, NAME)).collect() }

    fn has_folder(&self, folder: &str) -> bool { self.notes.places().any(|p| self.notes.one(p, FOLDER) == Some(folder)) }

    /// What KDE's programs mean with this. There can be several, if other programs have made them.
    pub fn all_called(&self, folder: &str, name: &str) -> Vec<u32> {
        let places = self.notes.places().filter(|p| self.notes.one(p, FOLDER) == Some(folder) && self.notes.one(p, NAME) == Some(name));
        places.filter_map(|p| self.number(p)).collect()
    }

    fn opened(&mut self) -> Result<&mut Open> {
        let open = self.open.as_mut().context(LOCKED)?;
        open.used = Instant::now();
        Ok(open)
    }

    pub fn read(&mut self, number: u32) -> Result<&Entry> {
        let place = self.place(number)?.to_owned();
        let open = self.opened()?;
        let (folder, name) = find(&open.folders, &place).context("it isn't in the wallet")?;
        Ok(&open.folders[folder][name])
    }

    /// Everything that was read from the file. Entries that are the same as before keep their numbers.
    fn fill(&mut self, path: &str, opened: Opened) -> Vec<News> {
        let mut news = Vec::new();
        let there: BTreeMap<String, &Entry> = opened.folders.iter().flat_map(|(folder, all)| all.iter().map(move |(name, e)| (format!("{folder}/{name}"), e))).collect();
        let gone: Vec<u32> = self.entries.iter().filter(|(_, p)| !there.contains_key(*p)).map(|(n, _)| *n).collect();
        for number in gone {
            news.extend(self.forget(path, number));
        }
        let known: BTreeSet<String> = self.entries.values().cloned().collect();
        news.extend(self.entries.iter().map(|(n, p)| News::Changed(path.into(), *n, self.called(p))));
        for (folder, all) in &opened.folders {
            for (name, entry) in all {
                let place = format!("{folder}/{name}");
                if !known.contains(&place) {
                    // KDE's programs can put something there without saying what it's for.
                    let kind = match entry.kind { DATA => "binary", PAIRS => "map", _ => "plaintext" };
                    let about = [(FOLDER, &**folder), (NAME, name), (KIND, kind)].map(|(k, v)| (k.into(), v.into())).into();
                    news.push(self.note(path, place, None, &about));
                }
            }
        }
        if opened.is_old || self.notes.is_new {
            self.changed.get_or_insert_with(Instant::now);
        }
        self.open = Some(Open { folders: opened.folders, lock: opened.lock, stamp: opened.stamp, used: Instant::now() });
        news
    }

    /// There is a new entry.
    fn note(&mut self, path: &str, place: String, kind: Option<&str>, about: &About) -> News {
        let is_first = about.get(FOLDER).is_some_and(|f| !self.has_folder(f));
        self.notes.set(&place, kind, about);
        let called = self.called(&place);
        News::Entry(path.into(), self.add(place), called, is_first)
    }

    /// There is one less.
    fn forget(&mut self, path: &str, number: u32) -> Option<News> {
        let place = self.entries.remove(&number)?;
        let (called, folder) = (self.called(&place), self.notes.one(&place, FOLDER).map(str::to_owned));
        self.notes.remove(&place);
        self.changed.get_or_insert_with(Instant::now);
        let is_last = folder.is_some_and(|f| !self.has_folder(&f));
        Some(News::NoEntry(path.into(), number, called, is_last))
    }

    /// Puts something in, under a name that is still free if it's a new one. It says what is new, and the number.
    pub fn put(&mut self, path: &str, number: Option<u32>, label: &str, kind: Option<&str>, about: &About, entry: Entry) -> Result<(u32, News)> {
        if let Some(number) = number {
            let place = self.place(number)?.to_owned();
            let open = self.opened()?;
            let (folder, name) = find(&open.folders, &place).map(|(f, n)| (f.to_owned(), n.to_owned())).context("it isn't in the wallet")?;
            open.folders.entry(folder).or_default().insert(name, entry);
            self.notes.set(&place, kind, about);
            self.changed.get_or_insert_with(Instant::now);
            return Ok((number, News::Changed(path.into(), number, self.called(&place))));
        }
        let (folder, name) = names::place(label);
        ensure!(!name.is_empty(), "it has no name");
        let open = self.open.as_mut().context(LOCKED)?;
        open.used = Instant::now();
        let all = open.folders.entry(folder.into()).or_default();
        // Other slashes could make the same place.
        let entries = &self.entries;
        let name = names::free(name, |n| all.contains_key(n) || entries.values().any(|p| p.strip_prefix(folder).and_then(|p| p.strip_prefix('/')) == Some(n)));
        let place = format!("{folder}/{name}");
        all.insert(name, entry);
        self.changed.get_or_insert_with(Instant::now);
        let news = self.note(path, place, kind, about);
        let News::Entry(_, number, ..) = news else { bail!("it isn't new") };
        Ok((number, news))
    }

    pub fn remove(&mut self, path: &str, number: u32) -> Result<News> {
        let place = self.place(number)?.to_owned();
        let open = self.opened()?;
        if let Some((folder, name)) = find(&open.folders, &place).map(|(f, n)| (f.to_owned(), n.to_owned())) {
            // KDE's keep the folder, too.
            open.folders.get_mut(&folder).and_then(|f| f.remove(&name));
        }
        self.forget(path, number).context("no such entry")
    }

    /// It gets another name in the file, too. People see that one in other programs.
    pub fn set_label(&mut self, path: &str, number: u32, label: &str, about: Option<&About>) -> Result<News> {
        let place = self.place(number)?.to_owned();
        let open = self.opened()?;
        let (folder, name) = find(&open.folders, &place).map(|(f, n)| (f.to_owned(), n.to_owned())).context("it isn't in the wallet")?;
        let mut new = place.clone();
        if names::entry_label(&place) != label {
            let (to, wanted) = names::place(label);
            ensure!(!wanted.is_empty(), "it has no name");
            let entry = open.folders.get_mut(&folder).and_then(|f| f.remove(&name)).context("it isn't in the wallet")?;
            let all = open.folders.entry(to.into()).or_default();
            let free = names::free(wanted, |n| all.contains_key(n));
            new = format!("{to}/{free}");
            all.insert(free, entry);
        }
        self.notes.rename(&place, &new);
        let about = about.cloned().unwrap_or_else(|| self.notes.about(&new));
        self.notes.set(&new, None, &about);
        let called = self.called(&new);
        self.entries.insert(number, new);
        self.changed.get_or_insert_with(Instant::now);
        Ok(News::Changed(path.into(), number, called))
    }

    pub fn set_about(&mut self, path: &str, number: u32, about: &About) -> Result<News> {
        let place = self.place(number)?.to_owned();
        self.opened()?;
        self.notes.set(&place, None, about);
        self.changed.get_or_insert_with(Instant::now);
        Ok(News::Changed(path.into(), number, self.called(&place)))
    }
}

/// What goes into the file for something that a program wants to have kept. Not all of them say the truth about it.
pub fn to_entry(bytes: &[u8], kind: &str, about: &About) -> Result<Entry> {
    let text = str::from_utf8(bytes);
    if about.get(KIND).is_some_and(|k| k == "map") && let Ok(pairs) = serde_json::from_slice(bytes) {
        return Ok(Entry::pairs(&pairs));
    }
    if kind.starts_with("text/") || about.get(SCHEMA).is_some_and(|s| s == "org.kde.KWallet.Password") {
        return Ok(Entry::password(text.context("it isn't a text, although the program says so")?));
    }
    Ok(Entry::data(bytes))
}

/// The other way round
pub fn from_entry(entry: &Entry) -> Zeroizing<Vec<u8>> {
    if let Some(text) = entry.as_password() {
        return Zeroizing::new(text.as_bytes().to_vec());
    }
    let pairs = entry.as_pairs().and_then(|p| serde_json::to_vec(&p).ok());
    pairs.map_or_else(|| entry.value.clone(), Zeroizing::new)
}

/// By their path on the bus
pub struct Safe {
    pub folder: PathBuf,
    pub all: BTreeMap<String, Wallet>,
}

impl Safe {
    pub fn new(folder: PathBuf) -> Self {
        let mut safe = Self { folder, all: BTreeMap::new() };
        safe.look();
        safe
    }

    pub fn files(&self, name: &str) -> Files { Files::new(&self.folder, name) }

    fn on_disk(&self) -> BTreeSet<String> {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        files.filter_map(|f| Some(names::from_file(f.file_name().to_str()?.strip_suffix(".kwl")?))).filter(|n| !n.is_empty()).collect()
    }

    pub fn path(&self, name: &str) -> Option<&str> { self.all.iter().find(|(_, w)| w.name == name).map(|(path, _)| &**path) }

    pub fn wallet(&mut self, path: &str) -> Result<&mut Wallet> { self.all.get_mut(path).context("no such wallet") }

    pub fn names(&self) -> Vec<String> { self.all.values().map(|w| w.name.clone()).collect() }

    pub fn is_open(&self, name: &str) -> bool { self.all.values().any(|w| w.name == name && w.open.is_some()) }

    fn add(&mut self, name: &str) -> News {
        let short = names::to_path(name);
        let mut path = short.clone();
        for n in 0.. {
            if !self.all.contains_key(&path) {
                break;
            }
            path = format!("{short}{n}");
        }
        self.all.insert(path.clone(), Wallet::new(&self.folder, name));
        News::Wallet(path)
    }

    /// Somebody can copy wallets here, or delete them.
    pub fn look(&mut self) -> Vec<News> {
        let there = self.on_disk();
        let gone: Vec<_> = self.all.extract_if(.., |_, w| !there.contains(&w.name)).collect();
        let mut news: Vec<News> = gone.into_iter().map(|(path, w)| News::NoWallet(path, w.name)).collect();
        for name in there {
            if self.path(&name).is_none() {
                news.push(self.add(&name));
            }
        }
        news
    }

    /// Its password was right, or it's a new one.
    pub fn opened(&mut self, name: &str, opened: Opened) -> Vec<News> {
        let mut news = Vec::new();
        let path = match self.path(name) {
            Some(path) => path.to_owned(),
            None => {
                news.push(self.add(name));
                self.path(name).unwrap_or_default().to_owned()
            }
        };
        if let Some(wallet) = self.all.get_mut(&path) {
            let was_open = wallet.open.is_some();
            news.extend(wallet.fill(&path, opened));
            if !was_open {
                news.push(News::Open(path));
            }
        }
        news
    }

    /// Everything has to be written before.
    pub fn lock(&mut self, path: &str) -> Option<News> {
        self.all.get_mut(path)?.open.take()?;
        Some(News::Locked(path.into()))
    }

    /// The name under which it is now. Another wallet can have this one already.
    pub fn rename(&mut self, path: &str, name: &str) -> Result<String> {
        let old = self.wallet(path)?.name.clone();
        let there = self.on_disk();
        let new = names::free(name, |n| there.contains(n));
        self.files(&old).rename(&self.files(&new))?;
        self.wallet(path)?.name.clone_from(&new);
        Ok(new)
    }

    pub fn delete(&mut self, path: &str) -> Result<News> {
        let name = self.wallet(path)?.name.clone();
        self.files(&name).delete()?;
        self.all.remove(path);
        Ok(News::NoWallet(path.into(), name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(folder: &str, name: &str, kind: &str) -> About { [(FOLDER, folder), (NAME, name), (KIND, kind)].map(|(k, v)| (k.into(), v.into())).into() }

    fn opened(folders: Folders, lock: &Lock) -> Opened { Opened { folders, lock: lock.clone(), is_old: false, stamp: None } }

    struct Place(tempfile::TempDir);

    impl Place {
        fn safe(&self) -> Safe { Safe::new(self.0.path().join("kwalletd")) }

        /// With one wallet
        fn new() -> (Self, Safe, Lock) {
            let place = Self(tempfile::tempdir().unwrap());
            let mut safe = place.safe();
            let files = safe.files("my/wallet");
            let lock = files.key("pass").unwrap();
            files.write(&Folders::new(), &lock).unwrap();
            assert_eq!(safe.look(), [News::Wallet("my_2fwallet".into())]);
            assert_eq!(safe.opened("my/wallet", opened(Folders::new(), &lock)), [News::Open("my_2fwallet".into())]);
            (place, safe, lock)
        }
    }

    const PATH: &str = "my_2fwallet";

    fn write(safe: &mut Safe) {
        let files = safe.files("my/wallet");
        let wallet = safe.wallet(PATH).unwrap();
        files.write_notes(&wallet.notes.text().unwrap()).unwrap();
        let open = wallet.open.as_ref().unwrap();
        files.write(&open.folders, &open.lock).unwrap();
    }

    #[test]
    fn put_read_remove() {
        let (place, mut safe, _) = Place::new();
        let w = safe.wallet(PATH).unwrap();
        let called = Some(("Passwords".to_owned(), "mail".to_owned()));
        let (first, news) = w.put(PATH, None, "Passwords/mail", Some("text/plain"), &about("Passwords", "mail", "plaintext"), Entry::password("a")).unwrap();
        assert_eq!(news, News::Entry(PATH.into(), 0, called.clone(), true));
        let (second, news) = w.put(PATH, None, "Passwords/mail", None, &About::new(), Entry::data(b"b")).unwrap();
        assert_eq!((news, w.place(second).unwrap()), (News::Entry(PATH.into(), 1, None, false), "Passwords/mail__0_"));
        // The same again
        w.put(PATH, Some(first), "", None, &about("Passwords", "mail", "plaintext"), Entry::password("c")).unwrap();
        assert_eq!((&**w.read(first).unwrap().as_password().unwrap(), w.notes.kind("Passwords/mail")), ("c", Some("text/plain")));
        assert_eq!((w.folders(), w.names("Passwords"), w.all_called("Passwords", "mail")), (["Passwords"].into(), ["mail"].into(), vec![first]));
        write(&mut safe);
        // Somebody starts us again.
        let mut again = place.safe();
        let w = again.wallet(PATH).unwrap();
        assert_eq!((w.entries.len(), &*w.name, w.open.is_some()), (2, "my/wallet", false));
        assert!(w.read(0).is_err() && w.remove(PATH, 0).is_err() && w.put(PATH, None, "x", None, &About::new(), Entry::data(b"")).is_err());
        let files = again.files("my/wallet");
        assert_eq!(files.open(&Attempt::Password(Zeroizing::new("other".into()))).err(), Some(Problem::WrongPassword));
        let all = files.open(&Attempt::Password(Zeroizing::new("pass".into()))).unwrap();
        assert_eq!(again.opened("my/wallet", all).len(), 3);
        let w = again.wallet(PATH).unwrap();
        assert_eq!(&**w.read(0).unwrap().as_password().unwrap(), "c");
        assert_eq!(w.remove(PATH, 0).unwrap(), News::NoEntry(PATH.into(), 0, called, true));
        assert!(w.read(0).is_err() && w.read(1).is_ok());
        assert_eq!(again.lock(PATH), Some(News::Locked(PATH.into())));
        assert_eq!(again.lock(PATH), None);
    }

    /// Only one of the two files is from before.
    #[test]
    fn notes_and_wallet_differ() {
        let (_place, mut safe, lock) = Place::new();
        let folders = || Folders::from([("a/b".into(), [("c".into(), Entry::password("x"))].into()), ("a".into(), [("d".into(), Entry::data(b"y"))].into())]);
        safe.lock(PATH);
        let w = safe.wallet(PATH).unwrap();
        w.note(PATH, "gone/one".into(), None, &about("gone", "one", "map"));
        w.note(PATH, "a/b/c".into(), None, &About::from([("own".into(), "1".into())]));
        let news = safe.opened("my/wallet", opened(folders(), &lock));
        let expected = [
            News::NoEntry(PATH.into(), 0, Some(("gone".into(), "one".into())), true),
            News::Changed(PATH.into(), 1, None),
            News::Entry(PATH.into(), 2, Some(("a".into(), "d".into())), true),
            News::Open(PATH.into()),
        ];
        assert_eq!(news, expected);
        let w = safe.wallet(PATH).unwrap();
        // Folders can have slashes.
        assert_eq!((&**w.read(1).unwrap().as_password().unwrap(), w.read(2).unwrap().kind), ("x", DATA));
        assert_eq!((w.notes.one("a/b/c", "own"), w.notes.one("a/d", KIND)), (Some("1"), Some("binary")));
        assert!(w.changed.is_some() && !w.notes.has("gone/one"));
        // Nothing of that is new the next time.
        assert_eq!(safe.opened("my/wallet", opened(folders(), &lock)).len(), 2);
    }

    #[test]
    fn other_names() {
        let (place, mut safe, _) = Place::new();
        let w = safe.wallet(PATH).unwrap();
        for label in ["mail", "Passwords/x"] {
            w.put(PATH, None, label, None, &About::new(), Entry::password(label)).unwrap();
        }
        w.set_label(PATH, 1, "mail", None).unwrap();
        assert_eq!(&**w.read(1).unwrap().as_password().unwrap(), "Passwords/x");
        assert_eq!(w.place(1).unwrap(), "Secret Service/mail__0_");
        w.set_label(PATH, 1, "mail", Some(&about("f", "n", "map"))).unwrap();
        assert_eq!((w.place(1).unwrap(), w.called("Secret Service/mail__0_")), ("Secret Service/mail__0_", Some(("f".into(), "n".into()))));
        assert!(w.set_label(PATH, 1, "", None).is_err() && w.set_label(PATH, 9, "x", None).is_err());
        write(&mut safe);
        assert_eq!(safe.rename(PATH, "new").unwrap(), "new");
        assert_eq!(safe.look(), []);
        assert_eq!((safe.path("new"), safe.path("my/wallet")), (Some(PATH), None));
        let mut again = place.safe();
        assert_eq!((again.names(), again.wallet("new").unwrap().entries.len()), (vec!["new".to_owned()], 2));
        assert!(again.files("new").open(&Attempt::Password(Zeroizing::new("pass".into()))).is_ok());
        assert_eq!(again.delete("new").unwrap(), News::NoWallet("new".into(), "new".into()));
        assert_eq!(fs::read_dir(&again.folder).unwrap().count(), 0);
        assert_eq!(safe.look(), [News::NoWallet(PATH.into(), "new".into())]);
    }

    /// A new salt would lock everybody out for good.
    #[test]
    fn no_salt() {
        let (_place, safe, _) = Place::new();
        let files = safe.files("my/wallet");
        fs::remove_file(files.path(SALT)).unwrap();
        assert!(files.key("pass").is_err() && !files.path(SALT).exists());
        assert_eq!(files.open(&Attempt::Password(Zeroizing::new("pass".into()))).err(), Some(Problem::Broken));
    }

    #[test]
    fn what_programs_keep() {
        let kind = |k: &str| About::from([(KIND.into(), k.into())]);
        let there_and_back = |bytes: &[u8], mime, about: &About| to_entry(bytes, mime, about).map(|e| (e.kind, from_entry(&e).to_vec()));
        assert_eq!(there_and_back(b"abc", "text/plain", &kind("plaintext")).unwrap(), (file::PASSWORD, b"abc".to_vec()));
        assert_eq!(there_and_back(b"\xff\0", "application/octet-stream", &About::new()).unwrap(), (DATA, b"\xff\0".to_vec()));
        assert_eq!(there_and_back(br#"{"b":"1","a":"2"}"#, "text/plain", &kind("map")).unwrap(), (PAIRS, br#"{"a":"2","b":"1"}"#.to_vec()));
        // KDE's would throw this away.
        for odd in [&br#"{"a":2}"#[..], b"no pairs"] {
            assert_eq!(there_and_back(odd, "text/plain", &kind("map")).unwrap(), (file::PASSWORD, odd.to_vec()));
        }
        assert!(there_and_back(b"\xff", "text/plain", &About::new()).is_err());
        assert_eq!(there_and_back(b"a", "x/y", &About::from([(SCHEMA.into(), "org.kde.KWallet.Password".into())])).unwrap().0, file::PASSWORD);
    }

    /// One from KDE 4 that never got a salt. The new format needs one.
    #[test]
    fn old_without_a_salt() {
        let (_place, safe, _) = Place::new();
        let files = safe.files("my/wallet");
        let folders: Folders = [("Passwords".to_owned(), [("mail".to_owned(), Entry::password("a"))].into())].into();
        let mut old = file::close(&folders, &Lock::Key(file::old_key("pass"))).unwrap();
        old[13] = 0;
        fs::write(files.path(FILE), old).unwrap();
        fs::remove_file(files.path(SALT)).unwrap();
        let password = |text: &str| Attempt::Password(Zeroizing::new(text.to_owned()));
        assert!(files.open(&password("other")).is_err());
        assert!(!files.path(SALT).exists(), "it's only needed for the right password");
        let opened = files.open(&password("pass")).unwrap();
        assert!(opened.is_old);
        files.write(&opened.folders, &opened.lock).unwrap();
        let again = files.open(&password("pass")).unwrap();
        assert_eq!((again.folders, again.is_old), (folders, false));
        // Whoever takes the salt away hears about it while the wallet is still open.
        fs::remove_file(files.path(SALT)).unwrap();
        assert!(files.write(&opened.folders, &opened.lock).is_err());
    }
}
