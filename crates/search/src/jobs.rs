// SPDX-FileCopyrightText: 2010 Sebastian Trueg <trueg@kde.org>
// SPDX-FileCopyrightText: 2013-2016 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Everything that we write into the index, one job after the other. Another program reads what is inside of files.
use crate::disk::{Disk, Found, Step, is_file, is_folder, name_words, times};
use crate::folders::Folders;
use crate::index::{Edit, File, Id, Known, News};
use crate::queue::{Kind, Move};
use crate::store::{Look, Store};
use anyhow::Result;
use std::collections::{BTreeSet, HashMap};

/// So many changed files are written at once.
const ROUND: usize = 10_000;

/// The number of the file system that a file is on
fn system(id: Id) -> u32 { id as u32 }

fn split(path: &str) -> (&str, &str) { path.rsplit_once('/').unwrap_or(("", path)) }

pub struct Jobs {
    store: Store,
    disk: Disk,
}

/// A file with something new
struct Todo {
    id: Id,
    parent: Id,
    path: String,
    stat: rustix::fs::Stat,
    /// Nothing if the whole file is new
    news: Option<News>,
    is_unread: bool,
}

/// First we only compare, and then we write. So nobody else has to wait for the disk.
struct Round<'a> {
    jobs: &'a Jobs,
    folders: &'a Folders,
    look: Option<Look<'a>>,
    todo: Vec<Todo>,
    /// Those that aren't there any more, and the folder that they were in
    gone: Vec<(Id, Id)>,
    /// Somebody has to look into every file again.
    all: bool,
}

impl<'a> Round<'a> {
    fn new(jobs: &'a Jobs, folders: &'a Folders, all: bool) -> Self { Self { jobs, folders, look: None, todo: Vec::new(), gone: Vec::new(), all } }

    fn look(&mut self) -> Result<&Look<'a>> {
        if self.look.is_none() {
            self.look = Some(self.jobs.store.look()?);
        }
        Ok(self.look.as_ref().expect("just opened"))
    }

    /// Without a hint what is new, the times have to tell it.
    fn file(&mut self, found: &Found, hint: Option<Kind>) -> Result<()> {
        let (jobs, all, only_names) = (self.jobs, self.all, self.folders.only_names());
        let look = self.look()?;
        let (id, now, is_folder) = (found.id, times(&found.stat), is_folder(&found.stat));
        let (mut news, mut is_unread) = (None, false);
        if look.has(id)? {
            let before = look.times(id)?;
            let content = !is_folder && (hint == Some(Kind::Changed) || before.content != now.content);
            let properties = hint.is_some() || before.properties != now.properties;
            // A file can have several names. As long as the one that we know is right, it stays.
            let place = look.place(id)?;
            let is_elsewhere = place.is_none_or(|(parent, name)| parent != found.parent || name != split(found.path).1.as_bytes());
            let name = is_elsewhere && look.path(id)?.is_none_or(|old| jobs.disk.id_of(&old) != Some(id));
            is_unread = !is_folder && !only_names && (content || name || all || properties && hint.is_none());
            if !(content || properties || name || is_unread || before != now) {
                return Ok(());
            }
            news = Some(News { words: (content || name) && only_names, name, tags: properties, times: before != now });
        }
        self.todo.push(Todo { id, parent: found.parent, path: found.path.into(), stat: found.stat, news, is_unread });
        if self.todo.len() >= ROUND { self.write() } else { Ok(()) }
    }

    /// A folder is through. What the index has in there besides these is gone, or nobody wants it any more.
    fn folder(&mut self, id: Id, found: &[Id]) -> Result<()> {
        let (jobs, folders) = (self.jobs, self.folders);
        let look = self.look()?;
        let mut gone = look.inside(id)?;
        if gone.is_empty() {
            return Ok(());
        }
        let mut found = found.to_vec();
        found.sort_unstable();
        gone.retain(|i| found.binary_search(i).is_err());
        let mut left = Vec::new();
        for one in gone {
            let Some(path) = look.path(one)?.and_then(|p| String::from_utf8(p).ok()) else { continue };
            let is_wanted = folders.wants(&path);
            // It may have come just now, or it's a disk that isn't there at the moment.
            if !(is_wanted && (system(one) != system(id) || jobs.disk.id_of(path.as_bytes()) == Some(one)) || folders.has_inside(&path)) {
                left.push((one, id));
            }
        }
        self.gone.extend(left);
        Ok(())
    }

    fn step(&mut self, step: Step) -> Result<()> {
        match step {
            Step::File(found) => self.file(&found, None),
            Step::Folder(id, found) => self.folder(id, found),
        }
    }

    fn write(&mut self) -> Result<()> {
        // One thread can't have both.
        self.look = None;
        if self.todo.is_empty() {
            return Ok(());
        }
        let (disk, only_names) = (&self.jobs.disk, self.folders.only_names());
        let mut edit = Edit::new(self.jobs.store.change()?);
        for Todo { id, parent, path, stat, news, is_unread } in self.todo.drain(..) {
            let mut file = disk.file(&Found { id, parent, path: &path, stat }, only_names);
            match news {
                Some(news) => {
                    file.is_unread = is_unread;
                    edit.update(&file, news)?;
                }
                // It can come twice, like with a folder and then by itself.
                None if edit.has(id)? => {}
                None => edit.add(&file, &|path| disk.id_of(path))?,
            }
        }
        edit.commit()
    }

    fn end(mut self) -> Result<()> {
        self.write()?;
        if self.gone.is_empty() {
            return Ok(());
        }
        let mut edit = Edit::new(self.jobs.store.change()?);
        for (id, folder) in &self.gone {
            // By now it may have turned up somewhere else.
            if edit.place(*id)?.is_some_and(|(parent, _)| parent == *folder) {
                edit.remove(*id)?;
            }
        }
        edit.commit()
    }
}

