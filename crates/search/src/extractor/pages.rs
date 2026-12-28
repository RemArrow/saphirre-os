// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reads the small index that KDE's program has written in its cell. If one of its libraries was taken over by a file,
//! anything can be in there, and LMDB believes what is in its files. So this reads LMDB's format by itself, and only what
//! is needed: it looks at each number before it goes there, and at no page twice.
use super::talk::Content;
use crate::codec;
use crate::index::Id;
use std::collections::{HashMap, HashSet};

const PAGE: usize = 4096;
const HEAD: usize = 16;
const MAGIC: u32 = 0xbeef_c0de;
/// Kinds of pages and entries
const BRANCH: u16 = 1;
const LEAF: u16 = 2;
const OVERFLOW: u16 = 4;
const FAR: u16 = 1;
const TABLE: u16 = 2;
const DEEPEST: usize = 32;
const NOTHING: u64 = u64::MAX;

fn number<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> { bytes.get(at..)?.first_chunk().copied() }
fn small(bytes: &[u8], at: usize) -> Option<u16> { number(bytes, at).map(u16::from_le_bytes) }
fn middle(bytes: &[u8], at: usize) -> Option<u32> { number(bytes, at).map(u32::from_le_bytes) }
fn large(bytes: &[u8], at: usize) -> Option<u64> { number(bytes, at).map(u64::from_le_bytes) }

struct Pages<'a>(&'a [u8]);

impl<'a> Pages<'a> {
    fn from(&self, page: u64) -> Option<&'a [u8]> { self.0.get(usize::try_from(page).ok()?.checked_mul(PAGE)?..).filter(|p| p.len() >= PAGE) }

    /// The first page of the list of tables. Two pages say where it is, and the one that was written last counts.
    fn root(&self) -> Option<u64> {
        let last = (0..2).filter_map(|n| self.from(n)).filter(|p| middle(p, HEAD) == Some(MAGIC)).max_by_key(|p| large(p, HEAD + 128))?;
        // Before it are the magic number, a version, an address, a size, and the same about the empty pages.
        large(last, HEAD + 24 + 48 + 40)
    }

    /// Goes through a table in its order. Nothing if something in it is wrong.
    fn each(&self, root: u64, each: &mut impl FnMut(&'a [u8], &'a [u8], u16) -> Option<()>) -> Option<()> {
        if root == NOTHING { Some(()) } else { self.below(root, 0, &mut HashSet::new(), each) }
    }

    fn below(&self, number: u64, depth: usize, seen: &mut HashSet<u64>, each: &mut impl FnMut(&'a [u8], &'a [u8], u16) -> Option<()>) -> Option<()> {
        let page = &self.from(number).filter(|_| depth < DEEPEST && seen.insert(number))?[..PAGE];
        let (kind, end) = (small(page, 10)?, usize::from(small(page, 12)?));
        for at in (HEAD..end.min(PAGE)).step_by(2) {
            let entry = page.get(usize::from(small(page, at)?)..)?;
            let (low, high, flags, size) = (small(entry, 0)?, small(entry, 2)?, small(entry, 4)?, usize::from(small(entry, 6)?));
            let size_after = u32::from(low) | u32::from(high) << 16;
            let (key, value) = entry.get(8..)?.split_at_checked(size)?;
            match kind & (BRANCH | LEAF | OVERFLOW) {
                BRANCH => self.below(u64::from(size_after) | u64::from(flags) << 32, depth + 1, seen, each)?,
                LEAF if flags & FAR != 0 => {
                    let far = self.from(large(value, 0)?).filter(|p| small(p, 10).is_some_and(|k| k & OVERFLOW != 0))?;
                    each(key, far.get(HEAD..)?.get(..size_after as usize)?, flags)?;
                }
                LEAF => each(key, value.get(..size_after as usize)?, flags)?,
                _ => return None,
            }
        }
        Some(())
    }

    fn tables(&self) -> Option<HashMap<&'a [u8], u64>> {
        let mut all = HashMap::new();
        self.each(self.root()?, &mut |name, value, flags| {
            if flags & TABLE != 0 {
                all.insert(name, large(value, 40)?);
            }
            Some(())
        })?;
        Some(all)
    }
}

/// What to do with a key and its value
type Each<'a> = dyn FnMut(&[u8], &[u8]) -> Option<()> + 'a;

