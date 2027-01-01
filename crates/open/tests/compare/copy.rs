// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kdecp` and `kdemv` with made-up folders, and what is there if they are ended somewhere in between.
use super::files::{LANGUAGES, coded, tree};
use super::{Case, HANDED, OURS, Seen, Stage, THEIRS, What, compare, describe, words};
use anyhow::{Context, Result, ensure};
use rustix::process::{Pid, Signal, kill_process};
use saphirre_kde::testing::Random;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, File};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Most of these allow everything that is needed.
const RIGHTS: [u32; 12] = [0, 0, 0, 0, 0, 0, 0o600, 0o640, 0o4755, 0o500, 0o400, 0o755];

fn transfer(r: &mut Random, folder: &str) -> (&'static str, Case) {
    let mut files: Vec<_> = tree(r, folder, &RIGHTS).into_iter().map(|(n, w, m)| (n, if matches!(&w, What::Link(to) if to == "/dev/null" || to == "..") { What::Link("keep".into()) } else { w }, m)).collect();
    // Each one is different, so that nobody takes one for the other.
    for (n, (_, what, _)) in files.iter_mut().enumerate() {
        if let What::File(bytes) = what {
            bytes.extend(format!("{n}").bytes());
        }
    }
    let base = r.one(&["home/to", "home/to", "disk/to", "disk"]);
    let names: Vec<String> = files.iter().filter_map(|(n, ..)| Some(n.to_str()?.strip_prefix("home/")?.split('/').next()?.to_owned())).collect::<BTreeSet<_>>().into_iter().collect();
    if base != "disk" && r.below(5) > 0 {
        files.push((base.into(), What::Folder, r.one(&[0, 0, 0, 0, 0o500, 0o2755])));
        for name in names.iter().filter(|_| base.len() > 4) {
            let what = match r.below(12) {
                0 => What::File(format!("old {name}").into()),
                1 => What::Folder,
                2 => What::Link("../keep".into()),
                _ => continue,
            };
            files.push((format!("{base}/{name}").into(), what, 0));
        }
    }
    let typed = |r: &mut Random, name: &str| match r.below(8) {
        0..3 if name.starts_with("home/") => name["home/".len()..].to_owned(),
        3 => format!("file://{}", coded(&format!("{folder}/{name}"))),
        4 => format!("{folder}/{name}/"),
        _ => format!("{folder}/{name}"),
    };
    let is_move = r.below(2) == 0;
    let (name, mut arguments) = match r.below(4) {
        0 => ("kioclient", words(&[if is_move { r.one(&["mv", "move"]) } else { r.one(&["cp", "copy"]) }])),
        _ => (if is_move { "kdemv" } else { "kdecp" }, Vec::new()),
    };
    if r.below(3) == 0 {
        arguments.insert(0, "--overwrite".into());
    }
    arguments.push("--".into());
    for _ in 0..r.one(&[1, 1, 1, 2, 3]) {
        // Those on top more often than those in other folders
        let source = if r.below(3) > 0 { format!("home/{}", r.one(&names)) } else { r.one(&files).0.to_string_lossy().into_owned() };
        // With a slash at the end, KDE's makes strange names of them.
        arguments.push(typed(r, &source).trim_end_matches('/').into());
    }
    let to = match r.below(12) {
        0 => format!("{base}/new"),
        1 => format!("{base}/new/deep"),
        2 => format!("home/{}", r.one(&names)),
        3 => r.one(&files).0.to_string_lossy().into_owned(),
        _ => base.into(),
    };
    // KDE's takes a new name without its whole path for a web address.
    let is_there = files.iter().any(|(n, what, _)| n.to_str().is_some_and(|n| n == to && !matches!(what, What::Link(_)) || n.starts_with(&format!("{to}/"))));
    arguments.push(if is_there { typed(r, &to) } else { Some(typed(r, &to)).filter(|t| t.starts_with('/') || t.starts_with("file:")).unwrap_or_else(|| format!("{folder}/{to}")) }.into());
    let variables = vec![("LANG".into(), r.one(&LANGUAGES).into())];
    (name, Case { files, arguments, variables, is_somebody: r.below(2) == 0, is_exact: true, ..Case::default() })
}

