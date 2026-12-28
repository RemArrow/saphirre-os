// SPDX-FileCopyrightText: 2013-2016 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the index knows about files, and how it changes. Each file has a number: the number of its file system, and the
//! one that it has there. It stays the same when the file gets another name.
use crate::codec;
use crate::store::{Change, LONGEST_KEY, Look, Table};
use anyhow::{Context, Result};
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};

pub type Id = u64;

/// Deeper folders don't exist. A broken index could go in circles.
const DEEPEST: usize = 512;

/// Words, and where they are in the text, if that matters
pub type Words = BTreeMap<Vec<u8>, Vec<u32>>;

/// When its content and its other properties have changed, in seconds
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Times {
    pub content: u32,
    pub properties: u32,
}

impl Times {
    fn bytes(self) -> [u8; 8] {
        let mut bytes = [0; 8];
        bytes[..4].copy_from_slice(&self.content.to_ne_bytes());
        bytes[4..].copy_from_slice(&self.properties.to_ne_bytes());
        bytes
    }

    fn read(bytes: &[u8]) -> Self {
        let number = |at| bytes.get(at..at + 4).and_then(|b| b.try_into().ok()).map_or(0, u32::from_ne_bytes);
        Self { content: number(0), properties: number(4) }
    }
}

/// Everything that a look from outside says about a file
#[derive(Clone, Debug, Default)]
pub struct File {
    pub id: Id,
    /// Its folder
    pub parent: Id,
    pub path: Vec<u8>,
    pub words: Words,
    pub name_words: Words,
    pub tag_words: Words,
    pub times: Times,
    pub kind: String,
    /// Somebody has to look into it.
    pub is_unread: bool,
}

/// What of a file is new
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct News {
    pub words: bool,
    pub name: bool,
    pub tags: bool,
    pub times: bool,
}

fn name(path: &[u8]) -> (&[u8], &[u8]) {
    let slash = path.iter().rposition(|b| *b == b'/').unwrap_or(0);
    (&path[..slash], path.get(slash + 1..).unwrap_or_default())
}

/// Puts new values into a sorted list, or takes some out of it.
fn merge<T>(old: impl Iterator<Item = (Id, T)>, new: impl Iterator<Item = (Id, Option<T>)>) -> Vec<(Id, T)> {
    let (mut all, mut new) = (Vec::with_capacity(old.size_hint().0), new.peekable());
    for (id, value) in old {
        while let Some((before, now)) = new.next_if(|n| n.0 < id) {
            all.extend(now.map(|n| (before, n)));
        }
        match new.next_if(|n| n.0 == id) {
            Some((_, now)) => all.extend(now.map(|n| (id, n))),
            None => all.push((id, value)),
        }
    }
    all.extend(new.filter_map(|(id, now)| Some((id, now?))));
    all
}

fn key(id: Id) -> [u8; 8] { id.to_ne_bytes() }

/// Questions about what is in it
pub trait Known {
    fn table(&self) -> &Look<'_>;

    fn has(&self, id: Id) -> Result<bool> { if id == 0 { Ok(false) } else { self.table().contains(Table::Names, &key(id)) } }

    /// The folder of a file, and its name
    fn place(&self, id: Id) -> Result<Option<(Id, &[u8])>> { Ok(self.table().get(Table::Names, &key(id))?.and_then(|b| b.split_first_chunk()).map(|(parent, name)| (Id::from_ne_bytes(*parent), name))) }

    fn inside(&self, id: Id) -> Result<Vec<Id>> { Ok(self.table().get(Table::Inside, &key(id))?.map(codec::read_ids).unwrap_or_default()) }

    fn path(&self, id: Id) -> Result<Option<Vec<u8>>> {
        let (mut names, mut next) = (Vec::new(), id);
        while next != 0 {
            let Some((parent, name)) = self.place(next)?.filter(|_| names.len() <= DEEPEST) else { return Ok(None) };
            names.push(name);
            next = parent;
        }
        Ok((!names.is_empty()).then(|| names.iter().rev().fold(Vec::new(), |path, name| [&path[..], b"/", name].concat())))
    }

