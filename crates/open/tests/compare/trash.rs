// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `ktrash6` with a made-up trash full of odd names, and with things that look as if they led out of it.
use super::{Case, HANDED, OURS, Seen, Stage, What, compare, words};
use anyhow::{Result, ensure};
use saphirre_kde::testing::Random;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::path::Path;
use std::process::Command;
use std::sync::{PoisonError, RwLock};

pub const NAMES: [&str; 13] = ["a", "[x]{y}^|<>;=+@!*,:~", "b.txt", "sp ace", "per%20cent%", "li\nne", "\u{fc}\u{1f43e}", "q'\"`$\\", "a.trashinfo", ".hidden", "...", "h#a?s&h", "-x"];

fn coded(text: &str) -> String { text.bytes().map(|c| if c.is_ascii_alphanumeric() || b"-._~/".contains(&c) { char::from(c).to_string() } else { format!("%{c:02X}") }).collect() }

fn make(r: &mut Random, folder: &str) -> (&'static str, Case) {
    let mut case = Case::default();
    let mut add = |name: String, what: What, mode: u32| {
        if case.files.iter().all(|(n, ..)| *n != *name) {
            case.files.push((name.into(), what, mode));
        }
    };
    let file = |text: &str| What::File(text.into());
    add("home/keep/file".into(), file("precious"), 0);
    if r.below(6) == 0 {
        // Almost nothing
        for what in ["sizes", "link", "folders", "settings"] {
            match what {
                _ if r.below(2) == 0 => {}
                "sizes" => add("data/Trash/directorysizes".into(), file("7 1700000000000 other\n"), 0o600),
                "link" => add("data/Trash/files/-x".into(), What::Link(format!("{folder}/home/keep")), 0),
                "folders" => ["files", "info"].iter().for_each(|f| add(format!("data/Trash/{f}"), What::Folder, 0)),
                _ => add("config/trashrc".into(), file("[Status]\nEmpty=true\n"), 0o600),
            }
        }
        case.is_somebody = r.below(2) == 0;
        case.arguments = words(&["--empty"]);
        return ("ktrash6", case);
    }
    let mut sizes = String::new();
    let mut names = Vec::new();
    let mut used = HashSet::new();
    for _ in 0..r.below(5) {
        let name = r.one(&NAMES);
        if !used.insert(name) {
            continue;
        }
        let place = format!("data/Trash/files/{name}");
        match r.below(8) {
            0..3 => add(place, file("thrown away"), r.one(&[0, 0o400, 0o755])),
            3 => add(place, What::Link(format!("{folder}/home/keep")), 0),
            4 => add(place, What::Link("/gone".into()), 0),
            5 | 6 => {
                add(format!("{place}/in/side"), file("x"), 0);
                add(format!("{place}/link"), What::Link(format!("{folder}/home/keep")), 0);
                add(format!("{place}/in"), What::Folder, r.one(&[0, 0o500, 0o755]));
                sizes += &format!("{} 1700000000000 {}\n", r.below(9999), coded(name));
            }
            _ => {}
        }
        let origin = r.one(&[format!("{folder}/home/{name}"), format!("{folder}/home/{name}"), format!("{folder}/home/gone/{name}"), format!("{folder}/home/keep"), format!("{folder}/home/link")]);
        let note = match r.below(12) {
            0 => continue,
            1 => "[Trash Info]\nDeletionDate=2026-01-02T03:04:05\n".into(),
            2 => "nothing\n".into(),
            3 => format!("[Trash Info]\nPath={}\n", origin.replace(|c: char| "%\n\\".contains(c) || !c.is_ascii(), "")),
            _ => format!("[Trash Info]\nPath={}\nDeletionDate=2026-01-02T03:04:05\n", coded(&origin)),
        };
        add(format!("data/Trash/info/{name}.trashinfo"), What::File(note.into()), 0o600);
        names.push(name);
    }
    if r.below(3) == 0 {
        add("data/Trash/info/strange".into(), file("x"), 0);
    }
    if r.below(2) == 0 {
        add("data/Trash/directorysizes".into(), What::File((sizes + "7 1700000000000 other\n").into()), 0o600);
    }
    if r.below(3) == 0 {
        add("config/trashrc".into(), file(r.one(&["[Status]\nEmpty=false\n", "[Status]\nEmpty=true\n", "[Other]\nx=y\n"])), 0o600);
    }
    if r.below(9) == 0 {
        case.files.clear();
    }
    case.is_somebody = r.below(2) == 0;
    case.arguments = if r.below(2) == 0 || names.is_empty() {
        words(&["--empty"])
    } else {
        let name = coded(r.one(&names));
        words(&["--restore", &format!("{}{name}", r.one(&["trash:/0-", "trash:/0-", "trash:/0-", "system:/trash/0-", "trash:/1-", "trash:/"]))])
    };
    ("ktrash6", case)
}

