// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Random things that people and programs do with files
use saphirre_kde::testing::Random;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

fn all_in(folder: &Path, folders: &mut Vec<String>, files: &mut Vec<String>) {
    folders.push(folder.to_string_lossy().into_owned());
    for entry in fs::read_dir(folder).unwrap().flatten() {
        if entry.file_type().unwrap().is_dir() { all_in(&entry.path(), folders, files) } else { files.push(entry.path().to_string_lossy().into_owned()) }
    }
}

/// Does something with a file or a folder, wherever it is.
pub fn happen(root: &Path, random: &mut Random) -> String {
    const NAMES: [&str; 14] = ["Letter to Sam.txt", "letter.md", "photo 1.png", "a.odt", "b", "music.mp3", "Größe.txt", "x.tmp", "node_modules", ".hidden", "deep", "sub folder", "archive.tar.gz", "ß"];
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    for part in ["home", "outside"] {
        fs::create_dir_all(root.join(part)).unwrap();
        all_in(&root.join(part), &mut folders, &mut files);
    }
    let all = |list: &[String]| list.iter().filter(|p| !["/home", "/outside", "/home/without"].iter().any(|e| p.ends_with(e))).cloned().collect::<Vec<_>>();
    let new = |random: &mut Random| format!("{}/{}", random.one(&folders), random.one(&NAMES));
    let some = |random: &mut Random, list: &[String]| Some(all(list)).filter(|l| !l.is_empty()).map(|l| random.one(&l));
    match random.below(12) {
        0 | 1 => {
            let path = new(random);
            _ = fs::create_dir_all(&path);
            format!("mkdir {path}")
        }
        2..=4 => {
            let path = new(random);
            _ = fs::write(&path, random.one(&["", "x", "xx"]));
            format!("write {path}")
        }
        5 => some(random, &files).map(|path| {
            _ = OpenOptions::new().append(true).open(&path).and_then(|mut f| f.write_all(b" and this is more of what somebody writes. "));
            format!("append {path}")
        }).unwrap_or_default(),
        6 => some(random, &files).map(|path| {
            _ = rustix::fs::setxattr(&*path, "user.xdg.tags", random.one(&["one", "two,three words", ""]).as_bytes(), rustix::fs::XattrFlags::empty());
            _ = rustix::fs::setxattr(&*path, "user.xdg.comment", random.one(&["nice", "a, b"]).as_bytes(), rustix::fs::XattrFlags::empty());
            format!("tag {path}")
        }).unwrap_or_default(),
        7 => some(random, &files).map(|path| {
            _ = fs::remove_file(&path);
            format!("rm {path}")
        }).unwrap_or_default(),
        8 => some(random, &folders).map(|path| {
            _ = fs::remove_dir_all(&path);
            format!("rm -r {path}")
        }).unwrap_or_default(),
        n => {
            let from = if n == 9 { some(random, &folders) } else { some(random, &files) };
            let to = if random.below(3) == 0 { some(random, &files).unwrap_or_else(|| new(random)) } else { new(random) };
            from.map(|from| {
                _ = fs::rename(&from, &to);
                format!("mv {from} {to}")
            }).unwrap_or_default()
        }
    }
}