    /// Which file has this path, as far as the index knows
    fn find(&self, path: &[u8]) -> Result<Option<Id>> {
        let mut id = 0;
        for name in path.split(|b| *b == b'/').filter(|n| !n.is_empty()) {
            let mut next = None;
            for one in self.inside(id)? {
                if self.place(one)?.is_some_and(|(_, n)| n == name) {
                    next = Some(one);
                    break;
                }
            }
            let Some(next) = next else { return Ok(None) };
            id = next;
        }
        Ok(Some(id).filter(|id| *id != 0))
    }

    fn times(&self, id: Id) -> Result<Times> { Ok(self.table().get(Table::Times, &key(id))?.map(Times::read).unwrap_or_default()) }

    fn unread(&self) -> Result<usize> { self.table().count(Table::Unread) }

    fn is_unread(&self, id: Id) -> Result<bool> { self.table().contains(Table::Unread, &key(id)) }

    /// The next ones that somebody has to look into
    fn next_unread(&self, count: usize) -> Result<Vec<Id>> {
        let mut all = Vec::new();
        self.table().each(Table::Unread, |id, _| {
            all.extend(id.try_into().map(Id::from_ne_bytes));
            all.len() < count
        })?;
        Ok(all)
    }
}

impl Known for Look<'_> {
    fn table(&self) -> &Look<'_> { self }
}

/// What becomes of a word in one file
#[derive(Default)]
struct Step {
    /// It was there before. What is known about its places isn't true any more.
    is_removed: bool,
    /// Now it's there, at these places.
    now: Option<Vec<u32>>,
}

/// Changes something. What becomes of the words is written at the end, because one word is in many files.
pub struct Edit<'a> {
    change: Change<'a>,
    steps: HashMap<Vec<u8>, BTreeMap<Id, Step>>,
}

impl Known for Edit<'_> {
    fn table(&self) -> &Look<'_> { &self.change }
}