/// What is in all files, wherever they are, without what `is_exact` adds
fn contents(seen: &Seen) -> BTreeSet<&[u8]> { seen.files.values().filter(|(mode, _)| mode & 0o170_000 == 0o100_000).map(|(_, b)| &b[..b.windows(2).rposition(|w| w == b"\n[").unwrap_or(b.len())]).collect() }

fn settle(case: &Case, seen: &mut [Seen; 2]) {
    for s in &mut *seen {
        // The same folder with a slash or without, in any order, and KDE's says some things more than once.
        // It says for each link alone that it is gone.
        let single = |line: String| match line.split_once("FilesRemoved ([") {
            Some((before, all)) => all.trim_end_matches("],)").split(", ").map(|one| format!("{before}FilesRemoved {one}")).collect(),
            None => vec![line],
        };
        s.said = s.said.iter().flat_map(|l| single(l.replace("/\"", "\""))).collect();
        s.said.sort();
        s.said.dedup();
    }
    let before: BTreeSet<&[u8]> = case.files.iter().filter_map(|(_, w, _)| if let What::File(b) = w { Some(&b[..]) } else { None }).collect();
    let after = contents(&seen[1]);
    let may_replace = case.arguments.iter().any(|a| a == "--overwrite");
    // Whatever has gone wrong: everything is whole, and nothing is gone that nobody wanted to replace.
    let is_safe = after.is_subset(&before) && (may_replace || before.is_subset(&after));
    let is_move = case.files.iter().any(|(n, ..)| n.as_bytes().starts_with(b"home/") && !seen[1].files.contains_key(n));
    let last = |path: &str| path.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_owned();
    let words: Vec<String> = case.arguments.iter().skip_while(|a| *a != "--").skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let (to, sources) = words.split_last().expect("words");
    if to.ends_with('/') {
        // KDE's takes the new folder for the one that it is in.
        seen.iter_mut().for_each(|s| s.said.retain(|l| !["FilesAdded", "FilesRemoved", "FileRenamed"].iter().any(|n| l.contains(n))));
    }
    let names: BTreeSet<_> = sources.iter().map(|s| if s.starts_with("file://") { last(s) } else { last(&coded(s)) }).collect();
    let mine = seen[1].complaints.concat();
    let says = |all: &[&str]| all.iter().any(|text| mine.contains(text));
    if may_replace {
        // KDE's makes new links in the place of something, with a new owner and time. Ours moves them.
        for (_, bytes) in seen.iter_mut().flat_map(|s| s.files.values_mut()).filter(|(mode, _)| mode & 0o170_000 == 0o120_000) {
            bytes.truncate(bytes.windows(2).rposition(|w| w == b"\n[").unwrap_or(bytes.len()));
        }
    }
    // Ours says these before it does anything, KDE's when it gets there or not at all.
    let is_refused = names.len() < sources.len() && says(&["already exists", "existiert bereits", "are the same file", "sind dieselbe Datei"]) || sources.len() > 1 && says(&["does not exist", "existiert nicht", "a folder was expected", "ein Ordner erwartet", "Could not rename", "kann nicht umbenannt werden"]);
    // Which one of several problems is told
    let is_refused = is_refused || sources.len() > 1 && seen[0].code == Some(1);
    let is_same_twice = names.len() < sources.len() && may_replace;
    // What is in a folder that is moved, too, is gone when KDE's comes to it on another disk.
    let whole: Vec<_> = sources.iter().map(|s| s.strip_prefix("file://").map_or_else(|| coded(s), str::to_owned)).map(|s| s.rsplit_once("/home/").map_or(s.clone(), |(_, s)| s.to_owned())).collect();
    let is_inside = whole.iter().any(|a| whole.iter().any(|b| a.strip_prefix(&**b).is_some_and(|rest| rest.starts_with('/'))));
    // KDE's leaves out what it can't read, and says that all is well.
    let is_left_out = case.is_somebody && says(&["Could not enter folder", "lässt sich nicht öffnen", "Access denied to", "Zugriff verweigert auf"]);
    // Folders on another disk get the usual rights from KDE's, and keep their own with ours.
    let rights: BTreeSet<_> = case.files.iter().filter(|(_, w, _)| matches!(w, What::Folder)).map(|(_, _, mode)| 0o040_000 | mode).chain([0o040_755]).collect();
    let [theirs, ours] = &mut *seen;
    for (name, (mode, _)) in &mut theirs.files {
        if let Some((own, _)) = ours.files.get(name).filter(|(own, _)| is_move && *mode & !0o2000 == 0o040_755 && rights.contains(own)) {
            *mode = *own;
        }
    }
    if !is_safe {
        seen[1].complaints.push("something is lost or broken".into());
    } else if is_refused && seen[1].code == Some(1) || is_same_twice || is_left_out || is_move && is_inside {
        seen[0] = seen[1].clone();
    } else if seen.iter().all(|s| s.code == Some(1)) {
        // KDE's has begun by then, and stops somewhere.
        seen[0].files = seen[1].files.clone();
        seen.iter_mut().for_each(|s| s.said.clear());
    }
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_transfers() -> Result<()> { compare(400, 40, transfer, settle) }

/// All files with their names below a folder, and what is in them
fn below(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut all = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) { all.extend(below(&entry.path())) } else { all.push((entry.path(), fs::read(entry.path()).unwrap_or_default())) }
    }
    all
}