/// Whether something was really wrong or not, KDE's says the same about it.
fn settle(_: &Case, seen: &mut [Seen; 2]) {
    for s in seen {
        // KDE's changes the rights of what it removes next, and says so.
        s.said.retain(|l| !(l.contains("KDirNotify.FilesChanged") && l.contains("file://")));
    }
}

/// While one test puts a disk with a trash into the system, the others would empty that as well.
static DISKS: RwLock<()> = RwLock::new(());

#[test]
#[ignore = "needs KDE's programs"]
fn same_trash() -> Result<()> {
    let _disks = DISKS.read().unwrap_or_else(PoisonError::into_inner);
    compare(300, 50, make, settle)
}

fn one(name: &[u8], what: What) -> (OsString, What, u32) { (OsString::from_vec(name.into()), what, 0) }

/// Where KDE's goes wrong
#[test]
#[ignore = "needs a system of its own"]
fn better_than_kde() -> Result<()> {
    let _disks = DISKS.read().unwrap_or_else(PoisonError::into_inner);
    let stage = Stage::new()?;
    let folder = stage.folder().to_owned();
    let note = |to: &str| What::File(format!("[Trash Info]\nPath={to}\n").into());
    let text = || What::File(b"x".into());
    let has = |seen: &Seen, name: &str| seen.files.contains_key(Path::new(name).as_os_str());
    // These names stand for the folder with everything, and for the whole trash.
    for name in ["", ".", ".."] {
        let files = vec![one(format!("data/Trash/info/{name}.trashinfo").as_bytes(), note("/a")), one(b"data/Trash/files/orphan/file", text())];
        let seen = stage.run(OURS, "ktrash6", &Case { files: files.clone(), arguments: words(&["--empty"]), ..Case::default() })?;
        ensure!(seen.code == Some(0) && has(&seen, "data/Trash/files/orphan/file") && !has(&seen, &format!("data/Trash/info/{name}.trashinfo")), "{name:?}: {:?}", seen.files.keys());
        let to = note(&format!("{folder}/home/new"));
        let files = vec![one(format!("data/Trash/info/{name}.trashinfo").as_bytes(), to), files[1].clone()];
        let seen = stage.run(OURS, "ktrash6", &Case { files, arguments: words(&["--restore", &format!("trash:/0-{name}")]), ..Case::default() })?;
        ensure!(seen.code == Some(1) && has(&seen, "data/Trash/files/orphan/file") && !has(&seen, "home/new"), "{name:?}: {:?}", seen.files.keys());
    }
    // A name that isn't text goes and comes back as it was.
    let files = vec![one(b"data/Trash/info/\xff\xfe.trashinfo", note(&format!("{folder}/home/%FF%FE"))), one(b"data/Trash/files/\xff\xfe", text())];
    let seen = stage.run(OURS, "ktrash6", &Case { files: files.clone(), arguments: words(&["--restore", "trash:/0-%FF%FE"]), ..Case::default() })?;
    ensure!(seen.code == Some(0) && seen.files.contains_key(&OsString::from_vec(b"home/\xff\xfe".into())), "{:?} {:?}", seen.code, seen.files.keys());
    let seen = stage.run(OURS, "ktrash6", &Case { files, arguments: words(&["--empty"]), ..Case::default() })?;
    ensure!(seen.files.keys().all(|n| !n.to_string_lossy().contains('\u{fffd}')), "{:?}", seen.files.keys());
    // A note that says it plainly, which nobody should write
    let files = vec![one(b"data/Trash/info/a.trashinfo", note(&format!("{folder}/home/\u{fc}\u{1f43e}"))), one(b"data/Trash/files/a", text())];
    let seen = stage.run(OURS, "ktrash6", &Case { files, arguments: words(&["--restore", "trash:/0-a"]), ..Case::default() })?;
    ensure!(seen.code == Some(0) && has(&seen, "home/\u{fc}\u{1f43e}"), "{:?} {:?}", seen.code, seen.files.keys());
    // Nothing takes the place of a link that leads nowhere.
    let files = vec![one(b"data/Trash/info/a.trashinfo", note(&format!("{folder}/home/link"))), one(b"data/Trash/files/a", text()), one(b"home/link", What::Link("/gone".into()))];
    let seen = stage.run(OURS, "ktrash6", &Case { files, arguments: words(&["--restore", "trash:/0-a"]), ..Case::default() })?;
    ensure!(seen.code == Some(1) && has(&seen, "data/Trash/files/a") && has(&seen, "data/Trash/info/a.trashinfo") && seen.complaints.concat().contains("already exists"), "{:?} {:?}", seen.code, seen.complaints);
    // KDE's says that all is well, and the trash looks empty.
    for (part, mode) in [("info", 0o300), ("files", 0o300), ("info", 0o500), ("files", 0o500)] {
        let files = vec![one(b"data/Trash/info/a.trashinfo", note("/a")), one(b"data/Trash/files/b", text()), (format!("data/Trash/{part}").into(), What::Folder, mode)];
        let seen = stage.run(OURS, "ktrash6", &Case { files, arguments: words(&["--empty"]), is_somebody: true, ..Case::default() })?;
        let is_empty = seen.files.get(Path::new("config/trashrc").as_os_str()).is_some_and(|(_, text)| text.windows(10).any(|w| w == b"Empty=true"));
        let left = if part == "info" { "data/Trash/info/a.trashinfo" } else { "data/Trash/files/b" };
        ensure!(seen.code == Some(1) && seen.complaints.concat().contains(&format!("/data/Trash/{part}")) && has(&seen, left) && is_empty == (part == "files"), "{part} {mode:o}: {:?} {:?} {is_empty}", seen.code, seen.complaints);
    }
    // If a part of the trash is a link, KDE's program has to know what that means.
    for part in ["data/Trash", "data/Trash/files", "data/Trash/info"] {
        let files = vec![one(b"home/keep/file", text()), one(part.as_bytes(), What::Link(format!("{folder}/home/keep")))];
        let seen = stage.run(OURS, "ktrash6", &Case { files, arguments: words(&["--empty"]), ..Case::default() })?;
        ensure!(seen.code == Some(HANDED) && has(&seen, "home/keep/file"), "{part}: {:?}", seen.code);
    }
    Ok(())
}

