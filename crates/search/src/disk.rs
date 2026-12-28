// SPDX-FileCopyrightText: 2013-2016 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a look from outside says about files, and the way through all folders. Nobody opens a file here.
use crate::folders::Folders;
use crate::index::{File, Id, Times, Words};
use crate::words::words;
use anyhow::Result;
use rustix::fs::{Access, AtFlags, Dir, FileType, Mode, OFlags, Stat, access, fstat, getxattr, lstat, open, statat, statvfs};
use rustix::io::Errno;
use saphirre_kde::mime::Types;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

pub const FOLDER: &str = "inode/directory";
const EMPTY: &str = "application/x-zerosize";

/// The numbers that KDE gives to kinds of files
const ARCHIVE: u8 = 1;
const AUDIO: u8 = 2;
const VIDEO: u8 = 3;
const IMAGE: u8 = 4;
const DOCUMENT: u8 = 5;
const SPREADSHEET: u8 = 6;
const PRESENTATION: u8 = 7;
const TEXT: u8 = 8;
const FOLDERS: u8 = 9;

fn kinds(kind: &str) -> Vec<u8> {
    let mut all: Vec<u8> = [("audio/", AUDIO), ("video/", VIDEO), ("image/", IMAGE), ("text/", TEXT)].iter().filter(|(start, _)| kind.starts_with(start)).map(|k| k.1).collect();
    if kind.contains("document") {
        all.push(DOCUMENT);
    }
    if kind.contains("powerpoint") {
        all.extend([PRESENTATION, DOCUMENT]);
    }
    if kind.contains("excel") {
        all.extend([SPREADSHEET, DOCUMENT]);
    }
    if kind.starts_with("application/x-") && kind.ends_with("-compressed-tar") {
        all.push(ARCHIVE);
    }
    all.extend_from_slice(match kind {
        "text/plain" | "text/markdown" | "image/vnd.djvu+multipage" => &[DOCUMENT],
        _ => match kind.strip_prefix("application/").unwrap_or_default() {
            "msword" | "x-scribus" | "pdf" | "postscript" | "x-dvi" | "rtf" | "x-lyx" | "epub+zip" | "vnd.amazon.mobi8-ebook" | "x-mobipocket-ebook" => &[DOCUMENT],
            "vnd.comicbook-rar" | "vnd.comicbook+zip" | "x-cb7" | "x-cbt" | "wps-office.doc" | "wps-office.wps" | "wps-office.docx" => &[DOCUMENT],
            "wps-office.xls" | "wps-office.xlsx" => &[DOCUMENT, SPREADSHEET],
            "wps-office.pot" | "wps-office.pptx" => &[DOCUMENT, PRESENTATION],
            "vnd.openxmlformats-officedocument.presentationml.presentation" | "vnd.openxmlformats-officedocument.presentationml.slideshow" => &[PRESENTATION],
            "vnd.openxmlformats-officedocument.presentationml.template" | "vnd.oasis.opendocument.presentation" => &[PRESENTATION],
            "vnd.openxmlformats-officedocument.spreadsheetml.sheet" | "vnd.oasis.opendocument.spreadsheet" => &[SPREADSHEET],
            "gzip" | "x-tar" | "x-tarz" | "x-arc" | "x-archive" | "x-bzip" | "x-cpio" | "x-lha" | "x-lhz" | "x-lrzip" | "x-lz4" | "x-lzip" | "x-lzma" | "x-lzop" => &[ARCHIVE],
            "x-7z-compressed" | "x-ace" | "x-astrotite-afa" | "x-alz" | "vnd.android.package-archive" | "x-arj" | "vnd.ms-cab-compressed" | "x-cfs-compressed" => &[ARCHIVE],
            "x-dar" | "x-lzh" | "x-lzx" | "vnd.rar" | "x-stuffit" | "x-stuffitx" | "x-tzo" | "x-ustar" | "x-xar" | "x-xz" | "x-zoo" | "zip" | "zlib" | "zstd" => &[ARCHIVE],
            _ => &[],
        },
    });
    all
}

/// One of the properties that Dolphin and others give to files
fn property(path: &str, name: &str) -> Option<String> {
    // Most files have none of them.
    let mut value = vec![0; 256];
    let size = loop {
        match getxattr(path, name, &mut value[..]) {
            Ok(size) => break size,
            Err(Errno::RANGE) if value.len() < 1 << 16 => value.resize(1 << 16, 0),
            Err(_) => return None,
        }
    };
    value.truncate(size);
    Some(String::from_utf8_lossy(&value).into_owned()).filter(|v| !v.is_empty())
}