/// Which files are in the folder of the last question. Mostly the next one is about the same.
#[derive(Default)]
struct Names {
    folder: Option<String>,
    all: HashMap<Vec<u8>, Vec<Id>>,
}

impl Names {
    /// Files with this path. There can be two for a while, if one took the place of the other.
    fn find(&mut self, edit: &impl Known, path: &str) -> Result<Vec<Id>> {
        let (folder, name) = split(path);
        if self.folder.as_deref() != Some(folder) {
            self.all.clear();
            self.folder = Some(folder.to_owned());
            let id = if folder.is_empty() { Some(0) } else { edit.find(folder.as_bytes())? };
            for one in id.map(|id| edit.inside(id)).transpose()?.unwrap_or_default() {
                if let Some((_, name)) = edit.place(one)? {
                    self.all.entry(name.to_vec()).or_default().push(one);
                }
            }
        }
        Ok(self.all.remove(name.as_bytes()).unwrap_or_default())
    }
}

impl Jobs {
    pub fn new(store: Store) -> Self { Self { store, disk: Disk::new() } }

    /// Looks at everything. That also finds what has changed while we didn't run.
    pub fn check(&self, folders: &Folders, all: bool) -> Result<()> {
        let mut round = Round::new(self, folders, all);
        for root in folders.list(true) {
            self.disk.walk(folders, root, |step| round.step(step))?;
        }
        round.end()
    }

    /// Takes out what is in none of the folders any more.
    pub fn clean(&self, folders: &Folders) -> Result<()> {
        let mut edit = Edit::new(self.store.change()?);
        for id in edit.inside(0)? {
            edit.remove_unless(id, &|path| str::from_utf8(path).is_ok_and(|p| folders.wants(p)))?;
        }
        for folder in folders.list(false) {
            if let Some(id) = edit.find(folder.as_bytes())? {
                edit.remove_unless(id, &|path| str::from_utf8(path).is_ok_and(|p| folders.wants(p)) && self.disk.id_of(path).is_some())?;
            }
        }
        edit.commit()
    }

