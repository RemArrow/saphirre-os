// SPDX-FileCopyrightText: 2011 Sebastian Trueg <trueg@kde.org>
// SPDX-FileCopyrightText: 2013-2014 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What has changed, and still has to get into the index. A program that writes into the same file all the time doesn't
//! keep us busy: the pauses for that file get longer.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::mem::take;
use std::time::{Duration, Instant};

/// After a file was looked at, it's left alone for a moment. Whoever goes on writing makes that longer.
const SHORTEST: Duration = Duration::from_secs(5);
const LONGEST: Duration = Duration::from_mins(1);
/// So long it counts as one that was just looked at.
const MEMORY: Duration = Duration::from_mins(2);

/// Paths are whole, and have no slash at the end.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// It came. A folder may have come with something in it.
    New(String),
    Changed(String),
    /// Tags and the like
    Properties(String),
    /// It went, with everything in it.
    Gone(String),
    Moved(String, String),
}

/// What happened to places, in this order. All of that comes before the files.
#[derive(Clone, Debug, PartialEq)]
pub enum Move {
    Gone(String),
    Moved(String, String),
}

/// What is new about a file
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    New,
    Changed,
    Properties,
}

#[derive(Default)]
pub struct Queue {
    moves: Vec<Move>,
    /// Files that are ready, by `Kind`
    ready: [BTreeSet<String>; 3],
    /// Files that somebody goes on writing into, and when they are next
    waiting: HashMap<String, Instant>,
    /// When a file was ready the last time
    seen: HashMap<String, Instant>,
}