/// Tags, how many stars it has, and the comment
fn tag_words(path: &str) -> Words {
    let (mut all, mut place) = (Words::new(), 1);
    let mut add = |text: &str, start: &[u8]| {
        let words = words(text);
        if let [word] = &words[..] {
            all.entry([start, word].concat()).or_default();
            return;
        }
        for word in words {
            all.entry([start, &word].concat()).or_default().push(place);
            place += 1;
        }
        // Words of two tags don't stand next to each other.
        place += 1;
    };
    let tags = property(path, "user.xdg.tags").unwrap_or_default();
    let tags: Vec<&str> = tags.split(',').filter(|t| !t.is_empty()).collect();
    tags.iter().for_each(|tag| add(tag, b"TA"));
    if let Some(comment) = property(path, "user.xdg.comment") {
        add(&comment, b"C");
    }
    for tag in tags {
        all.entry([b"TAG-", tag.as_bytes()].concat()).or_default();
    }
    if let Some(stars) = property(path, "user.baloo.rating").and_then(|r| r.trim().parse::<i32>().ok()).filter(|r| *r != 0) {
        all.entry(format!("R{stars}").into_bytes()).or_default();
    }
    all
}

pub fn name_words(name: &str) -> Words { words(name).into_iter().map(|w| ([b"F", &w[..]].concat(), Vec::new())).collect() }

/// The index has no place for times before 1970 and after 2106.
pub fn times(stat: &Stat) -> Times {
    let fit = |time: i64| u32::try_from(time.max(0)).unwrap_or(u32::MAX);
    Times { content: fit(stat.st_mtime), properties: fit(stat.st_ctime) }
}

pub fn is_file(stat: &Stat) -> bool { FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile }

pub fn is_folder(stat: &Stat) -> bool { FileType::from_raw_mode(stat.st_mode) == FileType::Directory }

/// A file or a folder on the way
pub struct Found<'a> {
    pub id: Id,
    /// The folder that it's in
    pub parent: Id,
    pub path: &'a str,
    pub stat: Stat,
}

