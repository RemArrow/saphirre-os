// SPDX-FileCopyrightText: 2002-2004 George Staikos <staikos@kde.org>
// SPDX-FileCopyrightText: 2008 Michael Leupold <lemma@confuego.org>
// SPDX-FileCopyrightText: 2021 Slava Aseev <nullptrnine@basealt.ru>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! All wallets with their entries, without anything of the bus or of windows.
//!
//! Programs know entries by numbers that only count until we end. A `place` is where one is in the file: its folder and
//! its name, with a slash between them.
use crate::file::{self, Attempt, DATA, Entry, Folders, Lock, PAIRS, Problem, Secret, SIZE};
use crate::names;
use crate::notes::{About, Notes};
use anyhow::{Context, Result, ensure};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use rustix::io::Errno;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder, File};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;
use zeroize::Zeroizing;

/// What KDE's programs call an entry. Others can find theirs with anything.
pub const FOLDER: &str = "server";
pub const NAME: &str = "user";
pub const KIND: &str = "type";
/// Who has thought of these names
pub const SCHEMA: &str = "xdg:schema";

pub const FILE: &str = "kwl";
const SALT: &str = "salt";
/// What KDE's programs say about their entries. If there's anything else, it's from another program.
const KDES: [&str; 4] = [FOLDER, NAME, KIND, SCHEMA];
const KDES_SCHEMAS: [&str; 2] = ["org.qt.keychain", "org.kde."];
const LOCKED: &str = "it's locked";

/// Where the wallets are, and the files of each
pub fn folder() -> PathBuf {
    let home = || std::env::home_dir().unwrap_or_default().join(".local/share");
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(home).join("kwalletd")
}

/// What is in the wallet and in the notes about it, to see whether somebody else has written them
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stamp([Option<[u8; 32]>; 2]);

fn sum(bytes: Option<&[u8]>) -> Option<[u8; 32]> { bytes.map(|b| Sha256::digest(b).into()) }

/// Nothing if there is no such file
fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(all) => Ok(Some(all)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn sync(folder: &Path) -> io::Result<()> { File::open(folder)?.sync_all() }

/// All or nothing, also if the power fails. A new one never takes the place of something else.
fn write(path: &Path, bytes: &[u8], is_new: bool) -> Result<()> {
    // It can be a link to somewhere else.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    let (folder, name) = (path.parent().context("no folder")?, path.file_name().context("no name")?);
    let new = folder.join(format!(".{}.{}", name.to_string_lossy(), std::process::id()));
    let done = (|| {
        let mut file = File::options().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if is_new { rename_new(&new, &path) } else { fs::rename(&new, &path) }
    })();
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done.with_context(|| path.display().to_string())?;
    Ok(sync(folder)?)
}

fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        // Not every file system can do that.
        Err(Errno::INVAL | Errno::NOSYS) if !to.try_exists()? => fs::rename(from, to),
        done => Ok(done?),
    }
}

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
    pub notes: Notes,
    pub stamp: Stamp,
}

/// What has to be written about a wallet, and what was in the files before
pub struct Save {
    folders: Folders,
    lock: Lock,
    stamp: Stamp,
    /// The notes with those about entries that are still in the file, as long as they are
    first: Option<Vec<u8>>,
    notes: Vec<u8>,
    gone: Vec<String>,
    /// Nobody could read what is there.
    is_broken: bool,
}

impl Files {
    pub fn new(folder: &Path, wallet: &str) -> Self { Self { folder: folder.into(), name: names::to_file(wallet) } }

    pub fn path(&self, kind: &str) -> PathBuf { self.folder.join(format!("{}.{kind}", self.name)) }

    fn notes(&self) -> PathBuf { self.folder.join(format!("{}_attributes.json", self.name)) }

    pub fn read_notes(&self) -> Notes { Notes::read(read(&self.notes()).ok().flatten().as_deref()) }

    pub fn stamp(&self) -> io::Result<Stamp> { Ok(Stamp([sum(read(&self.path(FILE))?.as_deref()), sum(read(&self.notes())?.as_deref())])) }

    /// Whether there is something in it, even if that isn't a wallet. KDE's programs make an empty one when they begin.
    pub fn is_wallet(&self) -> bool { fs::metadata(self.path(FILE)).map_or_else(|e| e.kind() != ErrorKind::NotFound, |m| m.len() > 0) }

    pub fn open(&self, with: &Attempt) -> Result<Opened, Problem> {
        let get = |path: &Path| read(path).map_err(|_| Problem::CantRead);
        let (all, notes, salt) = (get(&self.path(FILE))?.ok_or(Problem::CantRead)?, get(&self.notes())?, get(&self.path(SALT))?.unwrap_or_default());
        let (folders, mut lock, is_old) = file::open(&all, &salt, with)?;
        if let Attempt::Password(password) = with && is_old && salt.is_empty() && matches!(lock, Lock::Key(..)) {
            // It's from KDE 4, and in the new format nobody could open it without one.
            lock = self.key(password).map_err(|_| Problem::CantRead)?;
        }
        Ok(Opened { folders, lock, is_old, notes: Notes::read(notes.as_deref()), stamp: Stamp([sum(Some(&all)), sum(notes.as_deref())]) })
    }