/// What is known about these files now. Nothing about one that nobody has read yet, and nothing at all if it is broken.
pub fn read(index: &[u8], files: &[Id]) -> Option<Vec<Option<Content>>> {
    let pages = Pages(index);
    let tables = pages.tables()?;
    let wanted: HashMap<Id, usize> = files.iter().enumerate().map(|(at, id)| (*id, at)).collect();
    let place = |key: &[u8]| wanted.get(&Id::from_ne_bytes(key.try_into().ok()?)).copied();
    let mut all: Vec<Option<Content>> = files.iter().map(|_| Some(Content::default())).collect();
    let each = |name: &str, each: &mut Each| pages.each(*tables.get(name.as_bytes())?, &mut |key, value, _| each(key, value));
    each("docterms", &mut |id, words| {
        if let Some(content) = place(id).and_then(|at| all[at].as_mut()) {
            content.words = codec::read_words(words).into_iter().map(|w| (w, Vec::new())).collect();
        }
        Some(())
    })?;
    each("documentdatadb", &mut |id, about| {
        if let Some(content) = place(id).and_then(|at| all[at].as_mut()) {
            content.about = about.to_vec();
        }
        Some(())
    })?;
    each("positiondb", &mut |word, places| {
        for (id, places) in codec::read_places(places) {
            if let Some(known) = wanted.get(&id).and_then(|at| all[*at].as_mut()?.words.get_mut(word)) {
                *known = places;
            }
        }
        Some(())
    })?;
    each("indexingleveldb", &mut |id, _| {
        if let Some(at) = place(id) {
            all[at] = None;
        }
        Some(())
    })?;
    Some(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{Edit, File, Known, Words};
    use crate::store::Store;
    use saphirre_kde::testing::Random;
    use std::fs;

    /// An index with so many files, made by LMDB, and what is in it
    fn index(count: u64) -> anyhow::Result<(Vec<u8>, Vec<Content>)> {
        let folder = tempfile::tempdir()?;
        let store = Store::open(folder.path())?;
        let mut random = Random(count);
        let mut all = Vec::new();
        // In several steps, so that there are old pages in the file, too
        for from in (1..=count).step_by(7) {
            let mut edit = Edit::new(store.change()?);
            for id in from..(from + 7).min(count + 1) {
                edit.add(&File { id, path: format!("/f{id}").into(), is_unread: true, ..File::default() }, &|_| None)?;
                let words: Words = (0..random.below(900)).map(|n| (format!("word{}", random.below(5000)).into_bytes(), if n % 9 == 0 { vec![] } else { (0..1 + random.below(40)).map(|p| p as u32 * 3 + 1).collect() })).collect();
                let content = Content { words: if words.is_empty() { [(b"one".to_vec(), vec![1])].into() } else { words }, about: "x".repeat(random.below(9000) as usize + 1).into() };
                edit.set_content(id, &content.words, &content.about)?;
                all.push(content);
            }
            edit.commit()?;
        }
        assert_eq!(store.look()?.unread()?, 0);
        drop(store);
        Ok((fs::read(folder.path().join("index"))?, all))
    }

    #[test]
    fn as_lmdb_writes_it() -> anyhow::Result<()> {
        for count in [1, 5, 40, 160] {
            let (bytes, all) = index(count)?;
            let ids: Vec<Id> = (1..=count).rev().collect();
            let read = read(&bytes, &ids).unwrap();
            assert!(read.iter().rev().zip(&all).all(|(a, b)| a.as_ref() == Some(b)), "{count}");
        }
        Ok(())
    }

    #[test]
    fn broken_ones() -> anyhow::Result<()> {
        let (bytes, _) = index(6)?;
        let (mut random, mut some) = (Random(3), 0);
        assert_eq!(read(&[], &[1]), None);
        assert_eq!(read(&[0; 20_000], &[1]), None);
        for _ in 0..1000 {
            let mut bytes = bytes.clone();
            for _ in 0..=random.below(4) {
                let (at, value) = (random.below(bytes.len() as u64) as usize, random.below(256) as u8);
                match random.below(4) {
                    0 => bytes[at] = value,
                    // The heads of the pages are where it hurts.
                    1 | 2 => bytes[at / PAGE * PAGE + (at % 40)] = value,
                    _ => bytes.truncate(at),
                }
                if bytes.is_empty() {
                    break;
                }
            }
            some += usize::from(read(&bytes, &[1, 2, 3]).is_some());
        }
        assert!(some > 20, "{some}");
        Ok(())
    }
}
