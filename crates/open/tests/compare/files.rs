// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `kioclient` does with files, in made-up folders with odd names, links, pipes, and things that may not be touched.
use super::trash::NAMES;
use super::{Case, HANDED, OURS, Seen, Stage, What, compare, describe, words};
use anyhow::{Result, ensure};
use saphirre_kde::testing::Random;
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

pub const LANGUAGES: [&str; 3] = ["C.UTF-8", "C.UTF-8", "de_DE.UTF-8"];

pub fn coded(text: &str) -> String { text.bytes().map(|c| if c.is_ascii_alphanumeric() || b"-._~/!$&'()*+,;=:@".contains(&c) { char::from(c).to_string() } else { format!("%{c:02X}") }).collect() }

/// A few files and folders below `home`, some of them in others
pub fn tree(r: &mut Random, folder: &str, modes: &[u32]) -> Vec<(OsString, What, u32)> {
    let mut files: Vec<(OsString, What, u32)> = vec![("home/keep/file".into(), What::File(b"precious".into()), 0)];
    let mut folders = vec!["home".to_owned()];
    for _ in 0..r.below(8) {
        let place = format!("{}/{}", r.one(&folders), r.one(&NAMES));
        if files.iter().any(|(n, ..)| *n == *place) {
            continue;
        }
        let what = match r.below(10) {
            0..4 => {
                folders.push(place.clone());
                What::Folder
            }
            4 | 5 => What::Link(r.one(&[format!("{folder}/home/keep"), format!("{folder}/home/keep/file"), "..".into(), "gone".into(), "/dev/null".into()])),
            6 => What::Pipe,
            _ => What::File(r.one(&[&b"text\n"[..], b"", b"\0\xff\n", b"%PDF-1.4\n"]).into()),
        };
        files.push((place.into(), what, r.one(modes)));
    }
    files
}

/// One of the files as somebody could type it
fn typed(r: &mut Random, files: &[(OsString, What, u32)], folder: &str) -> OsString {
    let name = r.one(files).0.to_string_lossy().into_owned();
    let below = name.strip_prefix("home/").unwrap_or(&name);
    match r.below(16) {
        0..5 => below.into(),
        5..10 => format!("{folder}/{name}").into(),
        10 => format!("file://{}", coded(&format!("{folder}/{name}"))).into(),
        11 => format!("{folder}/{name}/").into(),
        12 => format!("./{below}").into(),
        13 => format!("keep/../{below}").into(),
        14 => format!("{folder}/{name}x").into(),
        _ => r.one(&[".", "..", "/", "keep", "nothing", "", " ", "/dev/null", "/proc/version", "file:///nothing", "keep/file/x"]).into(),
    }
}

/// Forbids everything. Without any number it would be the usual mode.
pub const NOTHING: u32 = 0o200_000;
/// Modes that forbid something, and many that don't
const MODES: [u32; 11] = [0, 0, 0, 0, NOTHING, 0o500, 0o400, 0o300, 0o7755, 0o100_000, 0o100_755];