/// Ends the programs at any moment, and looks what is there. Ours has to keep more than KDE's does.
#[test]
#[ignore = "needs KDE's programs"]
fn interrupted() -> Result<()> {
    let stage = Stage::new()?;
    let folder = stage.folder().to_owned();
    let mut r = Random(std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1) * 31 + 7);
    let source: Vec<(String, Vec<u8>)> = (0..48u32).map(|n| (format!("{}/{n}", n % 6), n.to_le_bytes().repeat(1 + r.below(100_000) as usize))).collect();
    let old = |name: &str| format!("old {name}").into_bytes();
    for (name, to, may_replace) in [("kdemv", "disk", false), ("kdecp", "disk", false), ("kdemv", "disk", true), ("kdecp", "home/to", true), ("kdemv", "home/to", true)] {
        let mut files: Vec<(OsString, What, u32)> = source.iter().map(|(n, b)| (format!("home/big/{n}").into(), What::File(b.clone()), 0)).collect();
        files.push(("home/to".into(), What::Folder, 0));
        // Some are there already, and with them something that nobody has asked about.
        let is_there = |n: usize| may_replace && n.is_multiple_of(3);
        files.extend(source.iter().enumerate().filter(|(n, _)| is_there(*n)).map(|(_, (name, _))| (format!("{to}/big/{name}").into(), What::File(old(name)), 0)));
        files.push((format!("{to}/other/1.part").into(), What::File(b"other".into()), 0));
        let mut arguments = words(&["big", &format!("{folder}/{to}")]);
        if may_replace {
            arguments.insert(0, "--overwrite".into());
        }
        let case = Case { files, arguments, ..Case::default() };
        for program in [format!("{THEIRS}/{name}"), OURS.into()] {
            let mut time = Duration::ZERO;
            for _ in 0..3 {
                stage.set(&case)?;
                let start = Instant::now();
                ensure!(stage.command(&program, name, &case).stdin(Stdio::null()).stderr(Stdio::null()).status()?.success(), "{program} fails");
                time = time.max(start.elapsed());
            }
            let (mut done, mut lost, mut half, mut left, mut stopped) = (0, 0, 0, 0, 0);
            for _ in 0..120 {
                stage.set(&case)?;
                let mut child = stage.command(&program, name, &case).stdin(Stdio::null()).stderr(Stdio::null()).spawn()?;
                thread::sleep(time.mul_f64(r.range(0., 1.1)));
                let _ = kill_process(Pid::from_raw(child.id() as i32).context("no process")?, if r.below(2) == 0 { Signal::KILL } else { Signal::TERM });
                stopped += usize::from(!child.wait()?.success());
                // What it has started may need a moment more.
                thread::sleep(Duration::from_millis(5));
                let (from, new) = (below(&stage.world.folder.join("home/big")), below(&stage.world.folder.join(to).join("big")));
                let at = |all: &[(PathBuf, Vec<u8>)], name: &str| all.iter().find(|(p, _)| p.ends_with(format!("big/{name}"))).map(|(_, b)| b.clone());
                for (n, (name, bytes)) in source.iter().enumerate() {
                    let (here, there) = (at(&from, name), at(&new, name));
                    lost += usize::from(here.as_ref() != Some(bytes) && there.as_ref() != Some(bytes));
                    // The old one or the new one, but nothing between them
                    half += usize::from(there.as_ref().is_some_and(|t| t != bytes && !(is_there(n) && *t == old(name))) || there.is_none() && is_there(n));
                }
                let names: BTreeSet<_> = source.iter().map(|(n, _)| stage.world.folder.join(to).join("big").join(n)).collect();
                let strange: Vec<_> = new.iter().filter(|(p, _)| !names.contains(p)).collect();
                left += strange.len();
                if program == OURS {
                    // Only while one takes the place of another, and then it is whole.
                    ensure!(strange.is_empty() || may_replace && strange.len() == 1 && source.iter().any(|(_, b)| *b == strange[0].1), "{:?}", strange.iter().map(|(p, b)| (p, b.len())).collect::<Vec<_>>());
                }
                ensure!(fs::read(stage.world.folder.join(to).join("other/1.part"))? == b"other");
                done += 1;
            }
            println!("{name} to {to}, replacing: {may_replace}, {}: ended {stopped} of {done} times within {time:?}: {lost} files lost, {half} half written or gone, {left} strange names", if program == OURS { "ours" } else { "KDE's" });
            ensure!(program != OURS || lost == 0 && half == 0, "ours has lost something");
        }
    }
    Ok(())
}