    /// The key for a password. The login makes the same from it, with the same salt.
    pub fn key(&self, password: &str) -> Result<Lock> {
        let path = self.path(SALT);
        let mut salt = read(&path)?.unwrap_or_default();
        if salt.is_empty() {
            ensure!(!self.is_wallet() || self.is_old(), "{} is missing", path.display());
            salt = vec![0; SIZE];
            getrandom::fill(&mut salt)?;
            self.make_folder()?;
            write(&path, &salt, !path.exists())?;
        }
        Ok(Lock::Key(file::key(password, &salt), salt))
    }

    /// What the login has made from the password and the salt that is there
    pub fn key_of_login(&self, key: Secret) -> Result<Lock> {
        let salt = read(&self.path(SALT))?.filter(|s| !s.is_empty()).context("there's no salt")?;
        Ok(Lock::Key(key, salt))
    }

    /// Those from KDE 4 had no salt.
    fn is_old(&self) -> bool { fs::read(self.path(FILE)).is_ok_and(|all| all.get(13) == Some(&0)) }

    fn make_folder(&self) -> io::Result<()> { DirBuilder::new().recursive(true).mode(0o700).create(&self.folder) }

    /// The whole file. It's read again before it takes the place of what is there.
    fn close(folders: &Folders, lock: &Lock) -> Result<Vec<u8>> {
        let all = file::close(folders, lock)?;
        if let Lock::Key(..) = lock {
            let again = file::open(&all, &[], &Attempt::Lock(lock.clone()))?;
            ensure!(again.0 == *folders, "what is written isn't what it should be");
        }
        Ok(all)
    }

    /// A new wallet. Somebody else can have made one meanwhile, and that one stays.
    pub fn begin(&self, folders: Folders, lock: Lock) -> Result<Opened> {
        let (all, path) = (Self::close(&folders, &lock)?, self.path(FILE));
        self.make_folder()?;
        write(&path, &all, self.is_wallet() || !path.exists())?;
        Ok(Opened { folders, lock, is_old: false, notes: self.read_notes(), stamp: self.stamp()? })
    }

    /// Whatever somebody else has written goes into a folder of its own, with all that it takes to open it.
    fn keep(&self) -> Result<()> {
        let now = jiff::Zoned::now().strftime("%Y%m%d-%H%M%S").to_string();
        let make = |name: String| {
            let folder = self.folder.join(name);
            match DirBuilder::new().mode(0o700).create(&folder) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => None,
                done => Some(done.map(|()| folder)),
            }
        };
        let folder = (0..).find_map(|n| make(format!("{}.{now}{}", self.name, if n == 0 { String::new() } else { format!("-{n}") }))).context("no folder")??;
        eprintln!("somebody else has changed the wallet, their version is in {}", folder.display());
        for path in [self.path(FILE), self.path(SALT), self.notes()] {
            if let Some(all) = read(&path)? {
                write(&folder.join(path.file_name().context("no name")?), &all, true)?;
            }
        }
        Ok(())
    }

    /// Writes everything, one file after the other. The power can fail in between, and then all that is in the wallet is
    /// still known for what it is. `what` always knows what is in the files, also after a failure.
    pub fn save(&self, what: &mut Save) -> Result<()> {
        let all = Self::close(&what.folders, &what.lock)?;
        self.make_folder()?;
        let (now, salt) = (self.stamp()?, read(&self.path(SALT))?);
        let own = if let Lock::Key(_, salt) = &what.lock { Some(salt) } else { None };
        let is_same_salt = own.is_none() || own == salt.as_ref();
        // Nobody should lose anything. If the wallet is gone, there's nothing to lose, and we have something new for it.
        let is_theirs = now != what.stamp || what.is_broken || !is_same_salt && salt.is_some();
        if is_theirs && now.0[0].is_some() {
            self.keep()?;
        }
        (what.stamp, what.is_broken) = (now, false);
        if let Some(salt) = own.filter(|_| !is_same_salt) {
            write(&self.path(SALT), salt, false)?;
        }
        let mut notes = |text: &[u8]| {
            if sum(Some(text)) != what.stamp.0[1] {
                write(&self.notes(), text, false)?;
                what.stamp.0[1] = sum(Some(text));
            }
            anyhow::Ok(())
        };
        notes(what.first.as_ref().unwrap_or(&what.notes))?;
        write(&self.path(FILE), &all, false)?;
        let wallet = sum(Some(&all));
        let done = notes(&what.notes);
        what.stamp.0[0] = wallet;
        done
    }

    /// At no time is there a wallet without its salt and what is known about it.
    fn rename(&self, new: &Self) -> Result<()> {
        ensure!(!new.path(FILE).exists(), "{} is there already", new.path(FILE).display());
        let others = [(self.path(SALT), new.path(SALT)), (self.notes(), new.notes())];
        let done = (|| {
            for (from, to) in &others {
                if let Some(all) = read(from)? {
                    write(to, &all, false)?;
                }
            }
            rename_new(&self.path(FILE), &new.path(FILE))?;
            anyhow::Ok(())
        })();
        let gone = if done.is_ok() { others.map(|(from, _)| from) } else { others.map(|(_, to)| to) };
        // First that has to be on the disk.
        let _ = sync(&self.folder);
        remove(&gone);
        done
    }

    fn delete(&self) -> Result<()> {
        fs::remove_file(self.path(FILE))?;
        remove(&[self.path(SALT), self.notes()]);
        Ok(())
    }
}

