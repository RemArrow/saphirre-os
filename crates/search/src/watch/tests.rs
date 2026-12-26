// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::folders::Settings;
use std::cell::RefCell;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

/// Everything that has happened until now. The events come in their order, so ours is the last one.
pub fn hear(news: &async_channel::Receiver<News>, folder: &Path) -> Result<Vec<Event>> {
    thread::sleep(PATIENCE + Duration::from_millis(300));
    let last = folder.join("the last one");
    fs::write(&last, "")?;
    fs::remove_file(&last)?;
    let last = last.to_string_lossy().into_owned();
    let mut all = Vec::new();
    // What moved away and didn't come back can be behind it.
    while !all.contains(&Event::Gone(last.clone())) {
        match news.recv_blocking()? {
            News::Events(events) => all.extend(events),
            other => anyhow::bail!("{other:?}"),
        }
    }
    all.retain(|e| !matches!(e, Event::New(path) | Event::Changed(path) | Event::Gone(path) if *path == last));
    all.dedup();
    Ok(all)
}

struct Test {
    folder: TempDir,
    last: RefCell<&'static str>,
    news: async_channel::Receiver<News>,
    watch: Watch,
}

impl Test {
    fn new(prepare: impl FnOnce(&Path)) -> Result<Self> {
        let folder = TempDir::new()?;
        fs::create_dir(folder.path().join("in"))?;
        prepare(folder.path());
        let (send, news) = async_channel::unbounded();
        let watch = Watch::start(Self::folders(folder.path(), &["in"], &["in/without"]), send)?;
        assert_eq!(news.recv_blocking()?, News::Ready);
        Ok(Self { folder, last: RefCell::new("in"), news, watch })
    }

    fn folders(root: &Path, all: &[&str], without: &[&str]) -> Arc<Folders> {
        let paths = |all: &[&str]| all.iter().map(|p| root.join(p).to_string_lossy().into_owned()).collect::<Vec<_>>();
        Arc::new(Folders::new(Settings::only(paths(all), paths(without), false), &[]))
    }

    /// Everything that has happened until now
    fn hear(&self) -> Vec<Event> { hear(&self.news, Path::new(&self.path(&self.last.borrow()))).unwrap() }

    fn path(&self, path: &str) -> String { self.folder.path().join(path).to_string_lossy().into_owned() }

    fn check(&self, expected: &[(char, &str)]) {
        let expected: Vec<Event> = expected
            .iter()
            .map(|(what, path)| match what {
                'n' => Event::New(self.path(path)),
                'c' => Event::Changed(self.path(path)),
                'p' => Event::Properties(self.path(path)),
                'g' => Event::Gone(self.path(path)),
                _ => path.split_once(' ').map(|(from, to)| Event::Moved(self.path(from), self.path(to))).unwrap(),
            })
            .collect();
        assert_eq!(self.hear(), expected);
    }
}

#[test]
fn files_come_and_go() -> Result<()> {
    let test = Test::new(|root| fs::create_dir_all(root.join("in/a/b")).unwrap())?;
    fs::write(test.path("in/a/b/one.txt"), "x")?;
    fs::write(test.path("in/a/b/one.o"), "x")?;
    test.check(&[('n', "in/a/b/one.txt"), ('c', "in/a/b/one.txt")]);
    fs::rename(test.path("in/a/b/one.txt"), test.path("in/two.txt"))?;
    fs::rename(test.path("in/two.txt"), test.path("out.txt"))?;
    test.check(&[('m', "in/a/b/one.txt in/two.txt"), ('g', "in/two.txt")]);
    fs::rename(test.path("out.txt"), test.path("in/two.txt"))?;
    fs::remove_file(test.path("in/two.txt"))?;
    test.check(&[('g', "in/two.txt"), ('n', "in/two.txt"), ('g', "in/two.txt")]);
    // Many programs save like that.
    fs::write(test.path("in/three.txt"), "x")?;
    fs::write(test.path("in/three.tmp"), "xy")?;
    test.check(&[('n', "in/three.txt"), ('c', "in/three.txt")]);
    fs::rename(test.path("in/three.tmp"), test.path("in/three.txt"))?;
    test.check(&[('m', "in/three.tmp in/three.txt")]);
    fs::rename(test.path("in/three.txt"), test.path("in/three.o"))?;
    test.check(&[('g', "in/three.txt")]);
    Ok(())
}