fn file(name: &str, text: impl Into<Vec<u8>>) -> (OsString, What, u32) { (name.into(), What::File(text.into()), 0) }

/// Where KDE's loses something, or says that all is well
#[test]
#[ignore = "needs a system of its own"]
fn better_than_kde() -> Result<()> {
    let stage = Stage::new()?;
    let folder = stage.folder().to_owned();
    let run = |name: &str, files: &[(OsString, What, u32)], arguments: &[&str]| stage.run(OURS, name, &Case { files: files.to_vec(), arguments: words(arguments), ..Case::default() });
    let text = |seen: &Seen, name: &str| seen.files.get(Path::new(name).as_os_str()).map(|(_, b)| String::from_utf8_lossy(b).into_owned());
    let has = |seen: &Seen, all: &[(&str, &str)]| all.iter().all(|(n, t)| text(seen, n).as_deref() == Some(t));
    // Several of them to one new name: the last one would take the place of the others.
    let files = [file("home/a", "1"), file("home/b", "2"), file("home/x/a", "3")];
    let all = [("home/a", "1"), ("home/b", "2"), ("home/x/a", "3")];
    let seen = run("kdemv", &files, &["--overwrite", "a", "b", &format!("{folder}/home/new")])?;
    ensure!(seen.code == Some(1) && has(&seen, &all) && text(&seen, "home/new").is_none(), "{seen:?}", seen = seen.complaints);
    let seen = run("kdemv", &files, &["--overwrite", "a", "x/a", &format!("{folder}/disk")])?;
    ensure!(seen.code == Some(1) && has(&seen, &all) && text(&seen, "disk/a").is_none(), "{:?}", seen.complaints);
    // A link takes the place of what it leads to.
    for name in ["kdemv", "kdecp"] {
        let files = [file("home/a", "1"), ("home/l".into(), What::Link("a".into()), 0)];
        let seen = run(name, &files, &["--overwrite", "l", "a"])?;
        ensure!(seen.code == Some(1) && has(&seen, &[("home/a", "1"), ("home/l", "a")]), "{:?}", seen.complaints);
    }
    // A new name without its whole path
    let files = [file("home/a", "1"), file("home/d/b", "2")];
    for (name, before, is_move) in [("kdecp", &[] as &[&str], false), ("kdemv", &[], true), ("kioclient", &["copy"], false), ("kioclient", &["mv"], true)] {
        for (from, to, there) in [("a", "new", "home/new"), ("a", "./new.org", "home/new.org"), ("a", "d/new", "home/d/new"), ("a", "../disk/new", "disk/new"), ("d", "new one", "home/new one/b")] {
            let seen = run(name, &files, &[before, &[from, to]].concat())?;
            let (old, is) = if from == "a" { ("home/a", "1") } else { ("home/d/b", "2") };
            ensure!(seen.code == Some(0) && text(&seen, there).as_deref() == Some(is) && text(&seen, old).is_none() == is_move, "{name} {from} {to}: {:?} {:?}", seen.complaints, seen.files.keys());
        }
        let seen = run(name, &files, &[before, &["a", "no/new"]].concat())?;
        ensure!(seen.code == Some(1) && has(&seen, &[("home/a", "1")]), "{name}: {:?}", seen.complaints);
    }
    // KDE's gets the whole path, too.
    let script = Path::new("/usr/bin/kdecp");
    let usual = fs::read(script)?;
    fs::write(script, format!("#!/bin/sh\nprintf '%s\\n' \"$@\"\nexit {HANDED}\n"))?;
    let seen = run("kdecp", &files, &["--interactive", "a", "new"]);
    fs::write(script, usual)?;
    let seen = seen?;
    ensure!(seen.code == Some(HANDED) && seen.out == format!("--interactive\na\n{folder}/home/new\n").into_bytes(), "{}", String::from_utf8_lossy(&seen.out));
    // As the shell completes it
    let files = [file("home/d/a", "1"), ("home/e".into(), What::Folder, 0)];
    let seen = run("kdecp", &files, &["d/", "e/"])?;
    ensure!(seen.code == Some(0) && has(&seen, &[("home/e/d/a", "1"), ("home/d/a", "1")]), "{:?}", seen.files.keys());
    let seen = run("kdemv", &files, &["d/", "e/"])?;
    ensure!(seen.code == Some(0) && has(&seen, &[("home/e/d/a", "1")]) && text(&seen, "home/d").is_none(), "{:?}", seen.files.keys());
    // What is private doesn't become everybody's on another disk.
    let files = [("home/d".into(), What::Folder, 0o700), ("home/d/e".into(), What::Folder, 0o2750), file("home/d/e/a", "1")];
    let seen = run("kdemv", &files, &["d", &format!("{folder}/disk")])?;
    let mode = |name: &str| seen.files.get(Path::new(name).as_os_str()).map(|(mode, _)| *mode);
    ensure!(seen.code == Some(0) && has(&seen, &[("disk/d/e/a", "1")]) && mode("disk/d") == Some(0o040_700) && mode("disk/d/e") == Some(0o042_750), "{:?} {:?}", mode("disk/d"), mode("disk/d/e"));
    let seen = run("kdemv", &files, &["d/e", "d", &format!("{folder}/disk")])?;
    ensure!(seen.code == Some(0) && has(&seen, &[("disk/e/a", "1")]) && seen.files.keys().filter(|n| n.as_bytes().ends_with(b"/a")).count() == 1 && !seen.files.contains_key(Path::new("home/d").as_os_str()), "{:?} {:?}", seen.complaints, seen.files.keys());
    // As KDE's does it
    let seen = run("kdecp", &files, &["d", &format!("{folder}/disk")])?;
    ensure!(seen.code == Some(0) && seen.files.get(Path::new("disk/d").as_os_str()).map(|(mode, _)| *mode) == Some(0o040_755), "a copied folder has other rights");
    // Somebody else's file has the name that KDE's uses until it is done.
    let files = [file("home/a", "1"), file("disk/a.part", "mine")];
    let seen = run("kdecp", &files, &["a", &format!("{folder}/disk")])?;
    ensure!(seen.code == Some(0) && has(&seen, &[("disk/a", "1"), ("disk/a.part", "mine")]), "{:?}", seen.files.keys());
    // A folder that can't be read has something in it that isn't there afterwards.
    let files = vec![file("home/d/deep/a", "1"), ("home/d/deep".into(), What::Folder, 0o100), file("home/d/b", "2")];
    for name in ["kdecp", "kdemv"] {
        let seen = stage.run(OURS, name, &Case { files: files.clone(), arguments: words(&["d", &format!("{folder}/disk")]), is_somebody: true, ..Case::default() })?;
        ensure!(seen.code == Some(1) && seen.complaints[0].contains("Could not enter folder") && has(&seen, &[("home/d/b", "2"), ("home/d/deep/a", "1"), ("disk/d/b", "2")]), "{:?} {:?}", seen.complaints, seen.files.keys());
    }
    // The disk is full before everything is there: each of these needs more room than it says.
    let disk = format!("{folder}/disk");
    let size = |size: &str| Command::new("mount").args(["-o", &format!("remount,size={size}"), &disk]).status();
    let mut files: Vec<_> = (0..400).map(|n| file(&format!("home/d/{n}"), format!("{n}"))).collect();
    files.push(file("disk/d/7", "old"));
    ensure!(size("1m")?.success());
    let seen = run("kdemv", &files, &["--overwrite", "d", &disk])?;
    let (is_all, count) = ((0..400).all(|n| has(&seen, &[(&format!("home/d/{n}"), &format!("{n}"))])), (0..400).filter(|n| text(&seen, &format!("disk/d/{n}")).is_some_and(|t| t == n.to_string())).count());
    let old = text(&seen, "disk/d/7");
    ensure!(seen.code == Some(1) && seen.complaints[0].contains("not enough space") && is_all && (50..399).contains(&count) && matches!(old.as_deref(), Some("old" | "7")), "{:?} {is_all} {count} {old:?}", seen.complaints);
    ensure!(seen.files.iter().filter(|(n, _)| n.as_bytes().starts_with(b"disk/d/")).all(|(n, (_, b))| n.as_bytes().strip_prefix(b"disk/d/") == Some(b) || b == b"old"), "something is half written");
    // This one is known before.
    let files = [file("home/a", vec![b'x'; 2 << 20]), file("disk/a", "old")];
    let seen = run("kdecp", &files, &["--overwrite", "a", &disk])?;
    ensure!(seen.code == Some(1) && has(&seen, &[("disk/a", "old")]), "{:?}", seen.complaints);
    ensure!(size("64m")?.success());
    Ok(())
}