pub enum Step<'a> {
    File(Found<'a>),
    /// A folder is through, and this was in it.
    Folder(Id, &'a [Id]),
}

/// What stays the same during one job
pub struct Disk {
    /// They are in a large file, and not everybody needs them.
    types: LazyLock<Types>,
    me: u32,
    /// The number of each file system. Two of them never have the same at the same time.
    systems: Mutex<HashMap<u64, u32>>,
}

impl Disk {
    pub fn new() -> Self { Self { types: LazyLock::new(Types::load), me: rustix::process::getuid().as_raw(), systems: Mutex::default() } }

    fn id(&self, path: &[u8], stat: &Stat) -> Id {
        let system = *self.systems.lock().unwrap().entry(stat.st_dev).or_insert_with(|| match statvfs(path).map(|s| s.f_fsid) {
            // This one is still the same after the next start.
            Ok(id) if id != 0 => (id ^ id >> 32) as u32,
            _ => stat.st_dev as u32,
        });
        let mut bytes = [0; 8];
        bytes[..4].copy_from_slice(&system.to_ne_bytes());
        bytes[4..].copy_from_slice(&(stat.st_ino as u32).to_ne_bytes());
        Id::from_ne_bytes(bytes)
    }

    pub fn id_of(&self, path: &[u8]) -> Option<Id> { self.look(path).map(|(id, _)| id) }

    /// A link counts itself, not what it leads to.
    pub fn look(&self, path: &[u8]) -> Option<(Id, Stat)> {
        let stat = lstat(path).ok()?;
        Some((self.id(path, &stat), stat)).filter(|(id, _)| *id != 0)
    }

    /// What kind of file has such a name
    pub fn kind(&self, path: &str) -> String { self.types.of_name(path.as_ref()) }

    /// Everything about one file. `path` is a whole one, without a slash at the end.
    pub fn file(&self, found: &Found, only_names: bool) -> File {
        let kind = if is_folder(&found.stat) { FOLDER.to_owned() } else { self.kind(found.path) };
        self.file_of(found, kind, only_names)
    }

    /// The same for somebody who has looked into it and knows better what it is
    pub fn file_of(&self, found: &Found, kind: String, only_names: bool) -> File {
        let is_folder = is_folder(&found.stat);
        // KDE calls new folders empty files, and it stays that way.
        let is_empty = !is_folder && found.stat.st_size == 0;
        let kind = if is_empty { EMPTY.to_owned() } else { kind };
        let mut all: Words = words(&kind).into_iter().map(|w| ([b"M", &w[..]].concat(), Vec::new())).collect();
        let kinds = if is_folder { vec![FOLDERS] } else if is_empty { Vec::new() } else { kinds(&kind) };
        all.extend(kinds.iter().map(|k| (format!("T{k}").into_bytes(), Vec::new())));
        File {
            id: found.id,
            parent: found.parent,
            path: found.path.into(),
            words: all,
            name_words: name_words(found.path.rsplit('/').next().unwrap_or_default()),
            tag_words: tag_words(found.path),
            times: times(&found.stat),
            kind,
            is_unread: !is_folder && !is_empty && !only_names,
        }
    }

    /// Goes through a folder and everything in it that is wanted. What it can't open doesn't exist.
    pub fn walk(&self, folders: &Folders, root: &str, mut step: impl FnMut(Step) -> Result<()>) -> Result<()> {
        let root = root.trim_end_matches('/');
        let parent = root.rsplit_once('/').and_then(|(above, _)| self.id_of(if above.is_empty() { b"/" } else { above.as_bytes() })).unwrap_or(0);
        let Some((id, stat)) = self.look(root.as_bytes()).filter(|(_, stat)| is_folder(stat) && folders.wants(root)) else { return Ok(()) };
        step(Step::File(Found { id, parent, path: root, stat }))?;
        let mut ahead = vec![(root.to_owned(), id, stat.st_dev)];
        let mut inside = Vec::new();
        while let Some((folder, id, disk)) = ahead.pop() {
            inside.clear();
            let Ok(open) = open(&folder, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty()) else { continue };
            let Ok(entries) = Dir::read_from(&open) else { continue };
            for entry in entries.flatten() {
                // Nobody can ask for names that aren't text.
                let Some(name) = entry.file_name().to_str().ok().filter(|n| !matches!(*n, "." | "..") && !entry.file_type().is_symlink()) else { continue };
                let path = format!("{folder}/{name}");
                let Ok(stat) = statat(&open, name, AtFlags::SYMLINK_NOFOLLOW) else { continue };
                let wanted = match FileType::from_raw_mode(stat.st_mode) {
                    FileType::Directory => folders.wants_inside(&path, name) && (stat.st_dev == disk || !folders.is_border(&path)),
                    FileType::RegularFile => folders.wants_name(name),
                    _ => false,
                };
                if wanted && self.can_read(&path, &stat) {
                    let file = self.id(path.as_bytes(), &stat);
                    inside.push(file);
                    step(Step::File(Found { id: file, parent: id, path: &path, stat }))?;
                    if is_folder(&stat) {
                        ahead.push((path, file, stat.st_dev));
                    }
                }
            }
            step(Step::Folder(id, &inside))?;
        }
        Ok(())
    }

    fn can_read(&self, path: &str, stat: &Stat) -> bool { stat.st_uid == self.me && stat.st_mode & 0o400 != 0 || access(path, Access::READ_OK).is_ok() }
}

/// Only the folders, for watching them. The root is the first one. `each` gets what it said about the folder above, and
/// says whether to go on below.
pub fn folders_in<T: Copy>(folders: &Folders, root: &str, each: &mut impl FnMut(Option<T>, &str) -> Option<T>) {
    let mut ahead = vec![(None, root.trim_end_matches('/').to_owned())];
    while let Some((above, folder)) = ahead.pop() {
        let Ok(open) = open(&folder, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty()) else { continue };
        let Ok(disk) = fstat(&open).map(|s| s.st_dev) else { continue };
        let (above, before) = above.unzip();
        if before.is_some_and(|before| before != disk) && folders.is_border(&folder) {
            continue;
        }
        let Some(this) = each(above, &folder) else { continue };
        let Ok(entries) = Dir::read_from(&open) else { continue };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().to_str() else { continue };
            let is_folder = match entry.file_type() {
                // Some file systems don't say.
                FileType::Unknown => statat(&open, name, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|s| is_folder(&s)),
                kind => kind == FileType::Directory,
            };
            let path = format!("{folder}/{name}");
            if is_folder && !matches!(name, "." | "..") && folders.wants_inside(&path, name) {
                ahead.push((Some((this, disk)), path));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_away_times() -> Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        for (time, fits) in [(5, 5), (1 << 32, u32::MAX), (-7, 0)] {
            let mut stat = fstat(&file)?;
            stat.st_mtime = time;
            assert_eq!(times(&stat).content, fits, "{time}");
        }
        Ok(())
    }

    #[test]
    fn kinds_of_files() {
        for (kind, numbers) in [("text/plain", &[TEXT, DOCUMENT][..]), ("application/vnd.ms-excel", &[SPREADSHEET, DOCUMENT]), ("application/x-xz-compressed-tar", &[ARCHIVE]), ("application/wps-office.xls", &[DOCUMENT, SPREADSHEET]), ("application/x-lyx", &[DOCUMENT]), ("application/octet-stream", &[]), ("image/png", &[IMAGE]), ("application/vnd.oasis.opendocument.spreadsheet", &[DOCUMENT, SPREADSHEET])] {
            assert_eq!(kinds(kind), numbers, "{kind}");
        }
    }
}