fn look(r: &mut Random, folder: &str) -> (&'static str, Case) {
    let mut files = tree(r, folder, &MODES);
    let mut arguments = vec![r.one(&["cat", "ls", "list", "stat", "stat", "stat"]).into(), "--".into(), typed(r, &files, folder)];
    match r.below(12) {
        0 => {
            // Names come in pieces of 201, and these are three more with `file`, `.` and `..`.
            let count = match r.below(3) {
                0 => r.below(500),
                1 => 196 + r.below(5),
                _ => 397 + r.below(5),
            };
            files.extend((0..count).map(|n| (format!("home/keep/{n}").into(), What::File(Vec::new()), 0)));
            arguments = words(&["ls", "--", "keep"]);
        }
        1 => {
            files.push(("home/big".into(), What::File((0..200_000u32).flat_map(u32::to_le_bytes).collect()), 0));
            arguments = words(&["cat", "--", "big"]);
        }
        _ => {}
    }
    let variables = [("LANG", r.one(&LANGUAGES)), ("TZ", r.one(&["UTC", "Europe/Berlin", "America/St_Johns"]))].map(|(n, v)| (n.to_owned(), v.into())).into();
    ("kioclient", Case { files, arguments, variables, is_somebody: r.below(2) == 0, only_looks: true, ..Case::default() })
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_looks() -> Result<()> { compare(400, 65, look, |_, _: &mut [Seen; 2]| {}) }

fn change(r: &mut Random, folder: &str) -> (&'static str, Case) {
    let files = tree(r, folder, &MODES);
    // Nothing of the real computer, and nothing that others use
    let typed = |r: &mut Random| loop {
        let name = typed(r, &files, folder);
        if !["/dev", "file:///nothing"].iter().any(|n| name.to_string_lossy().starts_with(n)) {
            return name;
        }
    };
    let mut arguments: Vec<OsString> = Vec::new();
    if r.below(4) == 0 {
        arguments.extend([r.one(&["mkdir", "mkdir", "--overwrite"]).into(), typed(r)]);
        if arguments[0] == "--overwrite" {
            arguments.insert(1, "mkdir".into());
        }
    } else {
        arguments.push(r.one(&["rm", "remove"]).into());
        arguments.extend((0..r.one(&[1, 1, 2, 3])).map(|_| typed(r)));
    }
    arguments.insert(1, "--noninteractive".into());
    let variables = vec![("LANG".into(), r.one(&LANGUAGES).into())];
    ("kioclient", Case { files, arguments, variables, is_somebody: r.below(3) > 0, ..Case::default() })
}

/// What a message says about, if it is one of these. The last part of a path is enough for KDE's, here and there.
fn settle_change(case: &Case, seen: &mut [Seen; 2]) {
    if case.arguments.iter().any(|a| a == "mkdir") {
        // Nobody can use KDE's new folder.
        let new: Vec<_> = seen[1].files.keys().filter(|n| !case.files.iter().any(|(f, ..)| Path::new(f).starts_with(n))).cloned().collect();
        for name in new.iter().filter(|n| n.as_encoded_bytes().starts_with(b"home/")) {
            let modes = [0, 1].map(|n| seen[n].files.get(name).map_or(0, |(m, _)| *m));
            // A folder may hand its group on to those in it.
            let of_group = modes[1] & 0o2000;
            if matches!(modes.map(|m| m ^ of_group), [0o40001 | 0o40005, 0o40755]) {
                seen[0].files.insert(name.clone(), (modes[1], Vec::new()));
                // Nor can KDE's itself, unless it runs as the administrator. Then it says that there is no folder.
                if seen[0].code == Some(1) {
                    (seen[0].code, seen[0].complaints) = (seen[1].code, seen[1].complaints.clone());
                }
            }
        }
        // With a slash at the end KDE's names the new folder and not the one that it is in.
        if case.arguments.last().is_some_and(|a| a.as_encoded_bytes().ends_with(b"/")) && seen[0].said.len() == seen[1].said.len() {
            seen[0].said = seen[1].said.clone();
        }
    } else if seen.iter().all(|s| s.code == Some(1)) && seen[0].complaints != seen[1].complaints {
        // KDE's says only the last part of the name if it is about something in a folder.
        let mine = seen[1].complaints.join("\n");
        let short = mine.split_once('/').and_then(|(before, path)| Some(format!("{before}{}", path.rsplit_once('/')?.1)));
        if short.is_some_and(|s| s == seen[0].complaints.join("\n")) {
            seen[0].complaints = seen[1].complaints.clone();
        }
    }
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_changes() -> Result<()> { compare(400, 65, change, settle_change) }

fn file(name: &str, text: &str) -> (OsString, What, u32) { (name.into(), What::File(text.into()), 0) }

/// One thing that goes wrong
#[test]
#[ignore = "needs KDE's programs"]
fn same_problems() -> Result<()> {
    let stage = Stage::new()?;
    let mut bad = 0;
    let folder = |name: &str, mode: u32| (OsString::from(name), What::Folder, mode);
    for (files, arguments) in [
        (vec![file("home/a", "x"), file("home/d/b", "x"), folder("home/d", 0o500), folder("home/e", 0)], &["rm", "a", "d", "e"] as &[&str]),
        (vec![file("home/d/b", "x"), folder("home/d", 0o100)], &["rm", "d"]),
        (vec![folder("home/d", NOTHING)], &["rm", "d"]),
        (vec![folder("home/d/e", 0), folder("home/d", 0o500), file("home/f", "x")], &["rm", "f", "d"]),
        (vec![file("home/a", "x"), folder("home/b", 0)], &["rm", "a", "a", "b"]),
        (vec![folder("home/b", 0)], &["rm", "b", "b"]),
        (vec![file("home/a/b", "x"), file("home/a/c", "x")], &["rm", "a/b", "a"]),
        (vec![folder("home/d", 0o500)], &["rm", "d", "/etc/passwd"]),
        (vec![folder("home/d", 0o500)], &["mkdir", "file:///etc/new"]),
    ] {
        let case = Case { files, arguments: words(arguments), is_somebody: true, ..Case::default() };
        let Some(mut seen) = stage.both("kioclient", &case)? else { anyhow::bail!("ours has left it to KDE's: {arguments:?}") };
        settle_change(&case, &mut seen);
        if seen[0] != seen[1] {
            bad += 1;
            println!("{}", describe(&case, &seen));
        }
    }
    ensure!(bad == 0, "{bad} differ");
    Ok(())
}

/// Where KDE's goes wrong, or where it would do something that nobody can want
#[test]
#[ignore = "needs a system of its own"]
fn better_than_kde() -> Result<()> {
    let stage = Stage::new()?;
    let name = |bytes: &[u8]| OsString::from_vec([b"home/d/", bytes].concat());
    let files = vec![(name(b"\xff\xfe"), What::File(b"x".into()), 0), (name(b"\xffd/\xfe"), What::Folder, 0), (name(b"\xffl"), What::Link("/gone".into()), 0), file("home/keep", "x")];
    let seen = stage.run(OURS, "kioclient", &Case { files, arguments: words(&["rm", "d"]), ..Case::default() })?;
    let left: Vec<_> = seen.files.keys().filter(|n| n.as_encoded_bytes().starts_with(b"home/")).collect();
    ensure!(seen.code == Some(0) && left == ["home/keep"], "{:?} {left:?}", seen.code);
    // Whoever writes into a full disk has to know.
    stage.set(&Case { files: vec![file("home/a", "x")], ..Case::default() })?;
    let end = |arguments: &[&str], out: Stdio| -> Result<_> { Ok(Command::new(OURS).arg0("kioclient").args(arguments).current_dir(stage.world.folder.join("home")).stdout(out).stderr(Stdio::null()).status()?.code()) };
    ensure!(end(&["cat", "a"], fs::File::create("/dev/full")?.into())? == Some(1));
    let (reader, writer) = std::io::pipe()?;
    drop(reader);
    for command in ["cat", "ls", "stat"] {
        ensure!(end(&[command, if command == "ls" { "." } else { "a" }], writer.try_clone()?.into())? == Some(141), "{command}");
    }
    Ok(())
}

#[test]
#[ignore = "needs a system of its own"]
fn left_to_kde() -> Result<()> {
    let stage = Stage::new()?;
    let files = vec![file("home/a", "x"), file("home/other/deep/b", "x"), ("home/link".into(), What::Link("other/deep".into()), 0), file("config/kdeglobals", "[KDE URL Restrictions]\nrule_1=list,,,,file,,,false\n")];
    let all: [&[&str]; 22] = [
        &["ls", "a"],
        &["ls", "trash:/"],
        &["ls", "nofile"],
        &["cat", "https://example.org/a"],
        &["cat", "sftp://h/a"],
        &["cat", "a", "--interactive"],
        &["stat", "file://h/a"],
        &["stat", "file:a"],
        &["stat", "a "],
        &["mkdir", "new"],
        &["mkdir", "link/../new"],
        &["mkdir", "file:///a/../b"],
        &["rm", "a", "nofile"],
        &["rm", "a", "http://h/a"],
        &["rm", "link/../a"],
        &["rm", "link/."],
        &["rm", "."],
        &["rm", "other/.."],
        &["rm", "/"],
        &["rm", ""],
        &["openProperties", "a"],
        &["appmenu"],
    ];
    for (n, arguments) in all.into_iter().enumerate() {
        // Only the first one is forbidden.
        let files = if n == 0 { files.clone() } else { files[..3].to_vec() };
        let case = Case { files, arguments: words(arguments), ..Case::default() };
        let seen = stage.run(OURS, "kioclient", &case)?;
        ensure!(seen.code == Some(HANDED) && seen.files == stage.untouched(&case)?, "{arguments:?} {:?} {:?}", seen.code, seen.complaints);
    }
    stage.set(&Case { files, ..Case::default() })?;
    let a = stage.world.folder.join("home/a");
    ensure!(Command::new("setfacl").args(["-m", "u:1000:r"]).arg(&a).status()?.success());
    ensure!(Command::new(OURS).arg0("kioclient").arg("stat").arg(a).env("XDG_CONFIG_HOME", "/nothing").status()?.code() == Some(HANDED));
    Ok(())
}