/// Lists of rights, holes, and a real disk that lets two files share the same place
#[test]
#[ignore = "needs KDE's programs"]
fn everything_comes_along() -> Result<()> {
    let stage = Stage::new()?;
    let real = PathBuf::from(format!("/work/target/copy-{}", std::process::id()));
    fs::create_dir_all(&real)?;
    let result = (|| {
        for name in ["kdecp", "kdemv"] {
            for to in [stage.world.folder.join("disk"), real.clone()] {
                let mut left = Vec::new();
                for program in [format!("{THEIRS}/{name}"), OURS.into()] {
                    fs::remove_dir_all(&real)?;
                    fs::create_dir(&real)?;
                    let case = Case { files: vec![file("home/a", "text"), file("home/b", "x")], arguments: ["a", "b", "holes"].map(OsString::from).into_iter().chain([to.clone().into()]).collect(), is_exact: true, ..Case::default() };
                    stage.set(&case)?;
                    let home = stage.world.folder.join("home");
                    ensure!(Command::new("setfacl").args(["-m", "u:1000:rwx,g:7:r"]).arg(home.join("a")).status()?.success(), "no list of rights");
                    fs::hard_link(home.join("b"), home.join("other"))?;
                    let holes = File::create(home.join("holes"))?;
                    std::os::unix::fs::FileExt::write_all_at(&holes, b"end", 20 << 20)?;
                    holes.set_len(30 << 20)?;
                    let seen = stage.call(&program, name, &case)?;
                    ensure!(seen.code == Some(0), "{program}: {:?}", seen.complaints);
                    let mut about = Vec::new();
                    for file in ["a", "b", "holes"] {
                        let path = to.join(file);
                        let list = Command::new("getfacl").args(["-cpn"]).arg(&path).output()?;
                        let meta = path.metadata()?;
                        about.push(format!("{file} {:o} {} {} {}", meta.mode(), meta.nlink(), meta.len(), String::from_utf8_lossy(&list.stdout)));
                        // KDE's has no holes in some places. That isn't something to be the same in.
                        ensure!(program != OURS || file != "holes" || meta.blocks() * 512 < 1 << 20, "{} blocks", meta.blocks());
                    }
                    left.push((about, fs::read(to.join("holes"))?.iter().rposition(|b| *b == b'd')));
                }
                ensure!(left[0] == left[1], "{name}: {left:#?}");
            }
        }
        Ok(())
    })();
    fs::remove_dir_all(&real)?;
    result
}