impl<'a> Edit<'a> {
    pub fn new(change: Change<'a>) -> Self { Self { change, steps: HashMap::new() } }

    fn set(&mut self, table: Table, id: Id, bytes: &[u8]) -> Result<()> { if bytes.is_empty() { self.change.remove(table, &key(id)) } else { self.change.put(table, &key(id), bytes) } }

    fn set_inside(&mut self, id: Id, list: &[Id]) -> Result<()> { self.set(Table::Inside, id, &codec::ids(list)) }

    fn leave(&mut self, id: Id, folder: Id) -> Result<()> {
        let mut list = self.inside(folder)?;
        if let Some(at) = list.iter().position(|i| *i == id) {
            list.remove(at);
            self.set_inside(folder, &list)?;
        }
        Ok(())
    }

    fn enter(&mut self, id: Id, folder: Id, name: &[u8]) -> Result<()> {
        let mut list = self.inside(folder)?;
        if let Err(at) = list.binary_search(&id) {
            list.insert(at, id);
            self.set_inside(folder, &list)?;
        }
        self.change.put(Table::Names, &key(id), &[&key(folder)[..], name].concat())
    }

    /// The folder that a file is in, and those above it, up to the first one that is known. `id_of` asks the disk.
    fn add_folders(&mut self, mut path: &[u8], id_of: &impl Fn(&[u8]) -> Option<Id>) -> Result<()> {
        let mut next = id_of(path);
        while let Some(id) = next {
            if self.has(id)? {
                break;
            }
            let (folder, name) = name(path);
            if folder.is_empty() {
                return self.enter(id, 0, name);
            }
            let Some(parent) = id_of(folder) else { break };
            self.enter(id, parent, name)?;
            (path, next) = (folder, Some(parent));
        }
        Ok(())
    }

    fn list(&self, table: Table, id: Id) -> Result<Vec<Vec<u8>>> { Ok(self.change.get(table, &key(id))?.map(codec::read_words).unwrap_or_default()) }

    /// These words instead of those that it had
    fn set_words(&mut self, table: Table, id: Id, words: &Words) -> Result<()> {
        let before = self.list(table, id)?;
        for word in &before {
            let step = self.steps.entry(word.clone()).or_default().entry(id).or_default();
            *step = Step { is_removed: true, now: None };
        }
        // Longer ones than LMDB can take are never found, so they don't belong in here.
        let now: Vec<Vec<u8>> = words.keys().filter(|w| (1..=LONGEST_KEY).contains(&w.len())).cloned().collect();
        for word in &now {
            let step = self.steps.entry(word.clone()).or_default().entry(id).or_default();
            if step.now.as_ref().is_none_or(Vec::is_empty) {
                step.now = Some(words[word].clone());
            }
        }
        if now == before { Ok(()) } else { self.set(table, id, &if now.is_empty() { Vec::new() } else { codec::words(&now) }) }
    }

    fn set_times(&mut self, id: Id, times: Times) -> Result<()> {
        let before = self.times(id)?;
        if before.content != times.content {
            self.change.remove_one(before.content, id)?;
        }
        self.change.put(Table::Changed, &times.content.to_ne_bytes(), &key(id))?;
        self.change.put(Table::Times, &key(id), &times.bytes())
    }

    /// Somebody should look into it.
    pub fn want_read(&mut self, id: Id, times: Times) -> Result<()> {
        self.change.put(Table::Unread, &key(id), b"")?;
        self.set_times(id, times)
    }

    /// Nobody could read it.
    pub fn give_up(&mut self, id: Id) -> Result<()> {
        self.change.put(Table::Failed, &key(id), b"")?;
        self.change.remove(Table::Unread, &key(id))
    }

    /// Nobody has to look into it any more, for example because it's too large.
    pub fn skip(&mut self, id: Id) -> Result<()> { self.change.remove(Table::Unread, &key(id)) }

    /// Somebody has looked into it. These are all of its words, and what programs show about it.
    pub fn set_content(&mut self, id: Id, words: &Words, about: &[u8]) -> Result<()> {
        self.set_words(Table::Words, id, words)?;
        self.change.put(Table::About, &key(id), about)?;
        self.change.remove(Table::Failed, &key(id))?;
        self.skip(id)
    }

    fn set_about(&mut self, file: &File) -> Result<()> {
        // The program that reads documents writes more into it.
        if file.kind.is_empty() { Ok(()) } else { self.change.put(Table::About, &key(file.id), json!({ "M": file.kind }).to_string().as_bytes()) }
    }

    /// A file that isn't known yet
    pub fn add(&mut self, file: &File, id_of: &impl Fn(&[u8]) -> Option<Id>) -> Result<()> {
        let (folder, name) = name(&file.path);
        if name.is_empty() {
            return Ok(());
        }
        if !folder.is_empty() {
            self.add_folders(folder, id_of)?;
        }
        self.enter(file.id, if folder.is_empty() { 0 } else { file.parent }, name)?;
        self.set_words(Table::Words, file.id, &file.words)?;
        self.set_words(Table::TagWords, file.id, &file.tag_words)?;
        self.set_words(Table::NameWords, file.id, &file.name_words)?;
        if file.is_unread {
            self.change.put(Table::Unread, &key(file.id), b"")?;
        }
        self.set_times(file.id, file.times)?;
        self.set_about(file)
    }

    /// A known file that has changed
    pub fn update(&mut self, file: &File, news: News) -> Result<()> {
        if news.words {
            self.set_words(Table::Words, file.id, &file.words)?;
            self.set_about(file)?;
        }
        if news.tags {
            self.set_words(Table::TagWords, file.id, &file.tag_words)?;
        }
        if file.is_unread {
            self.change.put(Table::Unread, &key(file.id), b"")?;
        }
        if news.times {
            self.set_times(file.id, file.times)?;
        }
        if news.name {
            self.rename(file)?;
        }
        Ok(())
    }

    /// It is somewhere else now, or has another name.
    pub fn rename(&mut self, file: &File) -> Result<()> {
        self.set_words(Table::NameWords, file.id, &file.name_words)?;
        let (_, name) = name(&file.path);
        let before = self.place(file.id)?.map(|(parent, name)| (parent, name.to_vec()));
        if before.as_ref().is_some_and(|(parent, before)| *parent == file.parent && before == name) {
            return Ok(());
        }
        if let Some((parent, _)) = before.filter(|(parent, _)| *parent != file.parent) {
            self.leave(file.id, parent)?;
        }
        self.enter(file.id, file.parent, name)
    }

    fn forget(&mut self, id: Id) -> Result<()> {
        for table in [Table::Words, Table::NameWords, Table::TagWords] {
            self.set_words(table, id, &Words::new())?;
        }
        if let Some((parent, _)) = self.place(id)? {
            self.leave(id, parent)?;
        }
        let times = self.times(id)?;
        self.change.remove_one(times.content, id)?;
        for table in [Table::Names, Table::Unread, Table::Failed, Table::Times, Table::About] {
            self.change.remove(table, &key(id))?;
        }
        Ok(())
    }

    /// Also everything inside
    pub fn remove(&mut self, id: Id) -> Result<()> {
        let (mut all, mut seen, mut at) = (vec![id], HashSet::from([0, id]), 0);
        while let Some(&one) = all.get(at) {
            // Two folders can't be inside of each other, but in a broken index they could.
            all.extend(self.inside(one)?.into_iter().filter(|i| seen.insert(*i)));
            at += 1;
        }
        // First what is inside, so that nobody is left without a folder.
        for one in all.into_iter().rev() {
            self.forget(one)?;
        }
        Ok(())
    }

    /// Everything inside goes that `keeps` doesn't want, and then the file itself, if nothing is left in it.
    pub fn remove_unless(&mut self, id: Id, keeps: &impl Fn(&[u8]) -> bool) -> Result<bool> {
        let Some(path) = self.path(id)? else {
            // It isn't in any folder.
            return self.remove(id).map(|()| true);
        };
        if keeps(&path) {
            return Ok(false);
        }
        for one in self.inside(id)? {
            self.remove_unless(one, keeps)?;
        }
        let is_empty = self.inside(id)?.is_empty();
        if is_empty {
            self.forget(id)?;
        }
        Ok(is_empty)
    }

    /// Writes everything down. Until then nobody else sees a change.
    pub fn commit(mut self) -> Result<()> {
        // In their order, neighbours are on the same page of the file.
        let mut all: Vec<_> = self.steps.into_iter().collect();
        all.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        for (word, steps) in all {
            let files = self.change.get(Table::Files, &word)?.map(codec::read_ids).unwrap_or_default();
            let places = self.change.get(Table::Places, &word)?.map(codec::read_places).unwrap_or_default();
            let mut files_now = merge(files.iter().map(|id| (*id, ())), steps.iter().map(|(id, step)| (*id, step.now.as_ref().map(|_| ()))));
            // Programs look for files in the middle of the list, so their order matters.
            if !files_now.is_sorted() {
                files_now.sort_unstable();
                files_now.dedup();
            }
            let files_now: Vec<Id> = files_now.into_iter().map(|(id, ())| id).collect();
            if files_now.is_empty() {
                self.change.remove(Table::Files, &word)?;
            } else if files_now != files {
                self.change.put(Table::Files, &word, &codec::ids(&files_now))?;
            }
            let had_places = !places.is_empty();
            // Without a new place, it stays where it was.
            let new = steps.into_iter().filter_map(|(id, step)| match step.now.filter(|p| !p.is_empty()) {
                None if !step.is_removed => None,
                now => Some((id, now)),
            });
            let new: Vec<_> = new.collect();
            if new.is_empty() || !had_places && new.iter().all(|(_, now)| now.is_none()) {
                continue;
            }
            let places = merge(places.into_iter(), new.into_iter());
            if places.is_empty() { self.change.remove(Table::Places, &word)? } else { self.change.put(Table::Places, &word, &codec::places(&places))? }
        }
        self.change.commit().context("Nothing of this change is in the index")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use std::collections::BTreeSet;

    /// A small disk: `/a` is 1, `/a/b` is 2, and so on.
    fn id_of(path: &[u8]) -> Option<Id> { [&b"/a"[..], b"/a/b", b"/a/b/c", b"/a/d", b"/a/d/e"].iter().position(|p| *p == path).map(|n| n as Id + 1) }

    fn file(path: &str) -> File {
        let id = id_of(path.as_bytes()).unwrap();
        let (folder, name) = name(path.as_bytes());
        let words = |w: &[&str]| w.iter().map(|w| (w.as_bytes().to_vec(), Vec::new())).collect::<Words>();
        File { id, parent: id_of(folder).unwrap_or(0), path: path.into(), words: words(&["Mtext", "T5"]), name_words: words(&[&format!("F{}", str::from_utf8(name).unwrap())]), times: Times { content: 7, properties: 8 }, kind: "text/plain".into(), is_unread: true, ..File::default() }
    }

    fn files(look: &Look<'_>, word: &str) -> Vec<Id> { look.get(Table::Files, word.as_bytes()).unwrap().map(codec::read_ids).unwrap_or_default() }

    #[test]
    fn from_the_first_to_the_last() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let store = Store::open(folder.path())?;
        let mut edit = Edit::new(store.change()?);
        let mut c = file("/a/b/c");
        c.tag_words = [(b"Cone".to_vec(), vec![1, 3]), (b"Ctwo".to_vec(), vec![2])].into();
        edit.add(&c, &id_of)?;
        edit.add(&file("/a/d"), &id_of)?;
        edit.add(&file("/a/d/e"), &id_of)?;
        edit.commit()?;
        let look = store.look()?;
        assert_eq!(look.path(3)?.as_deref(), Some(&b"/a/b/c"[..]));
        assert_eq!((look.find(b"/a/b/c")?, look.find(b"/a/x")?, look.find(b"/")?), (Some(3), None, None));
        assert_eq!((look.inside(0)?, look.inside(1)?), (vec![1], vec![2, 4]));
        assert_eq!((look.unread()?, look.next_unread(2)?), (3, vec![3, 4]));
        assert_eq!(files(&look, "Mtext"), [3, 4, 5]);
        assert_eq!(look.get(Table::Places, b"Cone")?.map(codec::read_places), Some(vec![(3, vec![1, 3])]));
        drop(look);

        // The folder `d` moves into `b`, and `c` loses a tag.
        let mut edit = Edit::new(store.change()?);
        edit.rename(&File { parent: 2, path: b"/a/b/new".to_vec(), name_words: [(b"Fnew".to_vec(), vec![])].into(), ..file("/a/d") })?;
        c.tag_words.remove(&b"Cone"[..]);
        c.times.content = 9;
        edit.update(&c, News { tags: true, times: true, ..News::default() })?;
        edit.commit()?;
        let look = store.look()?;
        assert_eq!(look.path(5)?.as_deref(), Some(&b"/a/b/new/e"[..]));
        assert_eq!((look.inside(1)?, look.inside(2)?), (vec![2], vec![3, 4]));
        assert_eq!((files(&look, "Fd"), files(&look, "Fnew"), files(&look, "Cone"), files(&look, "Ctwo")), (vec![], vec![4], vec![], vec![3]));
        assert!(!look.contains(Table::Places, b"Cone")?);
        assert_eq!(look.times(3)?, Times { content: 9, properties: 8 });
        drop(look);

        let mut edit = Edit::new(store.change()?);
        assert!(!edit.remove_unless(2, &|path| path == b"/a/b/new/e")?);
        edit.commit()?;
        let look = store.look()?;
        assert_eq!(files(&look, "Mtext"), [4, 5]);
        drop(look);
        let mut edit = Edit::new(store.change()?);
        edit.remove(1)?;
        edit.commit()?;
        let mut left = BTreeSet::new();
        for (table, ..) in crate::store::TABLES {
            store.look()?.each(table, |key, _| left.insert((table as usize, key.to_vec())))?;
        }
        assert_eq!(left, BTreeSet::new());
        Ok(())
    }
}
