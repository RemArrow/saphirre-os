// SPDX-FileCopyrightText: 2004 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2009 Tobias Koenig <tokoe@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! `ktrash6`: empties the trash, or brings one thing back from there. Each disk can have a trash of its own: a folder
//! `files` with what was thrown away, and a folder `info` that says where each thing was. Nothing outside of these folders
//! is touched, whatever is written in there.
use crate::address;
use crate::files::{DENIED, FILE_EXISTS, NOT_DELETED, NOT_ENTERED, NOT_REMOVED, Problem, entries, is_inside, remove_inside};
use rustix::fs::{Access, CWD, FileType, Mode, OFlags, RenameFlags, access, fstat, openat, renameat_with};
use rustix::io::Errno;
use saphirre_kde::config::{Config, replace};
use saphirre_kde::mime::data_folders;
use saphirre_kde::mounts;
use saphirre_kde::options::{End, Given, HELP, HELP_ALL, Tool, VERSION, flag, with};
use saphirre_kde::text::Texts;
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, Permissions};
use std::io::{self, ErrorKind};
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use zbus::blocking::Connection;

pub const TOOL: Tool = Tool {
    name: "ktrash",
    domain: "kio6",
    about: "Helper program to handle the KDE trash can\nNote: to move files to the trash, do not use ktrash, but \"kioclient move 'url' trash:/\"",
    version: "6.33.0",
    options: &[
        VERSION,
        HELP,
        HELP_ALL,
        flag(&["empty"], "Empty the contents of the trash"),
        with(&["restore"], "Restore a trashed file to its original location", "file"),
    ],
    ..Tool::NONE
};
const ENDING: &[u8] = b".trashinfo";
const GROUP: &str = "Trash Info";
/// How big each folder in the trash is
const SIZES: &str = "directorysizes";
/// File systems that are on a disk or another computer. Others are made up by the system, and have no trash for KDE.
const REAL: [&str; 24] = [
    "ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "vfat", "exfat", "ntfs", "ntfs3", "fuseblk", "jfs", "nilfs2", "bcachefs", "zfs", "hfs", "hfsplus", "udf", "iso9660", "reiserfs", "nfs", "nfs4", "cifs", "smb3",
];
const STICKY: u32 = 0o1000;

pub fn trash(given: &Given) -> Option<End> {
    if given.has("empty") {
        return empty();
    }
    match given.value("restore") {
        Some(link) if !link.is_empty() => restore(link),
        _ => Some(End::default()),
    }
}

/// The trash in the user's own folder, made if there is none. Nothing if a part of it is somewhere else: KDE's program
/// has to know what to do then.
fn own() -> Option<PathBuf> {
    let data = data_folders().remove(0);
    let trash = data.join("Trash");
    fs::create_dir_all(data).ok()?;
    is_folder(&trash)?;
    has_parts(&trash).then_some(trash)
}

/// Makes it if it isn't there
fn is_folder(path: &Path) -> Option<()> {
    match path.symlink_metadata() {
        Ok(about) => about.is_dir().then_some(()),
        Err(e) if e.kind() == ErrorKind::NotFound => DirBuilder::new().mode(0o700).create(path).ok(),
        Err(_) => None,
    }
}

fn has_parts(trash: &Path) -> bool { ["info", "files"].iter().all(|part| is_folder(&trash.join(part)).is_some()) }

/// The trash of all disks, that in the user's folder first
fn all() -> Option<Vec<PathBuf>> {
    let mut all = vec![own()?];
    let user = rustix::process::getuid().as_raw();
    let mounts = mounts::read();
    let home = std::env::home_dir()?.canonicalize().ok()?;
    let device = mounts.iter().filter(|m| home.starts_with(&m.place)).max_by_key(|m| m.place.as_os_str().len())?.place.symlink_metadata().ok()?.dev();
    for mount in &mounts {
        let (shared, single) = (mount.place.join(".Trash"), mount.place.join(format!(".Trash-{user}")));
        let may_write = |p: &Path| access(p, Access::WRITE_OK | Access::EXEC_OK).is_ok();
        let folder = |p: &Path| p.symlink_metadata().ok().filter(|m| m.is_dir() && may_write(p));
        let is_shared = folder(&shared).filter(|m| m.mode() & STICKY != 0);
        let below = shared.join(user.to_string());
        let trash = match (&is_shared, folder(&single)) {
            // Another place of the same disk
            (Some(m), _) if m.dev() == device => continue,
            (Some(_), _) if folder(&below).is_some() => below,
            (_, Some(m)) if m.dev() == device => continue,
            (_, Some(_)) => single,
            _ => continue,
        };
        if !REAL.contains(&&*mount.kind) || !has_parts(&trash) {
            return None;
        }
        if !all.contains(&trash) {
            all.push(trash);
        }
    }
    Some(all)
}

/// A folder that is gone has nothing in it. One that can't be read may have anything.
fn names(folder: &Path) -> Result<Vec<OsString>, Problem> {
    let read = || fs::read_dir(folder)?.map(|e| Ok(e?.file_name())).collect::<io::Result<Vec<_>>>();
    let mut all = match read() {
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        other => other.map_err(|_| (NOT_ENTERED, folder.to_owned()))?,
    };
    all.sort();
    Ok(all)
}