/// Whatever isn't clear is left to KDE's, before anything happens.
#[test]
#[ignore = "needs a system of its own"]
fn left_to_kde() -> Result<()> {
    let stage = Stage::new()?;
    let files = vec![file("home/a", "1"), file("home/d/b", "2"), ("home/l".into(), What::Link("d".into()), 0), file("home/to/d", "3"), ("home/to/a".into(), What::Folder, 0)];
    for arguments in [
        &["--interactive", "a", "to"] as &[&str], &["a", "ftp://h.org/x"], &["https://example.org/a", "to"], &["a", "trash:/"], &["nothing", "to"], &[".", "to"], &["d/..", "to"], &["l/", "to"], &["--overwrite", "d", "to"], &["--author", "a", "to"],
    ] {
        for name in ["kdecp", "kdemv"] {
            let case = Case { files: files.clone(), arguments: words(arguments), ..Case::default() };
            if let Some(seen) = stage.both(name, &case)? {
                anyhow::bail!("ours does this itself: {}", describe(&case, &seen));
            }
        }
    }
    let seen = stage.run(OURS, "kioclient", &Case { files: files.clone(), arguments: words(&["download", "a"]), ..Case::default() })?;
    ensure!(seen.code == Some(HANDED));
    // A file system that has no files without names
    let other = stage.world.folder.join("other");
    fs::create_dir(&other)?;
    ensure!(Command::new("mount").args(["-t", "devpts", "devpts"]).arg(&other).status()?.success(), "no mount");
    let result = ["kdecp", "kdemv"].iter().try_for_each(|name| {
        let seen = stage.run(OURS, name, &Case { files: files.clone(), arguments: vec!["a".into(), other.clone().into()], ..Case::default() })?;
        ensure!(seen.code == Some(HANDED), "{name}: {:?} {:?}", seen.code, seen.complaints);
        Ok(())
    });
    let _ = Command::new("umount").arg(&other).status();
    result?;
    Ok(())
}
