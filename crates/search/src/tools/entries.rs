// SPDX-FileCopyrightText: 2015 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `balooctl6 index` and `clear`: puts single files into the index at once, or takes them out of it.
use super::{absolute, say};
use crate::disk::{Disk, Found, times};
use crate::folders::{FILE, GENERAL};
use crate::index::{Edit, Id, Known, News};
use crate::reader::{End, Reader};
use crate::store::{Store, Table};
use anyhow::{Context, Result, bail, ensure};
use rustix::fs::Stat;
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

/// Whether this is what somebody has written, and not a sign for what isn't text. There may be another file with such a name.
fn is_text(file: &str) -> bool { !file.contains(char::REPLACEMENT_CHARACTER) || std::env::args_os().any(|a| a.to_str() == Some(file)) }

/// The whole path, if the file is there and its name is text
fn whole(file: &str) -> Option<String> { fs::canonicalize(file).ok().filter(|_| is_text(file))?.into_os_string().into_string().ok() }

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

/// Waits until nobody else writes. Meanwhile, somebody may have removed the index.
fn change(store: &Store) -> Result<Edit<'_>> {
    let edit = Edit::new(store.change()?);
    ensure!(store.is_there()?, "Somebody has just removed the index");
    Ok(edit)
}

/// Why nobody has to look into a file. KDE's also leaves one alone that has changed since, or that is somewhere else now.
fn is_known(edit: &Edit, id: Id, path: &str, stat: &Stat) -> Result<Option<&'static str>> {
    let (look, key) = (edit.table(), id.to_ne_bytes());
    let is_same = edit.times(id)? == times(stat) && edit.path(id)?.is_some_and(|p| p == path.as_bytes());
    let has_all = is_same && look.get(Table::About, &key)?.is_some_and(|a| !a.is_empty());
    Ok(if look.contains(Table::Unread, &key)? { Some("Already scheduled for indexing") } else { has_all.then_some("Already indexed") })
}

/// Puts the name and everything else about one file into the index that nobody has to read it for. Gives back whether somebody
/// still has to read it.
fn enter(edit: &mut Edit, disk: &Disk, found: &Found) -> Result<bool> {
    // Another file had this name before.
    if let Some(old) = edit.find(found.path.as_bytes())?.filter(|old| *old != found.id) {
        edit.remove(old)?;
    }
    let new = disk.file(found, false);
    if edit.has(found.id)? { edit.update(&new, News { words: true, name: true, tags: true, times: true })? } else { edit.add(&new, &|path: &[u8]| disk.id_of(path))? }
    Ok(new.is_unread)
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
    // Whoever should read what we say may take even longer, so that comes when nobody has to wait for us any more.
    let (mut edit, mut folders, mut unread, mut text) = (change(&store)?, Vec::new(), Vec::new(), String::new());
    for file in files {
        let Some(path) = whole(file) else {
            text += &format!("Could not stat file: {file}\n");
            continue;
        };
        let Some((id, stat)) = disk.look(path.as_bytes()) else {
            text += &format!("Skipping: {path} Reason: Bad Document Id for file\n");
            continue;
        };
        if let Some(reason) = if unread.contains(&id) { Some("Already indexed") } else { is_known(&edit, id, &path, &stat)? } {
            text += &format!("Skipping: {path} Reason: {reason}\n");
            continue;
        }
        text += &format!("Indexing {path}\n");
        let parent = disk.id_of(folder(&path).as_bytes()).unwrap_or_default();
        if enter(&mut edit, &disk, &Found { id, parent, path: &path, stat })? {
            unread.push(id);
            folders.push(folder(&path).to_owned());
        }
    }
    edit.commit()?;
    say(text);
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
                    let mut edit = change(store)?;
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
    let (mut edit, mut text) = (change(&store)?, String::new());
    for file in files {
        let path = fs::canonicalize(file).ok().filter(|_| is_text(file));
        let id = path.as_ref().and_then(|p| disk.id_of(p.as_os_str().as_bytes()));
        // Another file may have had this name.
        let known = if is_text(file) { edit.find(path.as_ref().map_or_else(|| absolute(file).into_bytes(), |p| p.as_os_str().as_bytes().to_vec()).as_slice())? } else { None };
        text += &if let Some((_, path)) = id.zip(path) {
            format!("Clearing {}\n", path.display())
        } else if known.is_some() {
            format!("File has been deleted, clearing from DB: {file}\n")
        } else {
            format!("File not found on filesystem or in DB: {file}\n")
        };
        for id in [id, known.filter(|known| id != Some(*known))].into_iter().flatten() {
            edit.remove(id)?;
        }
    }
    edit.commit()?;
    say(text);
    say("File(s) cleared\n");
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_file_with_the_same_name() -> Result<()> {
        let place = tempfile::tempdir()?;
        let folder = fs::canonicalize(place.path())?;
        let store = Store::open(&folder.join("store"))?;
        let (disk, path) = (Disk::new(), folder.join("a.txt").to_str().context("name")?.to_owned());
        // The index only knows whole seconds.
        let index = |text: &str, time: u64| -> Result<_> {
            fs::write(&path, text)?;
            fs::File::open(&path)?.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(time))?;
            let (id, stat) = disk.look(path.as_bytes()).context("id")?;
            let mut edit = change(&store)?;
            let is_known = is_known(&edit, id, &path, &stat)?;
            let parent = disk.id_of(folder.as_os_str().as_bytes()).context("folder")?;
            let is_unread = is_known.is_none() && enter(&mut edit, &disk, &Found { id, parent, path: &path, stat })?;
            edit.commit()?;
            Ok((id, is_known, is_unread))
        };
        let first = index("", 5)?;
        assert_eq!(first, (first.0, None, false));
        assert_eq!(index("text", 6)?, (first.0, None, true), "it isn't empty any more");
        assert_eq!(index("text", 6)?.1, Some("Already scheduled for indexing"));
        // The other one keeps its number, so the new one gets another.
        fs::rename(&path, folder.join("b.txt"))?;
        let second = index("more", 7)?.0;
        let look = store.look()?;
        assert!(second != first.0 && look.find(path.as_bytes())? == Some(second) && !look.has(first.0)?);
        Ok(())
    }

    #[test]
    fn names_that_are_no_text() {
        assert!(is_text("/a/b") && !is_text("odd\u{fffd}"));
        assert_eq!(whole("odd\u{fffd}"), None);
    }

    #[test]
    fn removed_meanwhile() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let store = Store::open(folder.path())?;
        assert!(change(&store).is_ok());
        crate::store::remove(folder.path())?;
        assert!(change(&store).is_err());
        Ok(())
    }
}