/// Whether this is the name of one thing in a folder. A file called `...trashinfo` would stand for the whole trash.
fn is_name(name: &OsStr) -> bool { !name.is_empty() && name != "." && name != ".." && !name.as_bytes().contains(&b'/') }

/// Where something was, if its note says that
fn origin(note: &Path) -> Option<String> {
    note.is_file().then(|| Config::of(&[note.into()]).text(GROUP, "Path"))?.filter(|p| !p.is_empty())
}

fn empty() -> Option<End> {
    let all = all()?;
    let bus = Connection::session().ok();
    let mut problem = None;
    for trash in &all {
        problem = clear(trash, bus.as_ref()).or(problem);
    }
    remember(&all, bus.as_ref());
    Some(problem.map_or_else(End::default, |(text, path)| say(text, &path.to_string_lossy())))
}

/// The last thing that went wrong, if something did
fn clear(trash: &Path, bus: Option<&Connection>) -> Option<Problem> {
    let (notes, files) = (trash.join("info"), trash.join("files"));
    let (mut was_there, mut left, mut problem) = (false, Vec::new(), None);
    let all = match names(&notes) {
        Ok(all) => all,
        // Then nobody knows which of the files are lost.
        Err(e) => return Some(e),
    };
    for note in all {
        let Some(name) = note.as_bytes().strip_suffix(ENDING).map(OsStr::from_bytes) else { continue };
        if origin(&notes.join(&note)).is_none() {
            continue;
        }
        was_there = true;
        let file = files.join(name);
        let is_there = file.symlink_metadata().is_ok();
        let result = if is_name(name) { remove(&file) } else { Ok(()) };
        match result {
            Ok(()) => {
                problem = remove(&notes.join(&note)).err().or(problem);
                if is_there && is_name(name) {
                    tell(bus, "FilesRemoved", &[link(&file)]);
                }
            }
            Err(e) => {
                left.push(name.to_owned());
                problem = Some(e);
            }
        }
    }
    if was_there {
        let _ = fs::remove_file(trash.join(SIZES));
    }
    // Files that nothing is known about. KDE keeps folders like that.
    let all = names(&files).unwrap_or_else(|e| {
        problem = Some(e);
        Vec::new()
    });
    for file in all.into_iter().filter(|n| !left.contains(n)).map(|n| files.join(n)) {
        if file.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
            problem = remove(&file).err().or(problem);
        }
    }
    problem
}

/// Removes this and everything in it, but nothing that a link leads to
fn remove(path: &Path) -> Result<(), Problem> {
    let about = match path.symlink_metadata() {
        Ok(about) => about,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err((DENIED, path.to_owned())),
    };
    let problem = |e: io::Error, other| (if e.kind() == ErrorKind::PermissionDenied { DENIED } else { other }, path.to_owned());
    if !about.is_dir() {
        return fs::remove_file(path).map_err(|e| problem(e, NOT_DELETED));
    }
    remove_inside(open, CWD, path.as_os_str(), path)?;
    fs::remove_dir(path).map_err(|e| problem(e, NOT_REMOVED))
}

/// A folder, and what is in it
fn open(above: BorrowedFd, name: &OsStr) -> rustix::io::Result<(OwnedFd, Vec<(OsString, FileType)>)> {
    let only_folders = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let folder = openat(above, name, OFlags::PATH | only_folders, Mode::empty())?;
    let mode = fstat(&folder)?.st_mode;
    // Some folders were protected before they came here.
    if mode & 0o700 != 0o700 {
        let _ = fs::set_permissions(format!("/proc/self/fd/{}", folder.as_raw_fd()), Permissions::from_mode(mode & 0o7777 | 0o700));
    }
    let folder = openat(&folder, ".", OFlags::RDONLY | only_folders, Mode::empty())?;
    let mut all = entries(&folder)?;
    all.retain(|(name, _)| is_inside(name));
    Ok((folder, all))
}

/// As Qt writes a text for programmers
fn say(text: &str, path: &str) -> End { End::complains(format!("{:?}", Texts::load("kio6").get("", text).replace("%1", path)), 1) }

/// The picture of the trash shows whether there is something in it.
fn remember(all: &[PathBuf], bus: Option<&Connection>) {
    if !all.iter().all(|t| names(&t.join("info")).is_ok_and(|n| n.is_empty())) {
        return;
    }
    let mut state = Config::without_globals("trashrc");
    state.set("Status", "Empty", &true);
    if let Err(e) = state.save() {
        eprintln!("nobody will know that the trash is empty: {e:#}");
    }
    tell(bus, "FilesChanged", &["trash:/".into()]);
}

pub fn link(file: &Path) -> String { format!("file://{}", address::shown(file.as_os_str().as_bytes())) }

/// Windows that show these files look again.
pub fn tell(bus: Option<&Connection>, what: &str, links: &[String]) {
    if let Some(bus) = bus {
        let _ = bus.emit_signal(None::<&str>, "/", "org.kde.KDirNotify", what, &links);
    }
}