    pub fn files(&self, folders: &Folders, files: &BTreeSet<String>, kind: Kind) -> Result<()> {
        let mut round = Round::new(self, folders, false);
        for path in files.iter().filter(|p| folders.wants(p)) {
            let Some((id, stat)) = self.disk.look(path.as_bytes()) else { continue };
            if is_folder(&stat) && kind == Kind::New {
                self.disk.walk(folders, path, |step| round.step(step))?;
            } else if is_folder(&stat) || is_file(&stat) {
                let parent = self.disk.id_of(split(path).0.as_bytes()).unwrap_or(0);
                // Somebody has written into a new one, maybe after we saw it, and in the same second.
                let hint = if kind == Kind::New { Kind::Changed } else { kind };
                round.file(&Found { id, parent, path, stat }, Some(hint))?;
            }
        }
        round.end()
    }

    /// Says which files somebody has to look at now, because nothing was known about them.
    pub fn moves(&self, folders: &Folders, moves: &[Move]) -> Result<BTreeSet<String>> {
        let (mut names, mut new) = (Names::default(), BTreeSet::new());
        let look = self.store.look()?;
        let mut is_known = false;
        for path in moves.iter().flat_map(|m| match m {
            Move::Gone(path) => [Some(path), None],
            Move::Moved(from, to) => [Some(from), Some(to)],
        }) {
            is_known |= path.map(|p| names.find(&look, p)).transpose()?.is_some_and(|ids| !ids.is_empty());
        }
        drop(look);
        if !is_known {
            // Nothing to write, like when somebody makes a file and removes it at once.
            for one in moves {
                match one {
                    Move::Gone(path) => _ = new.remove(path),
                    Move::Moved(from, to) => {
                        new.remove(from);
                        new.insert(to.clone());
                    }
                }
            }
            return Ok(new);
        }
        names = Names::default();
        let mut edit = Edit::new(self.store.change()?);
        for one in moves {
            match one {
                Move::Gone(path) => {
                    new.remove(path);
                    for id in names.find(&edit, path)? {
                        edit.remove(id)?;
                    }
                }
                Move::Moved(from, to) => {
                    new.remove(from);
                    let known = names.find(&edit, from)?;
                    let instead = names.find(&edit, to)?;
                    names = Names::default();
                    for id in instead.into_iter().filter(|id| !known.contains(id)) {
                        edit.remove(id)?;
                    }
                    let parent = edit.find(split(to).0.as_bytes())?;
                    let mut is_known = false;
                    for id in known {
                        let Some(parent) = parent.filter(|_| !is_known) else {
                            edit.remove(id)?;
                            continue;
                        };
                        is_known = true;
                        edit.rename(&File { id, parent, path: to.as_str().into(), name_words: name_words(split(to).1), ..File::default() })?;
                        // By another name, it can be of another kind.
                        if self.disk.kind(from) != self.disk.kind(to) && let Some((_, stat)) = self.disk.look(to.as_bytes()).filter(|(now, stat)| *now == id && is_file(stat)) {
                            if folders.only_names() {
                                let file = self.disk.file(&Found { id, parent, path: to, stat }, true);
                                edit.update(&file, News { words: true, ..News::default() })?;
                            } else {
                                edit.want_read(id, edit.times(id)?)?;
                            }
                        }
                    }
                    if !is_known {
                        new.insert(to.clone());
                    }
                }
            }
        }
        edit.commit()?;
        Ok(new)
    }

    /// The next files to look into, and how many there are
    pub fn unread(&self, count: usize) -> Result<(Vec<Id>, usize)> {
        let look = self.store.look()?;
        Ok((look.next_unread(count)?, look.unread()?))
    }

    pub fn has_unread(&self) -> Result<bool> { Ok(self.store.look()?.unread()? > 0) }

    pub fn find(&self, path: &str) -> Result<Option<Id>> { self.store.look()?.find(path.as_bytes()) }

    /// Nobody could look into this one, so nobody tries it again until it changes.
    pub fn give_up(&self, id: Id) -> Result<()> {
        let mut edit = Edit::new(self.store.change()?);
        edit.give_up(id)?;
        edit.commit()
    }
}

#[cfg(test)]
mod tests;