fn remove(files: &[PathBuf]) {
    for file in files {
        match fs::remove_file(file) {
            Err(e) if e.kind() != ErrorKind::NotFound => eprintln!("{}: {e}", file.display()),
            _ => {}
        }
    }
}

/// What a wallet has while it's open
pub struct Open {
    pub folders: Folders,
    pub lock: Lock,
    pub stamp: Stamp,
    pub used: Instant,
}

/// Folders and names can have slashes. If two entries have the same place because of that, one of them gets a number that
/// nobody sees. Says which places these are now.
fn part_twins(folders: &mut Folders) -> BTreeSet<String> {
    let (mut seen, mut twins, mut new) = (BTreeSet::new(), Vec::new(), BTreeSet::new());
    for (folder, all) in &*folders {
        for name in all.keys() {
            if !seen.insert(format!("{folder}/{name}")) {
                twins.push((folder.clone(), name.clone()));
            }
        }
    }
    for (folder, name) in &twins {
        let free = names::free(name, |n| seen.contains(&format!("{folder}/{n}")));
        seen.insert(format!("{folder}/{free}"));
        new.insert(format!("{folder}/{free}"));
        if let Some(all) = folders.get_mut(folder) && let Some(entry) = all.remove(name) {
            all.insert(free, entry);
        }
    }
    new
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
    /// All wallets together. Programs that remember a number never get something else for it.
    next: Arc<AtomicU32>,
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
    fn new(folder: &Path, name: &str, next: &Arc<AtomicU32>) -> Self {
        let notes = Files::new(folder, name).read_notes();
        let mut wallet = Self { name: name.into(), next: next.clone(), entries: BTreeMap::new(), notes: Notes::default(), open: None, changed: None };
        notes.places().for_each(|place| _ = wallet.add(place.into()));
        wallet.notes = notes;
        wallet
    }

    fn number(&self, place: &str) -> Option<u32> { self.entries.iter().find(|(_, p)| *p == place).map(|(n, _)| *n) }

    fn add(&mut self, place: String) -> u32 {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        self.entries.insert(number, place);
        number
    }

    pub fn place(&self, number: u32) -> Result<&str> { Ok(self.entries.get(&number).context("no such entry")?) }

    pub fn called(&self, place: &str) -> Called { Some((self.notes.one(place, FOLDER)?.into(), self.notes.one(place, NAME)?.into())) }

    /// The folders that KDE's programs see
    pub fn folders(&self) -> BTreeSet<&str> { self.notes.places().filter_map(|p| self.notes.one(p, FOLDER)).collect() }

    pub fn names(&self, folder: &str) -> BTreeSet<&str> { self.notes.places().filter(|p| self.notes.one(p, FOLDER) == Some(folder)).filter_map(|p| self.notes.one(p, NAME)).collect() }

    fn has_folder(&self, folder: &str) -> bool { self.notes.places().any(|p| self.notes.one(p, FOLDER) == Some(folder)) }

    /// Whether it's from KDE's programs. Others can have the same two names in several entries, such as Git with one for each
    /// protocol.
    pub fn is_kdes(&self, number: u32) -> bool {
        let about = self.place(number).map(|p| self.notes.about(p)).unwrap_or_default();
        about.keys().all(|k| KDES.contains(&&**k)) && about.get(SCHEMA).is_none_or(|s| KDES_SCHEMAS.iter().any(|own| s.starts_with(own)))
    }

    /// What KDE's programs mean with this: theirs, or else the first one of another program
    pub fn all_called(&self, folder: &str, name: &str) -> Vec<u32> {
        let places = self.notes.places().filter(|p| self.notes.one(p, FOLDER) == Some(folder) && self.notes.one(p, NAME) == Some(name));
        let (own, mut others): (Vec<u32>, Vec<u32>) = places.filter_map(|p| self.number(p)).partition(|n| self.is_kdes(*n));
        others.truncate(1);
        if own.is_empty() { others } else { own }
    }

    /// Which one a program means that wants to have it replaced: with the same words about it, not only with these ones among
    /// others.
    pub fn same(&self, about: &About) -> Option<u32> {
        let is_same = |place: &&str| self.notes.about(place).iter().all(|(key, value)| about.get(key).map_or([KIND, SCHEMA].contains(&&**key), |v| v == value));
        self.notes.find(about).filter(|_| !about.is_empty()).find(is_same).and_then(|p| self.number(p))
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

    /// Everything that was read from the files. Entries that are the same as before keep their numbers.
    fn fill(&mut self, path: &str, mut opened: Opened) -> Vec<News> {
        let twins = part_twins(&mut opened.folders);
        let there: BTreeMap<String, (&str, &str, &Entry)> = opened.folders.iter().flat_map(|(folder, all)| all.iter().map(move |(name, e)| (format!("{folder}/{name}"), (&**folder, &**name, e)))).collect();
        let had: BTreeSet<String> = self.folders().into_iter().map(str::to_owned).collect();
        let gone: Vec<_> = self.entries.extract_if(.., |_, place| !there.contains_key(place)).collect();
        let gone: Vec<_> = gone.into_iter().map(|(number, place)| (number, self.called(&place))).collect();
        if !self.notes.is_new {
            // Somebody else could have written them since we have read them.
            self.notes = opened.notes;
        }
        let nowhere: Vec<String> = self.notes.places().filter(|p| !there.contains_key(*p)).map(str::to_owned).collect();
        nowhere.iter().for_each(|place| self.notes.remove(place));
        for (place, (folder, name, entry)) in &there {
            if !self.notes.has(place) {
                // KDE's programs can put something there without saying what it's for.
                let kind = match entry.kind { DATA => "binary", PAIRS => "map", _ => "plaintext" };
                let name = if twins.contains(place) { names::label(name) } else { name };
                self.notes.set(place, None, &[(FOLDER, *folder), (NAME, name), (KIND, kind)].map(|(k, v)| (k.into(), v.into())).into());
            }
        }
        let has: BTreeSet<String> = self.folders().into_iter().map(str::to_owned).collect();
        let is_other = |called: &Called, all: &BTreeSet<String>| called.as_ref().is_some_and(|(folder, _)| !all.contains(folder));
        let mut news: Vec<_> = gone.into_iter().map(|(number, called)| { let is_last = is_other(&called, &has); News::NoEntry(path.into(), number, called, is_last) }).collect();
        news.extend(self.entries.iter().map(|(n, p)| News::Changed(path.into(), *n, self.called(p))));
        let known: BTreeSet<String> = self.entries.values().cloned().collect();
        for place in there.into_keys().filter(|p| !known.contains(p)) {
            let called = self.called(&place);
            let is_first = is_other(&called, &had);
            news.push(News::Entry(path.into(), self.add(place), called, is_first));
        }
        if opened.is_old || self.notes.is_new || !twins.is_empty() {
            self.changed.get_or_insert_with(Instant::now);
        }
        let used = self.open.as_ref().map_or_else(Instant::now, |o| o.used);
        self.open = Some(Open { folders: opened.folders, lock: opened.lock, stamp: opened.stamp, used });
        news
    }

    /// Somebody else has written the files while it was open. If we have something new by now, that comes first, and the next
    /// time that we write, theirs is kept.
    fn again(&mut self, path: &str, opened: Opened) -> Vec<News> {
        let Some(open) = self.open.as_mut().filter(|_| self.changed.is_none()) else { return Vec::new() };
        if open.folders == opened.folders && self.notes.is_like(&opened.notes) {
            open.stamp = opened.stamp;
            return Vec::new();
        }
        self.fill(path, opened)
    }

    /// What has to be written, if there is something. From now on, it counts as written.
    pub fn save(&mut self) -> Result<Option<Save>> {
        let Some(open) = self.open.as_ref().filter(|_| self.changed.is_some()) else { return Ok(None) };
        let notes = &mut self.notes;
        let save = Save { folders: open.folders.clone(), lock: open.lock.clone(), stamp: open.stamp, first: notes.first_text()?, notes: notes.text()?, gone: notes.gone(), is_broken: notes.is_broken };
        (self.changed, notes.is_new) = (None, false);
        Ok(Some(save))
    }

    /// The files are written now, or not, and then we try again at this time.
    pub fn saved(&mut self, save: &Save, again: Option<Instant>) {
        if let Some(open) = &mut self.open {
            open.stamp = save.stamp;
        }
        self.notes.is_broken = save.is_broken;
        if let Some(time) = again {
            self.changed = Some(time);
            self.notes.is_new = true;
        } else {
            self.notes.forget(&save.gone);
        }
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
        let name = names::free(name, |n| all.contains_key(n) || is_taken(&self.entries, &self.notes, &format!("{folder}/{n}"), about));
        let place = format!("{folder}/{name}");
        all.insert(name, entry);
        self.changed.get_or_insert_with(Instant::now);
        let is_first = about.get(FOLDER).is_some_and(|f| !self.has_folder(f));
        self.notes.set(&place, kind, about);
        let called = self.called(&place);
        let number = self.add(place);
        Ok((number, News::Entry(path.into(), number, called, is_first)))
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
        let about = about.cloned().unwrap_or_else(|| self.notes.about(&place));
        let open = self.open.as_mut().context(LOCKED)?;
        open.used = Instant::now();
        let (folder, name) = find(&open.folders, &place).map(|(f, n)| (f.to_owned(), n.to_owned())).context("it isn't in the wallet")?;
        let mut new = place.clone();
        if names::entry_label(&place) != label {
            let (to, wanted) = names::place(label);
            ensure!(!wanted.is_empty(), "it has no name");
            let entry = open.folders.get_mut(&folder).and_then(|f| f.remove(&name)).context("it isn't in the wallet")?;
            let all = open.folders.entry(to.into()).or_default();
            let free = names::free(wanted, |n| all.contains_key(n) || is_taken(&self.entries, &self.notes, &format!("{to}/{n}"), &about));
            new = format!("{to}/{free}");
            all.insert(free, entry);
        }
        self.notes.rename(&place, &new);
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

/// Other slashes could make the same place. Something else could also still be there in the file.
fn is_taken(entries: &BTreeMap<u32, String>, notes: &Notes, place: &str, about: &About) -> bool { entries.values().any(|p| p == place) || notes.is_taken(place, about) }

/// What goes into the file for something that a program wants to have kept. Not all of them say the truth about it, and
/// everybody gets back what they gave.
pub fn to_entry(bytes: &[u8], kind: &str, about: &About) -> Result<Entry> {
    let text = str::from_utf8(bytes);
    if about.get(KIND).is_some_and(|k| k == "map") && let Ok(pairs) = serde_json::from_slice(bytes) {
        let entry = Entry::pairs(&pairs);
        if *from_entry(&entry) == bytes {
            return Ok(entry);
        }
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
    next: Arc<AtomicU32>,
}

impl Safe {
    pub fn new(folder: PathBuf) -> Self {
        let mut safe = Self { folder, all: BTreeMap::new(), next: Arc::default() };
        safe.look();
        safe
    }

    pub fn files(&self, name: &str) -> Files { Files::new(&self.folder, name) }

    fn on_disk(&self) -> io::Result<BTreeSet<String>> {
        let files = match fs::read_dir(&self.folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
            files => files?.collect::<io::Result<Vec<_>>>()?,
        };
        Ok(files.iter().filter_map(|f| Some(names::from_file(f.file_name().to_str()?.strip_suffix(".kwl")?))).filter(|n| !n.is_empty()).collect())
    }

    pub fn path(&self, name: &str) -> Option<&str> { self.all.iter().find(|(_, w)| w.name == name).map(|(path, _)| &**path) }

    pub fn named(&mut self, name: &str) -> Option<&mut Wallet> { self.all.values_mut().find(|w| w.name == name) }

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
        self.all.insert(path.clone(), Wallet::new(&self.folder, name, &self.next));
        News::Wallet(path)
    }

    /// Somebody can copy wallets here, or delete them.
    pub fn look(&mut self) -> Vec<News> {
        let there = match self.on_disk() {
            Ok(there) => there,
            Err(e) => {
                eprintln!("nobody can say which wallets there are: {e}");
                return Vec::new();
            }
        };
        // One with something new in it comes back when that is written.
        let gone: Vec<_> = self.all.extract_if(.., |_, w| !there.contains(&w.name) && (w.open.is_none() || w.changed.is_none())).collect();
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

    /// The files of an open one are different now.
    pub fn again(&mut self, name: &str, opened: Opened) -> Vec<News> {
        let path = self.path(name).map(str::to_owned);
        path.and_then(|p| Some(self.all.get_mut(&p)?.again(&p, opened))).unwrap_or_default()
    }

    /// Everything has to be written before.
    pub fn lock(&mut self, path: &str) -> Option<News> {
        self.all.get_mut(path)?.open.take()?;
        Some(News::Locked(path.into()))
    }

    /// The name under which it is now. Another wallet can have this one already.
    pub fn rename(&mut self, path: &str, name: &str) -> Result<String> {
        let old = self.wallet(path)?.name.clone();
        let there = self.on_disk()?;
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

    fn password(text: &str) -> Attempt { Attempt::Password(Zeroizing::new(text.into())) }

    /// As if this were in the files
    fn opened(safe: &Safe, folders: Folders, lock: &Lock) -> Opened { Opened { folders, lock: lock.clone(), is_old: false, notes: safe.files("my/wallet").read_notes(), stamp: Stamp::default() } }

    fn text(wallet: &mut Wallet, number: u32) -> String { wallet.read(number).unwrap().as_password().unwrap().to_string() }

    fn put(safe: &mut Safe, label: &str, about: &About, text: &str) -> u32 { safe.wallet(PATH).unwrap().put(PATH, None, label, None, about, Entry::password(text)).unwrap().0 }

    fn mail(user: &str) -> About { about("Passwords", user, "plaintext") }

    struct Place(tempfile::TempDir);

    impl Place {
        fn safe(&self) -> Safe { Safe::new(self.0.path().join("kwalletd")) }

        /// With one wallet
        fn new() -> (Self, Safe, Lock) {
            let place = Self(tempfile::tempdir().unwrap());
            let mut safe = place.safe();
            let files = safe.files("my/wallet");
            let lock = files.key("pass").unwrap();
            let opened = files.begin(Folders::new(), lock.clone()).unwrap();
            assert_eq!(safe.look(), [News::Wallet(PATH.into())]);
            assert_eq!(safe.opened("my/wallet", opened), [News::Open(PATH.into())]);
            (place, safe, lock)
        }
    }

    const PATH: &str = "my_2fwallet";

    fn write(safe: &mut Safe) -> Result<()> {
        let files = safe.files("my/wallet");
        let wallet = safe.wallet(PATH).unwrap();
        let mut save = wallet.save().unwrap().expect("something new");
        let done = files.save(&mut save);
        wallet.saved(&save, done.is_err().then(Instant::now));
        done
    }

    /// Everything in the files that somebody else has written
    fn kept(safe: &Safe) -> Vec<PathBuf> {
        let all = fs::read_dir(&safe.folder).unwrap().map(|f| f.unwrap().path());
        all.filter(|p| p.is_dir()).collect()
    }

    /// What somebody finds who starts now and knows the password
    fn anew(place: &Place) -> (Safe, BTreeMap<String, String>) {
        let mut safe = place.safe();
        let opened = safe.files("my/wallet").open(&password("pass")).unwrap();
        safe.opened("my/wallet", opened);
        let w = safe.wallet(PATH).unwrap();
        let all: Vec<_> = w.entries.keys().copied().collect();
        let all = all.into_iter().map(|n| (w.notes.one(w.place(n).unwrap(), NAME).unwrap_or("nobody").to_owned(), text(w, n))).collect();
        (safe, all)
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
        write(&mut safe).unwrap();
        // Somebody starts us again.
        let mut again = place.safe();
        let w = again.wallet(PATH).unwrap();
        assert_eq!((w.entries.len(), &*w.name, w.open.is_some()), (2, "my/wallet", false));
        assert!(w.read(0).is_err() && w.remove(PATH, 0).is_err() && w.put(PATH, None, "x", None, &About::new(), Entry::data(b"")).is_err());
        let files = again.files("my/wallet");
        assert_eq!(files.open(&password("other")).err(), Some(Problem::WrongPassword));
        let all = files.open(&password("pass")).unwrap();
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
        for (place, about) in [("gone/one", about("gone", "one", "map")), ("a/b/c", About::from([("own".into(), "1".into())]))] {
            w.notes.set(place, None, &about);
            w.add(place.into());
        }
        let now = opened(&safe, folders(), &lock);
        let news = safe.opened("my/wallet", now);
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
        let now = opened(&safe, folders(), &lock);
        assert_eq!(safe.opened("my/wallet", now).len(), 2);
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
        write(&mut safe).unwrap();
        assert_eq!(safe.rename(PATH, "new").unwrap(), "new");
        assert_eq!(safe.look(), []);
        assert_eq!((safe.path("new"), safe.path("my/wallet")), (Some(PATH), None));
        let mut again = place.safe();
        assert_eq!((again.names(), again.wallet("new").unwrap().entries.len()), (vec!["new".to_owned()], 2));
        assert!(again.files("new").open(&password("pass")).is_ok());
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
        assert_eq!(files.open(&password("pass")).err(), Some(Problem::Broken));
    }

    #[test]
    fn what_programs_keep() {
        let kind = |k: &str| About::from([(KIND.into(), k.into())]);
        let there_and_back = |bytes: &[u8], mime, about: &About| to_entry(bytes, mime, about).map(|e| (e.kind, from_entry(&e).to_vec()));
        assert_eq!(there_and_back(b"abc", "text/plain", &kind("plaintext")).unwrap(), (file::PASSWORD, b"abc".to_vec()));
        assert_eq!(there_and_back(b"\xff\0", "application/octet-stream", &About::new()).unwrap(), (DATA, b"\xff\0".to_vec()));
        assert_eq!(there_and_back(br#"{"a":"2","b":"1"}"#, "text/plain", &kind("map")).unwrap(), (PAIRS, br#"{"a":"2","b":"1"}"#.to_vec()));
        // KDE's would throw some of these away, and change others.
        for odd in [&br#"{"a":2}"#[..], b"no pairs", br#"{"b":"1","a":"2"}"#, br#"{"a":"1","a":"2"}"#] {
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
        let mut old = file::close(&folders, &Lock::Key(file::old_key("pass"), Vec::new())).unwrap();
        old[13] = 0;
        fs::write(files.path(FILE), old).unwrap();
        fs::remove_file(files.path(SALT)).unwrap();
        assert!(files.open(&password("other")).is_err());
        assert!(!files.path(SALT).exists(), "it's only needed for the right password");
        let opened = files.open(&password("pass")).unwrap();
        assert!(opened.is_old);
        let (_place, mut safe, _) = (_place, safe, ());
        safe.lock(PATH);
        safe.opened("my/wallet", opened);
        write(&mut safe).unwrap();
        let again = files.open(&password("pass")).unwrap();
        assert_eq!((again.folders, again.is_old), (folders, false));
    }

    /// With another one, nobody could open the wallet any more.
    #[test]
    fn another_salt() {
        let (place, mut safe, _) = Place::new();
        let files = safe.files("my/wallet");
        for (n, salt) in [Some([7; SIZE]), None].into_iter().enumerate() {
            put(&mut safe, "a", &mail(&format!("user {n}")), "x");
            match salt {
                Some(salt) => fs::write(files.path(SALT), salt).unwrap(),
                None => fs::remove_file(files.path(SALT)).unwrap(),
            }
            write(&mut safe).unwrap();
            assert_eq!(anew(&place).1.len(), n + 1);
        }
        assert_eq!(kept(&safe).len(), 1);
    }

    /// Something new isn't lost when somebody else writes the files at the same time, or takes them away.
    #[test]
    fn somebody_else() {
        let (place, mut safe, lock) = Place::new();
        put(&mut safe, "a", &mail("one"), "1");
        write(&mut safe).unwrap();
        // The same size and the same time, so only what is in it says that it's another one.
        let files = safe.files("my/wallet");
        let (mut other, _) = anew(&place);
        put(&mut other, "b", &mail("two"), "2");
        write(&mut other).unwrap();
        // Between the reading and now, somebody wants to keep something.
        let theirs = files.open(&Attempt::Lock(lock.clone())).unwrap();
        put(&mut safe, "c", &mail("three"), "3");
        assert_eq!(safe.again("my/wallet", theirs), []);
        write(&mut safe).unwrap();
        assert_eq!(anew(&place).1.into_iter().collect::<Vec<_>>(), [("one".into(), "1".into()), ("three".into(), "3".into())]);
        // Theirs is still there, with all that it takes to open it.
        let [folder] = &kept(&safe)[..] else { panic!("nothing kept") };
        let theirs = Files { folder: folder.clone(), name: files.name.clone() }.open(&password("pass")).unwrap();
        assert!(theirs.folders["Secret Service"].contains_key("b") && theirs.notes.has("Secret Service/b"));
        // Now the other one has it, without anything of its own.
        let ours = files.open(&Attempt::Lock(lock)).unwrap();
        assert_eq!(other.again("my/wallet", ours).len(), 3);
        assert_eq!(other.wallet(PATH).unwrap().names("Passwords"), ["one", "three"].into());
        assert!(other.wallet(PATH).unwrap().changed.is_none());
        // Twice in a second
        for text in ["4", "5"] {
            put(&mut other, text, &mail(text), text);
            write(&mut other).unwrap();
            put(&mut safe, text, &mail(text), text);
            write(&mut safe).unwrap();
        }
        assert_eq!(kept(&safe).len(), 4);
        put(&mut safe, "d", &mail("last"), "6");
        fs::remove_file(files.path(FILE)).unwrap();
        assert_eq!(safe.look(), []);
        write(&mut safe).unwrap();
        assert_eq!(anew(&place).1["last"], "6");
        fs::remove_file(files.path(FILE)).unwrap();
        assert_eq!(safe.look(), [News::NoWallet(PATH.into(), "my/wallet".into())]);
    }

    /// Whatever fails in between, nobody gets the password of somebody else.
    #[test]
    fn half_written() {
        let (place, mut safe, _) = Place::new();
        let first = put(&mut safe, "mail", &mail("anna"), "of anna");
        write(&mut safe).unwrap();
        let w = safe.wallet(PATH).unwrap();
        w.remove(PATH, first).unwrap();
        let second = put(&mut safe, "mail", &mail("ben"), "of ben");
        let w = safe.wallet(PATH).unwrap();
        assert_eq!((w.place(second).unwrap(), names::entry_label(w.place(second).unwrap())), ("Secret Service/mail__0_", "mail"));
        // The wallet can't be written, but the notes can.
        let wall = safe.folder.join(format!(".{}.{}", safe.files("my/wallet").path(FILE).file_name().unwrap().to_string_lossy(), std::process::id()));
        fs::create_dir(&wall).unwrap();
        for _ in 0..3 {
            assert!(write(&mut safe).is_err());
            assert_eq!(anew(&place).1.into_iter().collect::<Vec<_>>(), [("anna".into(), "of anna".into())]);
        }
        fs::remove_dir(&wall).unwrap();
        assert_eq!(kept(&safe), Vec::<PathBuf>::new());
        write(&mut safe).unwrap();
        assert_eq!(anew(&place).1.into_iter().collect::<Vec<_>>(), [("ben".into(), "of ben".into())]);
        assert!(!safe.files("my/wallet").read_notes().has("Secret Service/mail"));
        // The place is free again.
        assert_eq!(put(&mut safe, "mail", &mail("carl"), "c"), 2);
        assert_eq!(safe.wallet(PATH).unwrap().place(2).unwrap(), "Secret Service/mail");
    }

    /// Somebody could want to look at what is in a broken file, or have made one since we have asked.
    #[test]
    fn never_over_something() {
        let (place, mut safe, lock) = Place::new();
        let files = safe.files("my/wallet");
        assert!(files.begin(Folders::new(), lock.clone()).is_err());
        fs::write(files.path(FILE), "short").unwrap();
        assert!(files.is_wallet() && files.begin(Folders::new(), lock.clone()).is_err());
        assert_eq!(files.open(&password("pass")).err(), Some(Problem::NotOurs));
        fs::write(files.path(FILE), "").unwrap();
        assert!(!files.is_wallet() && files.begin(Folders::new(), lock).is_ok());
        // Notes that nobody understands
        fs::write(files.notes(), "{odd").unwrap();
        let (mut other, _) = anew(&place);
        put(&mut other, "a", &mail("x"), "1");
        write(&mut other).unwrap();
        assert_eq!(fs::read(kept(&safe)[0].join(files.notes().file_name().unwrap())).unwrap(), b"{odd");
        // A name can't move over something else either.
        fs::create_dir(files.folder.join("new.kwl")).unwrap();
        assert!(files.rename(&safe.files("new")).is_err() && files.path(SALT).exists() && !safe.files("new").path(SALT).exists());
        safe.look();
    }

    /// Only the notes are new, for example from another computer.
    #[test]
    fn other_notes() {
        let (place, mut safe, lock) = Place::new();
        let number = put(&mut safe, "a", &mail("old"), "1");
        write(&mut safe).unwrap();
        let (mut other, _) = anew(&place);
        let w = other.wallet(PATH).unwrap();
        let n = *w.entries.keys().next().unwrap();
        w.set_about(PATH, n, &mail("new")).unwrap();
        write(&mut other).unwrap();
        let files = safe.files("my/wallet");
        assert_ne!(files.stamp().unwrap(), safe.wallet(PATH).unwrap().open.as_ref().unwrap().stamp);
        let news = safe.again("my/wallet", files.open(&Attempt::Lock(lock)).unwrap());
        assert_eq!(news, [News::Changed(PATH.into(), number, Some(("Passwords".into(), "new".into())))]);
        assert!(safe.wallet(PATH).unwrap().changed.is_none());
    }

    /// `a` with `b/c` and `a/b` with `c`
    #[test]
    fn twins() {
        let (place, mut safe, lock) = Place::new();
        let folders = Folders::from([("a".into(), [("b/c".into(), Entry::password("1"))].into()), ("a/b".into(), [("c".into(), Entry::password("2"))].into())]);
        safe.lock(PATH);
        let now = opened(&safe, folders, &lock);
        safe.opened("my/wallet", now);
        let w = safe.wallet(PATH).unwrap();
        let find = |w: &mut Wallet, folder: &str, name: &str| { let all = w.all_called(folder, name); assert_eq!(all.len(), 1); text(w, all[0]) };
        assert_eq!((find(w, "a", "b/c"), find(w, "a/b", "c")), ("1".into(), "2".into()));
        write(&mut safe).unwrap();
        let (mut again, _) = anew(&place);
        let w = again.wallet(PATH).unwrap();
        assert_eq!((find(w, "a", "b/c"), find(w, "a/b", "c")), ("1".into(), "2".into()));
        assert!(w.changed.is_none());
    }

    /// Git keeps one for each protocol, and KDE's programs only know the first two words of them.
    #[test]
    fn of_other_programs() {
        let (_place, mut safe, _) = Place::new();
        let git = |protocol: &str| About::from([(FOLDER, "host"), (NAME, "me"), ("protocol", protocol), (SCHEMA, "org.git.Password")].map(|(k, v)| (k.into(), v.into())));
        let all = ["https", "smtp"].map(|p| put(&mut safe, p, &git(p), p));
        let w = safe.wallet(PATH).unwrap();
        assert_eq!(w.all_called("host", "me").len(), 1);
        assert_eq!((w.same(&git("smtp")), w.same(&git("ftp"))), (Some(all[1]), None));
        assert_eq!(w.same(&About::from([(FOLDER.into(), "host".into()), (NAME.into(), "me".into())])), None);
        assert_eq!(w.same(&About::new()), None);
        let own = put(&mut safe, "host/me", &about("host", "me", "plaintext"), "x");
        let w = safe.wallet(PATH).unwrap();
        assert_eq!((w.all_called("host", "me"), w.is_kdes(own), w.is_kdes(all[0])), (vec![own], true, false));
        assert_eq!(w.same(&About::from([(FOLDER.into(), "host".into()), (NAME.into(), "me".into())])), Some(own));
    }

    /// Programs remember numbers. They never get something else for one.
    #[test]
    fn new_numbers() {
        let (_place, mut safe, lock) = Place::new();
        let first = put(&mut safe, "a", &mail("a"), "1");
        safe.delete(PATH).unwrap();
        let files = safe.files("my/wallet");
        let opened = files.begin(Folders::new(), files.key("pass").unwrap()).unwrap();
        assert!(opened.lock != lock);
        safe.opened("my/wallet", opened);
        assert!(put(&mut safe, "b", &mail("b"), "2") > first);
    }
}