/// Something that belongs to somebody else stays, and so does what is known about it.
#[test]
#[ignore = "needs KDE's programs"]
fn not_mine() -> Result<()> {
    let _disks = DISKS.read().unwrap_or_else(PoisonError::into_inner);
    let stage = Stage::new()?;
    let note = What::File(b"[Trash Info]\nPath=/a\n".into());
    let mut files = vec![one(b"data/Trash/info/a.trashinfo", note.clone()), one(b"data/Trash/files/a/deep/file", What::File(b"x".into())), one(b"data/Trash/info/b.trashinfo", note), one(b"data/Trash/files/b", What::File(b"x".into()))];
    files.push((OsString::from("data/Trash/files/a/deep"), What::Folder, 0o100_755));
    let case = Case { files, arguments: words(&["--empty"]), is_somebody: true, ..Case::default() };
    let mut seen = stage.both("ktrash6", &case)?.expect("ours does this");
    settle(&case, &mut seen);
    // KDE's says only the last part of the name.
    ensure!(seen[1].complaints == [format!("\"Could not delete file {}/data/Trash/files/a/deep/file.\"", stage.folder())] && seen[0].complaints == ["\"Could not delete file file.\""]);
    seen[1].complaints = seen[0].complaints.clone();
    ensure!(seen[0].code == Some(1) && seen[0] == seen[1], "{}", super::describe(&case, &seen));
    Ok(())
}

/// The trash of another disk, for which a folder of the real disk is mounted in here
#[test]
#[ignore = "needs KDE's programs"]
fn other_disks() -> Result<()> {
    let _disks = DISKS.write().unwrap_or_else(PoisonError::into_inner);
    let stage = Stage::new()?;
    let disk = format!("/work/target/disk-{}", std::process::id());
    for place in ["/mnt", "/media"] {
        fs::create_dir_all(place)?;
    }
    fs::create_dir_all(&disk)?;
    ensure!(Command::new("mount").args(["--bind", &disk, "/mnt"]).status()?.success(), "no mount");
    let result = (|| {
        for (trash, mode, is_used) in [(".Trash-0", "700", true), (".Trash/0", "1777", true), (".Trash/0", "777", false)] {
            let mut left = Vec::new();
            for program in [format!("{}/ktrash6", super::THEIRS), OURS.into()] {
                let _ = fs::remove_dir_all("/mnt/.Trash");
                let _ = fs::remove_dir_all("/mnt/.Trash-0");
                for part in ["info", "files/a/b", "files/orphan"] {
                    fs::create_dir_all(format!("/mnt/{trash}/{part}"))?;
                }
                fs::write(format!("/mnt/{trash}/info/a.trashinfo"), "[Trash Info]\nPath=x/a\n")?;
                fs::write(format!("/mnt/{trash}/files/lost"), "x")?;
                fs::write("/mnt/keep", "x")?;
                ensure!(Command::new("chmod").args([mode, &format!("/mnt/{}", trash.split('/').next().unwrap_or_default())]).status()?.success());
                let seen = stage.run(&program, "ktrash6", &Case { arguments: words(&["--empty"]), ..Case::default() })?;
                ensure!(seen.code == Some(0), "{program}: {:?} {:?}", seen.code, seen.complaints);
                let list = Command::new("find").args(["/mnt", "-printf", "%P %m\n"]).output()?;
                let mut lines: Vec<_> = String::from_utf8_lossy(&list.stdout).lines().map(str::to_owned).collect();
                lines.sort();
                ensure!(is_used != lines.iter().any(|l| l.contains("a.trashinfo")), "{program} {trash} {mode}: {lines:?}");
                left.push((lines, seen.said, seen.files));
            }
            ensure!(left[0] == left[1], "{trash} {mode}: {left:#?}");
        }
        Ok(())
    })();
    let _ = Command::new("umount").arg("/mnt").status();
    fs::remove_dir_all(&disk)?;
    result
}