/// This should name the folder, but KDE's has always named the file.
fn added(bus: Option<&Connection>, file: &Path) {
    if let Some(bus) = bus {
        let _ = bus.emit_signal(None::<&str>, "/", "org.kde.KDirNotify", "FilesAdded", &link(file));
    }
}

/// Brings back what is called `trash:/0-name`. Whatever is wrong with it KDE's program can say, and it also knows the
/// numbers of other disks.
fn restore(typed: &str) -> Option<End> {
    let path = typed.strip_prefix("system:/trash").or_else(|| typed.strip_prefix("trash:"))?;
    if path.starts_with("//") || path.contains(['?', '#']) || path.chars().any(char::is_control) {
        return None;
    }
    let name = OsString::from_vec(address::decoded(path)?.strip_prefix(b"/0-")?.to_vec());
    if name == "." || name == ".." || name.is_empty() {
        return Some(End::complains(format!("There is nothing called {typed:?} in the trash."), 1));
    } else if !is_name(&name) {
        return None;
    }
    let trash = data_folders().remove(0).join("Trash");
    let mut note = name.clone();
    note.push(OsStr::from_bytes(ENDING));
    let (note, file) = (trash.join("info").join(note), trash.join("files").join(&name));
    let to = PathBuf::from(OsString::from_vec(address::decoded(&origin(&note)?)?));
    // It has to be there, and its old folder too.
    file.symlink_metadata().ok()?;
    own()?;
    if !to.is_absolute() || to.exists() || to.as_os_str().as_bytes().ends_with(b"/") {
        return None;
    }
    to.parent()?.symlink_metadata().ok()?;
    match renameat_with(CWD, &file, CWD, &to, RenameFlags::NOREPLACE) {
        Ok(()) => {}
        // A link that leads nowhere. KDE's program would put the file in its place.
        Err(Errno::EXIST) => return Some(say(FILE_EXISTS, &to.to_string_lossy())),
        Err(_) => return None,
    }
    let bus = Connection::session().ok();
    forget(&trash, &name);
    added(bus.as_ref(), &to);
    if fs::remove_file(note).is_ok()
        && let Some(all) = all()
    {
        remember(&all, bus.as_ref());
    }
    Some(End::default())
}

/// The size of a folder that isn't in the trash anymore
fn forget(trash: &Path, name: &OsStr) {
    let file = trash.join(SIZES);
    let Ok(old) = fs::read(&file) else { return };
    let mut end = b" ".to_vec();
    name.as_bytes().iter().for_each(|&c| if address::is_plain(c) { end.push(c) } else { end.extend(format!("%{c:02X}").bytes()) });
    end.push(b'\n');
    let new: Vec<u8> = old.split_inclusive(|c| *c == b'\n').filter(|line| !line.ends_with(&end)).flatten().copied().collect();
    if let Err(e) = replace(&file, &new) {
        eprintln!("the sizes in the trash are out of date: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn names_of_things() {
        assert!(["", ".", "..", "a/b"].iter().all(|n| !is_name(OsStr::new(n))));
        assert!(["a", "...", ".a", "a b\n"].iter().all(|n| is_name(OsStr::new(n))));
    }

    #[test]
    fn only_what_is_inside() {
        let folder = std::env::temp_dir().join(format!("saphirre-trash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("keep/deep")).unwrap();
        fs::create_dir_all(folder.join("gone/locked")).unwrap();
        fs::write(folder.join("keep/file"), "x").unwrap();
        fs::write(folder.join("gone/locked/file"), "x").unwrap();
        symlink(folder.join("keep"), folder.join("gone/link")).unwrap();
        symlink(folder.join("keep/file"), folder.join("gone/locked/link")).unwrap();
        fs::set_permissions(folder.join("gone/locked"), Permissions::from_mode(0o500)).unwrap();
        fs::set_permissions(folder.join("keep"), Permissions::from_mode(0o500)).unwrap();
        assert!(remove(&folder.join("gone")).is_ok() && remove(&folder.join("nothing")).is_ok());
        assert_eq!((names(&folder).unwrap(), names(&folder.join("keep")).unwrap().len()), (vec![OsString::from("keep")], 2));
        // What can't be read may have anything in it. The administrator may read everything, but not this.
        fs::create_dir_all(folder.join("trash/files/lost")).unwrap();
        fs::write(folder.join("trash/files/file"), "x").unwrap();
        fs::write(folder.join("trash/info"), "").unwrap();
        assert!(clear(&folder.join("trash"), None).is_some() && folder.join("trash/files/file").exists());
        fs::remove_file(folder.join("trash/info")).unwrap();
        assert!(clear(&folder.join("trash"), None).is_none() && !folder.join("trash/files/file").exists());
        assert_eq!(folder.join("keep").metadata().unwrap().mode() & 0o777, 0o500);
        fs::set_permissions(folder.join("keep"), Permissions::from_mode(0o700)).unwrap();
        fs::remove_dir_all(folder).unwrap();
    }
}