#[test]
fn folders_come_and_go() -> Result<()> {
    let test = Test::new(|root| {
        fs::create_dir_all(root.join("in/a/b/c")).unwrap();
        fs::create_dir_all(root.join("other/d")).unwrap();
        fs::create_dir_all(root.join("in/without")).unwrap();
    })?;
    // KDE's goes on with the old paths below.
    fs::rename(test.path("in/a"), test.path("in/new"))?;
    fs::write(test.path("in/new/b/c/one.txt"), "")?;
    test.check(&[('m', "in/a in/new"), ('n', "in/new/b/c/one.txt"), ('c', "in/new/b/c/one.txt")]);
    fs::rename(test.path("other"), test.path("in/other"))?;
    test.check(&[('g', "in/other"), ('n', "in/other")]);
    fs::write(test.path("in/other/d/two.txt"), "")?;
    test.check(&[('n', "in/other/d/two.txt"), ('c', "in/other/d/two.txt")]);
    // Nobody hears about what is outside.
    fs::rename(test.path("in/new"), test.path("new"))?;
    test.check(&[('g', "in/new")]);
    fs::write(test.path("new/b/c/three.txt"), "")?;
    fs::write(test.path("in/without/three.txt"), "")?;
    test.check(&[]);
    // Into one that isn't wanted, and out again
    fs::rename(test.path("in/other"), test.path("in/without/other"))?;
    test.check(&[('g', "in/other")]);
    fs::rename(test.path("in/without/other"), test.path("in/other"))?;
    test.check(&[('g', "in/other"), ('n', "in/other")]);
    fs::write(test.path("in/other/d/four.txt"), "")?;
    test.check(&[('n', "in/other/d/four.txt"), ('c', "in/other/d/four.txt")]);
    fs::remove_dir_all(test.path("in/other"))?;
    let gone = test.hear();
    assert_eq!(gone.last(), Some(&Event::Gone(test.path("in/other"))), "{gone:?}");
    // A folder over an empty one
    fs::create_dir_all(test.path("in/x/y"))?;
    fs::create_dir(test.path("in/z"))?;
    test.hear();
    fs::rename(test.path("in/x"), test.path("in/z"))?;
    fs::write(test.path("in/z/y/five.txt"), "")?;
    test.check(&[('m', "in/x in/z"), ('n', "in/z/y/five.txt"), ('c', "in/z/y/five.txt")]);
    Ok(())
}

#[test]
fn other_folders() -> Result<()> {
    let test = Test::new(|root| {
        fs::create_dir_all(root.join("in/without/deep")).unwrap();
        fs::create_dir_all(root.join("second")).unwrap();
        fs::create_dir_all(root.join("in/a/b")).unwrap();
    })?;
    test.watch.change(Test::folders(test.folder.path(), &["second", "in/a/b", "in/without"], &["in"]));
    test.last.replace("in/a/b");
    assert_eq!(test.news.recv_blocking()?, News::Ready);
    for file in ["in/one", "in/a/one", "in/a/b/one", "in/without/deep/one", "second/one"] {
        fs::write(test.path(file), "")?;
    }
    test.check(&["in/a/b/one", "in/without/deep/one", "second/one"].iter().flat_map(|f| [('n', *f), ('c', *f)]).collect::<Vec<_>>());
    // From one to another
    fs::rename(test.path("in/without/deep"), test.path("second/deep"))?;
    fs::write(test.path("second/deep/two"), "")?;
    test.check(&[('m', "in/without/deep second/deep"), ('n', "second/deep/two"), ('c', "second/deep/two")]);
    // One of ours itself goes.
    fs::remove_dir_all(test.path("second"))?;
    assert_eq!(test.hear().last(), Some(&Event::Gone(test.path("second"))));
    Ok(())
}

#[test]
fn many_at_once() -> Result<()> {
    let test = Test::new(|_| {})?;
    for a in 0..40 {
        for b in 0..20 {
            fs::create_dir_all(test.path(&format!("in/{a}/{b}/c")))?;
            fs::write(test.path(&format!("in/{a}/{b}/c/file")), "")?;
        }
    }
    let events = test.hear();
    // Each file is in a folder that came, or came by itself.
    let new: std::collections::HashSet<&str> = events.iter().filter_map(|e| if let Event::New(path) = e { Some(&**path) } else { None }).collect();
    for a in 0..40 {
        for b in 0..20 {
            assert!([format!("in/{a}"), format!("in/{a}/{b}"), format!("in/{a}/{b}/c"), format!("in/{a}/{b}/c/file")].iter().any(|p| new.contains(&*test.path(p))), "{a} {b}");
        }
    }
    fs::write(test.path("in/39/19/c/later"), "")?;
    test.check(&[('n', "in/39/19/c/later"), ('c', "in/39/19/c/later")]);
    Ok(())
}
