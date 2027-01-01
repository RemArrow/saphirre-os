// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Folders, written as Qt writes them: KDE's programs compare these texts.
use saphirre_kde::openers::tidy;
use saphirre_kde::qt;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs};

pub struct Places {
    /// The user's come first, then those of the system.
    pub data: Vec<String>,
    pub settings: Vec<String>,
    pub cache: String,
}

pub fn text(name: &OsStr) -> String { qt::text(name.as_bytes()) }

fn list(name: &str, usual: &[&str]) -> Vec<String> {
    let all = env::var_os(name).map(|v| text(&v)).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for folder in all.split(':').filter(|f| f.starts_with('/')).map(tidy) {
        if !out.contains(&folder) {
            out.push(folder);
        }
    }
    if out.is_empty() { usual.iter().map(|f| (*f).into()).collect() } else { out }
}

pub fn home() -> String { text(env::home_dir().unwrap_or_default().as_os_str()) }

impl Places {
    pub fn new(is_test: bool) -> Self {
        let own = |name: &str, usual: &str, test: &str| {
            let set = env::var_os(name).map(|v| text(&v)).filter(|v| v.starts_with('/') && !is_test);
            set.unwrap_or_else(|| format!("{}/{}", home(), if is_test { test } else { usual }))
        };
        let with = |first: String, others: Vec<String>| std::iter::once(first).chain(others).collect();
        Self {
            data: with(own("XDG_DATA_HOME", ".local/share", ".qttest/share"), list("XDG_DATA_DIRS", &["/usr/local/share", "/usr/share"])),
            settings: with(own("XDG_CONFIG_HOME", ".config", ".qttest/config"), list("XDG_CONFIG_DIRS", &["/etc/xdg"])),
            cache: own("XDG_CACHE_HOME", ".cache", ".qttest/cache"),
        }
    }
}

/// All with this name that are there
pub fn all(folders: &[String], name: &str, is_folder: bool) -> Vec<String> {
    folders.iter().map(|f| format!("{f}/{name}")).filter(|f| if is_folder { Path::new(f).is_dir() } else { Path::new(f).exists() && !Path::new(f).is_dir() }).collect()
}

/// Whether `update-mime-database` has put all kinds of files into the tables that ours reads. Without them, Qt reads the
/// descriptions themselves, and has some of its own if the usual ones are nowhere.
pub fn has_kinds(places: &Places) -> bool {
    let is_ready = |folder: &String| {
        let (table, mut start) = (format!("{folder}/mime/mime.cache"), [0; 4]);
        let is_good = Path::new(&table).is_file() && File::open(&table).is_ok_and(|mut f| f.read_exact(&mut start).is_ok()) && matches!(start, [0, 1, 0, 1 | 2]);
        is_good || entries(&format!("{folder}/mime/packages")).iter().all(|(_, _, is_folder, _)| *is_folder)
    };
    !all(&places.data, "mime/packages/freedesktop.org.xml", false).is_empty() && places.data.iter().all(is_ready)
}

/// Without links, or nothing if it isn't there
pub fn real(path: &str) -> Option<String> { fs::canonicalize(path).ok().map(|p| text(p.as_os_str())) }

/// When it was changed, in thousandths of a second. Nothing if it isn't there.
pub fn stamp(path: &str) -> Option<i64> { fs::metadata(path).ok().map(|m| m.mtime() * 1000 + m.mtime_nsec() / 1_000_000) }

/// The newest change in a folder and those inside it, but only of the folder itself if it has programs: KDE's looks at each
/// of these for itself.
pub fn newest(folder: &str) -> i64 {
    let mut newest = stamp(folder).unwrap_or_default().max(0);
    if !folder.contains("/applications") {
        let mut open = vec![folder.to_owned()];
        while let Some(folder) = open.pop() {
            // For Qt, a folder without a name is the one that somebody is in.
            for (path, _, is_folder, is_link) in entries(if folder.is_empty() { "." } else { &folder }) {
                if is_folder && !is_link {
                    newest = newest.max(stamp(&path).unwrap_or_default());
                    open.push(path);
                }
            }
        }
    }
    newest
}

/// What is in a folder, in the order of the disk: the path, the name, whether it is a folder, and whether it is a link.
/// Without hidden ones, and without what is neither a file nor a folder.
pub fn entries(folder: &str) -> Vec<(String, String, bool, bool)> {
    let one = |e: fs::DirEntry| {
        let name = text(&e.file_name());
        let kind = e.file_type().ok()?;
        let about = if kind.is_symlink() { fs::metadata(e.path()).ok()?.file_type() } else { kind };
        let path = if folder.ends_with('/') { format!("{folder}{name}") } else { format!("{folder}/{name}") };
        (!name.starts_with('.') && (about.is_dir() || about.is_file())).then_some((path, name, about.is_dir(), kind.is_symlink()))
    };
    fs::read_dir(folder).into_iter().flatten().flatten().filter_map(one).collect()
}

/// When a file was changed, in seconds, or nothing if nobody can read it. Some systems have files without a time. These are
/// new each time.
pub fn time(file: &str) -> u32 {
    let path = Path::new(file);
    let Some(about) = fs::metadata(path).ok().filter(fs::Metadata::is_file).filter(|_| rustix::fs::access(path, rustix::fs::Access::READ_OK).is_ok()) else { return 0 };
    let now = || SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |t| t.as_secs());
    if about.mtime() == 0 { now() as u32 } else { about.mtime() as u32 }
}
