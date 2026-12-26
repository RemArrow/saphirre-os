// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! File managers hear that something else changed the trash or the list of network folders.
use super::{PROGRAMS, begin, world};
use anyhow::{Result, ensure};
use saphirre_kde::testing::World;
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;
use zbus::MatchRule;
use zbus::blocking::MessageIterator;

type Step = (&'static str, fn(&Path) -> Result<()>);

const STEPS: [Step; 24] = [
    ("a file", |d| Ok(fs::write(d.join("Trash/files/a"), "a")?)),
    ("its text", |d| Ok(fs::write(d.join("Trash/files/a"), "b")?)),
    ("another name", |d| Ok(fs::rename(d.join("Trash/files/a"), d.join("Trash/files/b"))?)),
    ("its rights", |d| Ok(fs::set_permissions(d.join("Trash/files/b"), fs::Permissions::from_mode(0o600))?)),
    ("where it was", |d| Ok(fs::write(d.join("Trash/info/b.trashinfo"), "[Trash Info]\n")?)),
    ("out of the trash", |d| Ok(fs::rename(d.join("Trash/files/b"), d.join("b"))?)),
    ("into the trash", |d| Ok(fs::rename(d.join("b"), d.join("Trash/files/b"))?)),
    ("away", |d| Ok(fs::remove_file(d.join("Trash/files/b"))?)),
    ("a folder", |d| Ok(fs::create_dir(d.join("Trash/files/f"))?)),
    ("in the folder", |d| Ok(fs::write(d.join("Trash/files/f/a"), "a")?)),
    ("a thousand", |d| (0..1000).try_for_each(|i| Ok(fs::write(d.join(format!("Trash/files/{i}")), "")?))),
    ("no trash", |d| Ok(fs::remove_dir_all(d.join("Trash"))?)),
    ("trash again", |d| Ok(fs::create_dir_all(d.join("Trash/files"))?)),
    ("a file in it", |d| Ok(fs::write(d.join("Trash/files/a"), "a")?)),
    ("something else", |d| Ok(fs::write(d.join("other"), "a")?)),
    ("network folders", |d| Ok(fs::create_dir(d.join("remoteview"))?)),
    ("one", |d| Ok(fs::write(d.join("remoteview/server.desktop"), "[Desktop Entry]\n")?)),
    ("changed", |d| Ok(fs::write(d.join("remoteview/server.desktop"), "[Desktop Entry]\nType=Link\n")?)),
    ("one less", |d| Ok(fs::remove_file(d.join("remoteview/server.desktop"))?)),
    ("no network folders", |d| Ok(fs::remove_dir(d.join("remoteview"))?)),
    ("network folders again", |d| Ok(fs::create_dir(d.join("remoteview"))?)),
    ("two", |d| Ok(fs::write(d.join("remoteview/other.desktop"), "[Desktop Entry]\n")?)),
    ("on the other disk", |_| Ok(fs::write(disk().join(".Trash-0/files").join(process::id().to_string()), "")?)),
    ("away from there", |_| Ok(fs::remove_file(disk().join(".Trash-0/files").join(process::id().to_string()))?)),
];

fn disk() -> PathBuf { PathBuf::from("/mnt/disk") }

fn run(program: &str, arguments: &[&str]) -> Result<()> {
    ensure!(Command::new(program).args(arguments).status()?.success(), "{program} {arguments:?}");
    Ok(())
}

/// A part of a real disk, so that it looks like one.
fn attach() -> Result<()> { run("mount", &["--bind", "/work/target/test-disk", "/mnt/disk"]) }

struct Stage {
    _world: World,
    data: PathBuf,
    heard: Mutex<Receiver<String>>,
}

impl Stage {
    fn new(program: &str) -> Result<Self> {
        let mut world = world(program)?;
        let data = world.folder.join("home/.local/share");
        let (send, heard) = mpsc::channel();
        let ears = world.session.connect()?;
        let rule = MatchRule::builder().interface("org.kde.KDirNotify")?.build();
        let signals = MessageIterator::for_match_rule(rule, &ears, Some(4096))?;
        thread::spawn(move || {
            for signal in signals.flatten() {
                let (header, body) = (signal.header(), signal.body());
                let what = body.deserialize::<Vec<String>>().or_else(|_| body.deserialize::<String>().map(|s| vec![s]));
                if send.send(format!("{} {:?} {what:?}", header.path().map_or("", |p| p.as_str()), header.member())).is_err() {
                    break;
                }
            }
        });
        let _bus = begin(&mut world, program)?;
        let stage = Self { _world: world, data, heard: Mutex::new(heard) };
        stage.all();
        Ok(stage)
    }

    /// What was said, however often, until it is quiet.
    fn all(&self) -> BTreeSet<String> {
        let heard = self.heard.lock().expect("ears");
        std::iter::from_fn(|| heard.recv_timeout(Duration::from_millis(1200)).ok()).collect()
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_folders() -> Result<()> {
    fs::create_dir_all("/work/target/test-disk/.Trash-0/files")?;
    fs::create_dir_all("/work/target/test-disk/.Trash-0/info")?;
    fs::create_dir_all(disk())?;
    attach()?;
    let stages = PROGRAMS.map(Stage::new);
    let [Ok(theirs), Ok(ours)] = &stages else { anyhow::bail!("{:?}", stages.map(|s| s.err())) };
    let mut heard = 0;
    for (what, step) in STEPS {
        step(&theirs.data)?;
        // Both share the other disk.
        if !what.ends_with("disk") && !what.ends_with("there") {
            step(&ours.data)?;
        }
        let (wanted, seen) = thread::scope(|s| {
            let wanted = s.spawn(|| theirs.all());
            let seen = ours.all();
            (wanted.join().expect("ears"), seen)
        });
        println!("{what}: {wanted:?}");
        // KDE's misses a folder that is made in a new one if it isn't quick enough.
        ensure!(wanted == seen || what == "trash again" && wanted.is_empty(), "{what}: {seen:?} instead of {wanted:?}");
        heard += usize::from(!seen.is_empty());
    }
    println!("{} steps, {heard} heard, 0 differ", STEPS.len());
    // Without UDisks, KDE's doesn't notice disks that come and go. Ours asks Linux.
    let trash = |stage: &Stage| stage.all().iter().any(|l| l.contains("trash:/"));
    run("umount", &["/mnt/disk"])?;
    ensure!(trash(ours), "nobody said that the disk is gone");
    attach()?;
    ensure!(trash(ours), "nobody said that the disk is there");
    fs::write("/mnt/disk/.Trash-0/files/new", "")?;
    ensure!(trash(ours), "the disk that came back isn't watched");
    fs::remove_file("/mnt/disk/.Trash-0/files/new")?;
    run("umount", &["/mnt/disk"])
}
