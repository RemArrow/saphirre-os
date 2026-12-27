// SPDX-FileCopyrightText: 2015 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `balooctl6 index` and `clear`: puts single files into the index at once, or takes them out of it.
use super::say;
use crate::disk::{Disk, Found};
use crate::folders::{FILE, GENERAL};
use crate::index::{Edit, Id, Known, News};
use crate::reader::{End, Reader};
use crate::store::{Store, Table};
use anyhow::{Context, Result, bail};
use saphirre_kde::config::Config;
use saphirre_kde::service;
use std::fs::{self, DirBuilder};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub const NO_INDEX: &str = "Baloo Index could not be opened\n";
const NOTHING: &str = "Enter a filename to index\n";

/// Settings for the program that reads files. It leaves out what the user's settings don't want, but here somebody asks for
/// one file, whatever they say.
struct Wishes(PathBuf);

impl Wishes {
    fn new(folders: &[String]) -> Result<Self> {
        let place = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from).join(format!("saphirre-search-{}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&place).with_context(|| format!("can't make {}", place.display()))?;
        let wishes = Self(place);
        let mut config = Config::at(FILE, wishes.0.clone(), Vec::new(), false);
        config.set(GENERAL, "folders", &folders.to_vec());
        config.set(GENERAL, "exclude filters", &Vec::<String>::new());
        config.set(GENERAL, "exclude mimetypes", &Vec::<String>::new());
        config.set(GENERAL, "index hidden folders", &true);
        config.save()?;
        Ok(wishes)
    }
}

impl Drop for Wishes {
    fn drop(&mut self) { _ = fs::remove_dir_all(&self.0); }
}

/// The whole path, if the file is there
fn whole(file: &str) -> Option<String> { fs::canonicalize(file).ok().map(|p| p.to_string_lossy().into_owned()) }

fn folder(path: &str) -> &str { Path::new(path).parent().and_then(Path::to_str).unwrap_or("/") }

/// Opens the index for writing. It has to be there: only the service begins a new one.
fn open() -> Result<Option<Store>> {
    let folder = crate::data()?;
    let store = folder.join("index").exists().then(|| Store::open(&folder).ok()).flatten();
    if store.is_none() {
        say(NO_INDEX);
    }
    Ok(store)
}

/// Why nobody has to look into a file
fn is_known(edit: &Edit, id: Id) -> Result<Option<&'static str>> {
    let (look, key) = (edit.table(), id.to_ne_bytes());
    Ok(if look.contains(Table::Unread, &key)? { Some("Already scheduled for indexing") } else { look.get(Table::About, &key)?.filter(|a| !a.is_empty()).map(|_| "Already indexed") })
}

/// KDE's reads files by itself. Ours leaves that to the program that does it for the service, so that a broken file doesn't
/// take us along.
pub fn index(files: &[String]) -> Result<ExitCode> {
    if files.is_empty() {
        say(NOTHING);
        return Ok(ExitCode::FAILURE);
    }
    let Some(store) = open()? else { return Ok(ExitCode::FAILURE) };
    let disk = Disk::new();
    // Their names come first, all at once, because the disk takes its time for every change.
    let (mut edit, mut folders, mut unread) = (Edit::new(store.change()?), Vec::new(), Vec::new());
    for file in files {
        let Some(path) = whole(file) else {
            say(format!("Could not stat file: {file}\n"));
            continue;
        };
        let Some((id, stat)) = disk.look(path.as_bytes()) else {
            say(format!("Skipping: {path} Reason: Bad Document Id for file\n"));
            continue;
        };
        if let Some(reason) = if unread.contains(&id) { Some("Already indexed") } else { is_known(&edit, id)? } {
            say(format!("Skipping: {path} Reason: {reason}\n"));
            continue;
        }
        say(format!("Indexing {path}\n"));
        let parent = disk.id_of(folder(&path).as_bytes()).unwrap_or_default();
        let new = disk.file(&Found { id, parent, path: &path, stat }, false);
        if edit.has(id)? { edit.update(&new, News { words: true, name: true, tags: true, times: true })? } else { edit.add(&new, &|path: &[u8]| disk.id_of(path))? }
        if new.is_unread {
            unread.push(id);
            folders.push(folder(&path).to_owned());
        }
    }
    edit.commit()?;
    if !unread.is_empty() {
        read(&store, &disk, &Wishes::new(&folders)?, unread)?;
    }
    say("File(s) indexed\n");
    Ok(ExitCode::SUCCESS)
}

/// If the reader crashes, nothing of its round is in the index. The others get another round without the file that it was
/// just reading.
fn read(store: &Store, disk: &Disk, wishes: &Wishes, mut files: Vec<Id>) -> Result<()> {
    let (mut reader, mut has_failed) = (None, false);
    while !files.is_empty() {
        let now = &files[..files.len().min(crate::BATCH)];
        let end = service::run(async {
            let reader = match &mut reader {
                Some(reader) => reader,
                none => none.insert(Reader::start(true, Some(&wishes.0))?),
            };
            reader.read(now, |_| {}).await
        })?;
        match end {
            End::Done => {
                files.drain(..now.len());
                has_failed = false;
            }
            End::NoIndex(code) => bail!("the reader can't use the index ({code})"),
            End::Crashed(path) => {
                reader = None;
                if let Some(id) = path.and_then(|p| disk.id_of(p.as_bytes())).filter(|id| now.contains(id)) {
                    let mut edit = Edit::new(store.change()?);
                    edit.give_up(id)?;
                    edit.commit()?;
                    files.retain(|other| *other != id);
                } else if std::mem::replace(&mut has_failed, true) {
                    bail!("the reader ends before it reads anything");
                }
            }
        }
    }
    Ok(())
}

/// With everything that is in it, if it's a folder. KDE's leaves that behind, without a place where it belongs.
pub fn clear(files: &[String]) -> Result<ExitCode> {
    if files.is_empty() {
        say(NOTHING);
        return Ok(ExitCode::FAILURE);
    }
    let Some(store) = open()? else { return Ok(ExitCode::FAILURE) };
    let disk = Disk::new();
    let mut edit = Edit::new(store.change()?);
    for file in files {
        let path = fs::canonicalize(file).ok();
        let id = path.as_ref().and_then(|p| disk.id_of(p.as_os_str().as_bytes()));
        let id = if let Some((id, path)) = id.zip(path) {
            say(format!("Clearing {}\n", path.display()));
            id
        } else if let Some(id) = edit.find(file.as_bytes())? {
            say(format!("File has been deleted, clearing from DB: {file}\n"));
            id
        } else {
            say(format!("File not found on filesystem or in DB: {file}\n"));
            continue;
        };
        edit.remove(id)?;
    }
    edit.commit()?;
    say("File(s) cleared\n");
    Ok(ExitCode::SUCCESS)
}