/// This place, or something in it
fn is_at(path: &str, place: &str) -> bool { path.strip_prefix(place).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')) }

fn moved(path: &str, from: &str, to: &str) -> Option<String> { path.strip_prefix(from).filter(|rest| rest.is_empty() || rest.starts_with('/')).map(|rest| format!("{to}{rest}")) }

fn move_all<T>(all: &mut HashMap<String, T>, from: &str, to: &str) {
    all.retain(|path, _| !is_at(path, to));
    let old: Vec<String> = all.keys().filter(|p| is_at(p, from)).cloned().collect();
    for path in old {
        if let (Some(value), Some(new)) = (all.remove(&path), moved(&path, from, to)) {
            all.insert(new, value);
        }
    }
}

impl Queue {
    /// Everything that happened in one moment
    pub fn add(&mut self, events: impl IntoIterator<Item = Event>, now: Instant) {
        // Whether it's new, and whether what is in it has changed
        let mut files: BTreeMap<String, (bool, bool)> = BTreeMap::new();
        for event in events {
            match event {
                Event::New(path) => *files.entry(path).or_default() = (true, true),
                Event::Changed(path) => files.entry(path).or_default().1 = true,
                Event::Properties(path) => _ = files.entry(path).or_default(),
                Event::Gone(path) => {
                    files.retain(|file, _| !is_at(file, &path));
                    self.waiting.retain(|file, _| !is_at(file, &path));
                    self.seen.retain(|file, _| !is_at(file, &path));
                    self.ready.iter_mut().for_each(|list| list.retain(|file| !is_at(file, &path)));
                    self.moves.push(Move::Gone(path));
                }
                Event::Moved(from, to) => {
                    files.retain(|file, _| !is_at(file, &to));
                    files = files.into_iter().map(|(file, what)| (moved(&file, &from, &to).unwrap_or(file), what)).collect();
                    move_all(&mut self.waiting, &from, &to);
                    move_all(&mut self.seen, &from, &to);
                    for list in &mut self.ready {
                        list.retain(|file| !is_at(file, &to));
                        *list = take(list).into_iter().map(|file| moved(&file, &from, &to).unwrap_or(file)).collect();
                    }
                    self.moves.push(Move::Moved(from, to));
                }
            }
        }
        for (path, (is_new, is_changed)) in files {
            if !is_changed {
                self.ready[Kind::Properties as usize].insert(path);
            } else if let Some(time) = self.waiting.get_mut(&path) {
                *time = now + (time.saturating_duration_since(now) * 2).clamp(SHORTEST, LONGEST);
            } else if self.seen.get(&path).is_some_and(|seen| now.duration_since(*seen) < MEMORY) {
                self.waiting.insert(path, now + SHORTEST);
            } else {
                self.seen.insert(path.clone(), now);
                self.ready[if is_new { Kind::New } else { Kind::Changed } as usize].insert(path);
            }
        }
    }

    /// When `tick` has something to do
    pub fn next(&self) -> Option<Instant> { self.waiting.values().copied().chain(self.seen.values().map(|s| *s + MEMORY)).min() }

    pub fn tick(&mut self, now: Instant) {
        let due: Vec<String> = self.waiting.iter().filter(|(_, time)| **time <= now).map(|(path, _)| path.clone()).collect();
        self.seen.retain(|_, seen| now.duration_since(*seen) < MEMORY);
        for path in due {
            self.waiting.remove(&path);
            self.seen.insert(path.clone(), now);
            self.ready[Kind::Changed as usize].insert(path);
        }
    }

    pub fn has_moves(&self) -> bool { !self.moves.is_empty() }

    pub fn take_moves(&mut self) -> Vec<Move> { take(&mut self.moves) }

    /// The next files, all of them with the same kind of news
    pub fn take_files(&mut self) -> Option<(Kind, BTreeSet<String>)> {
        let kind = [Kind::New, Kind::Changed, Kind::Properties].into_iter().find(|kind| !self.ready[*kind as usize].is_empty())?;
        Some((kind, take(&mut self.ready[kind as usize])))
    }

    /// These came, too.
    pub fn add_new(&mut self, files: BTreeSet<String>) { self.ready[Kind::New as usize].extend(files); }

    /// The user doesn't want the others any more.
    pub fn keep(&mut self, wants: impl Fn(&str) -> bool) { self.ready.iter_mut().for_each(|list| list.retain(|path| wants(path))); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(queue: &mut Queue) -> Vec<(Kind, Vec<String>)> { std::iter::from_fn(|| queue.take_files()).map(|(kind, files)| (kind, files.into_iter().collect())).collect() }

    fn one(kind: Kind, path: &str) -> Vec<(Kind, Vec<String>)> { vec![(kind, vec![path.to_owned()])] }

    #[test]
    fn whoever_writes_a_lot_waits() {
        let (mut queue, start) = (Queue::default(), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        let changed = || [Event::Changed("/a".into())];
        queue.add([Event::New("/a".into()), Event::Changed("/a".into())], at(0));
        assert_eq!(files(&mut queue), one(Kind::New, "/a"));
        queue.add(changed(), at(1));
        assert_eq!(files(&mut queue), []);
        assert_eq!(queue.next(), Some(at(6)));
        queue.add(changed(), at(1));
        assert_eq!(queue.next(), Some(at(11)));
        for _ in 0..9 {
            queue.add(changed(), at(1));
        }
        assert_eq!(queue.waiting["/a"], at(61));
        queue.tick(at(60));
        assert_eq!(files(&mut queue), []);
        queue.tick(at(61));
        assert_eq!(files(&mut queue), one(Kind::Changed, "/a"));
        assert_eq!(queue.next(), Some(at(181)));
        queue.tick(at(181));
        assert_eq!(queue.next(), None);
        queue.add(changed(), at(182));
        assert_eq!(files(&mut queue), one(Kind::Changed, "/a"));
    }

    #[test]
    fn places_change() {
        let (mut queue, now) = (Queue::default(), Instant::now());
        queue.add([Event::New("/a".into()), Event::New("/a/x".into()), Event::Properties("/a.b".into()), Event::Gone("/a".into()), Event::New("/a/y".into())], now);
        assert_eq!(queue.take_moves(), [Move::Gone("/a".into())]);
        assert_eq!(files(&mut queue), [one(Kind::New, "/a/y"), one(Kind::Properties, "/a.b")].concat());
        queue.add([Event::Changed("/a/y".into())], now);
        queue.add([Event::New("/b/y".into()), Event::New("/a/z".into())], now);
        queue.add([Event::Moved("/a".into(), "/b".into())], now);
        assert_eq!(queue.waiting.keys().collect::<Vec<_>>(), ["/b/y"]);
        assert!(queue.has_moves());
        assert_eq!(queue.take_moves(), [Move::Moved("/a".into(), "/b".into())]);
        assert_eq!(files(&mut queue), one(Kind::New, "/b/z"));
        queue.add([Event::New("/c".into()), Event::New("/d".into())], now);
        queue.keep(|path| path != "/c");
        queue.add_new(["/e".to_owned()].into());
        assert_eq!(files(&mut queue), [(Kind::New, vec!["/d".to_owned(), "/e".to_owned()])]);
    }
}
