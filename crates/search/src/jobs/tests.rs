// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Random things happen in a folder. Whoever has heard of each of them must know the same as somebody who looks at
//! everything for the first time.
use super::*;
use happen::happen;
use crate::folders::Settings;
use crate::queue::Queue;
use crate::store::TABLES;
use std::sync::Arc;
use crate::watch::{self, Watch};
use saphirre_kde::testing::Random;
use std::collections::BTreeMap;
use std::fs;
use std::thread::sleep;
use std::time::{Duration, Instant};
use tempfile::TempDir;

#[path = "../../tests/compare/happen.rs"]
mod happen;

type Dump = BTreeMap<(&'static str, Vec<u8>), Vec<Vec<u8>>>;

fn dump(jobs: &Jobs, without: &[&str]) -> Result<Dump> {
    let (look, mut all) = (jobs.store.look()?, Dump::new());
    for (table, name, ..) in TABLES {
        if !without.contains(&name.to_str()?) {
            look.each(table, |key, value| {
                all.entry((name.to_str().unwrap(), key.to_vec())).or_default().push(value.to_vec());
                true
            })?;
        }
    }
    Ok(all)
}

fn compare(what: &str, ours: &Dump, right: &Dump) {
    let show = |d: &Dump, key| d.get(key).map(|v| v.iter().map(|v| v.escape_ascii().to_string()).collect::<Vec<_>>());
    let keys: BTreeSet<_> = ours.keys().chain(right.keys()).filter(|k| ours.get(*k) != right.get(*k)).collect();
    let all: Vec<_> = keys.iter().take(12).map(|k| format!("{} {}: {:?} instead of {:?}", k.0, k.1.escape_ascii(), show(ours, k), show(right, k))).collect();
    assert!(all.is_empty(), "{what}: {} differ\n{}", keys.len(), all.join("\n"));
}

fn same(what: &str, folders: &Folders, ours: &Jobs, right: &Jobs, without: &[&str]) -> Result<()> {
    let (mut ours, mut right) = (dump(ours, without)?, dump(right, without)?);
    if !folders.only_names() {
        // What kind of file it is, only the reader finds out in the end. So it has to look into all of them.
        for all in [&mut ours, &mut right] {
            let is_kind = |word: &[u8]| matches!(word, [b'M', ..] | [b'T', b'0'..=b'9']);
            all.retain(|(table, key), _| !matches!(*table, "docterms" | "documentdatadb") && !(*table == "postingdb" && is_kind(key)));
        }
        ours.retain(|key, _| key.0 != "indexingleveldb" || right.contains_key(key));
    }
    compare(what, &ours, &right);
    Ok(())
}

struct Test {
    root: TempDir,
    folders: Arc<Folders>,
    jobs: Jobs,
    queue: Queue,
    news: async_channel::Receiver<watch::News>,
    _watch: Watch,
}

impl Test {
    fn new(only_names: bool) -> Result<Self> {
        let root = TempDir::new()?;
        let path = |p: &str| root.path().join(p).to_string_lossy().into_owned();
        fs::create_dir_all(path("home/without"))?;
        let folders = Arc::new(Folders::new(Settings::only(vec![path("home")], vec![path("home/without")], only_names), &[]));
        let (send, news) = async_channel::unbounded();
        let watch = Watch::start(folders.clone(), send)?;
        assert_eq!(news.recv_blocking()?, watch::News::Ready);
        let jobs = Jobs::new(Store::open(&root.path().join("index"))?);
        jobs.check(&folders, false)?;
        Ok(Self { root, folders, jobs, queue: Queue::default(), news, _watch: watch })
    }

    /// Hears what has happened, and does something about it.
    fn work(&mut self) -> Result<()> {
        while let Ok(news) = self.news.try_recv() {
            let watch::News::Events(events) = news else { panic!("{news:?}") };
            self.queue.add(events, Instant::now());
        }
        // Nobody wants to wait here.
        self.queue.tick(Instant::now() + Duration::from_mins(5));
        let new = self.jobs.moves(&self.folders, &self.queue.take_moves())?;
        self.queue.add_new(new);
        while let Some((kind, files)) = self.queue.take_files() {
            self.jobs.files(&self.folders, &files, kind)?;
        }
        Ok(())
    }

    fn compare(&self, what: &str) -> Result<()> {
        let folder = TempDir::new()?;
        let fresh = Jobs::new(Store::open(folder.path())?);
        fresh.check(&self.folders, false)?;
        // Nobody hears when something new in a folder changes its time, or a new name that of a file.
        same(what, &self.folders, &self.jobs, &fresh, &["documenttimedb", "mtimedb"])?;
        self.jobs.check(&self.folders, false)?;
        same(&format!("{what}, after a full look"), &self.folders, &self.jobs, &fresh, &[])
    }
}

const ROUNDS: usize = 10;

/// Most of the time is waiting, so all of them run at once. `SEED` picks the one that failed.
fn seeds(test: impl Fn(u64) -> Result<()> + Sync) {
    let one = std::env::var("SEED").ok().and_then(|s| s.parse().ok());
    std::thread::scope(|scope| {
        for seed in one.map_or(1..=16, |s| s..=s) {
            let test = &test;
            scope.spawn(move || test(seed).unwrap());
        }
    });
}

#[test]
fn whatever_happens() {
    seeds(|seed| {
        let (mut test, mut random) = (Test::new(seed % 2 == 0)?, Random(seed));
        for round in 0..ROUNDS {
            let mut log = Vec::new();
            for _ in 0..random.below(25) {
                log.push(happen(test.root.path(), &mut random));
                if random.below(5) == 0 {
                    // Somewhere in the middle
                    sleep(Duration::from_millis(15));
                    test.work()?;
                }
            }
            let events = watch::tests::hear(&test.news, &test.root.path().join("home"))?;
            test.queue.add(events, Instant::now());
            test.work()?;
            test.compare(&format!("seed {seed}, round {round}:\n{}\n", log.join("\n")))?;
        }
        Ok(())
    });
}

#[test]
fn while_nobody_was_there() {
    seeds(|seed| {
        let (test, mut random) = (Test::new(seed % 2 == 0)?, Random(seed));
        for round in 0..ROUNDS {
            // Times are whole seconds, so what comes right after the last look can't be told apart.
            sleep(Duration::from_millis(1010));
            let log: Vec<String> = (0..random.below(25)).map(|_| happen(test.root.path(), &mut random)).collect();
            let folder = TempDir::new()?;
            let fresh = Jobs::new(Store::open(folder.path())?);
            test.jobs.check(&test.folders, false)?;
            fresh.check(&test.folders, false)?;
            same(&format!("seed {seed}, round {round}:\n{}\n", log.join("\n")), &test.folders, &test.jobs, &fresh, &[])?;
        }
        Ok(())
    });
}
