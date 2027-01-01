// SPDX-FileCopyrightText: 2000-2002 Stephan Kulow <coolo@kde.org>
// SPDX-FileCopyrightText: 2000-2006 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2000 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! What `kioclient` does with files and folders of this computer: it shows, lists, describes, makes and removes them. What
//! is anywhere else is left to KDE's program.
use crate::{address, copy, start};
use crate::open::{self, DOMAIN, SHELL};
use crate::trash::{link, tell};
use jiff::tz::TimeZone;
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, getxattr, openat, statat, unlinkat};
use rustix::io::Errno;
use saphirre_kde::config::Config;
use saphirre_kde::mime::Types;
use saphirre_kde::options::{End, Given};
use saphirre_kde::qt;
use saphirre_kde::text::{Texts, fill};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use zbus::blocking::Connection;

pub const DENIED: &str = "Access denied to %1.";
pub const FILE_EXISTS: &str = "A file named %1 already exists.";
pub const FOLDER_EXISTS: &str = "A folder named %1 already exists.";
pub const GONE: &str = "The file or folder %1 does not exist.";
pub const NOT_DELETED: &str = "Could not delete file %1.";
pub const NOT_ENTERED: &str = "Could not enter folder %1.";
pub const NOT_MADE: &str = "Could not make folder %1.";
pub const NOT_OPENED: &str = "Could not read %1.";
pub const NOT_READ: &str = "Could not read file %1.";
pub const NOT_REMOVED: &str = "Could not remove folder %1.";
pub const NOT_RENAMED: &str = "Could not rename file %1.";
pub const NOT_WRITTEN: &str = "Could not write to file %1.";
pub const NOT_WRITTEN_TO: &str = "Could not write to %1.";
/// What a shell says about a program that the system has ended because nobody reads what it writes
pub const NOBODY_READS: u8 = 128 + 13;
/// So many names come at once.
const LIST: usize = 201;

/// What went wrong with what
pub type Problem = (&'static str, PathBuf);

/// Nothing if this isn't only about files of this computer
pub fn work(given: &Given, command: &str, words: &[&str]) -> Option<End> {
    if given.has("interactive") || !start::is_usual(&Config::open(&format!("{}rc", given.name()))) {
        return None;
    }
    let places: Vec<_> = words.iter().map(|w| address::place(w)).collect::<Option<_>>()?;
    match (command, &places[..]) {
        ("copy" | "cp", all) => copy::work(given, words, all, false),
        ("move" | "mv", all) => copy::work(given, words, all, true),
        ("cat", [file]) => Some(show(given, file)),
        ("list" | "ls", [folder]) => Some(list(given, folder)),
        ("mkdir", [folder]) => Some(make(given, folder)),
        // The folder that somebody is in is a strange thing to remove.
        ("remove" | "rm", _) if words.iter().any(|w| matches!(w.trim_end_matches('/').rsplit('/').next(), Some("" | "." | ".."))) => None,
        ("remove" | "rm", all) => Some(remove(given, all)),
        ("stat", [file]) => describe(given, file),
        _ => None,
    }
}

pub fn fails(given: &Given, (text, path): (&str, &Path)) -> End {
    let path = qt::text(path.as_os_str().as_bytes());
    // Only these are ever shortened.
    let path = if [NOT_MADE, NOT_RENAMED, NOT_WRITTEN_TO].contains(&text) { short(&path) } else { path };
    let text = fill(&Texts::load("kio6").get("", text), &[&path]);
    End { complaint: fill(&Texts::load(DOMAIN).get(SHELL, "%1: %2\n"), &[given.name(), &text]), ..End::code(1) }
}

/// The beginning and the end of a long path. Qt counts in pieces of 16 bits.
fn short(path: &str) -> String {
    let all: Vec<u16> = path.encode_utf16().collect();
    let part = |p: &[u16]| String::from_utf16_lossy(p);
    if all.len() > 80 { format!("{}...{}", part(&all[..38]), part(&all[all.len() - 38..])) } else { path.into() }
}

/// What a name with a slash at its end stands for, but not what a link leads to
pub fn itself(path: &str) -> &Path { Path::new(if path.len() > 1 { path.trim_end_matches('/') } else { path }) }

fn show(given: &Given, path: &str) -> End {
    let fails = |text| fails(given, (text, Path::new(path)));
    match fs::metadata(path) {
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return fails(DENIED),
        Err(_) => return fails(GONE),
        Ok(about) if about.is_dir() => return fails("%1 is a folder, but a file was expected."),
        // A pipe would wait forever.
        Ok(about) if !about.is_file() => return fails(NOT_OPENED),
        Ok(_) => {}
    }
    let Ok(mut file) = File::open(path) else { return fails(NOT_OPENED) };
    let mut part = vec![0; 1 << 16];
    let mut out = io::stdout().lock();
    loop {
        match file.read(&mut part) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(e) = out.write_all(&part[..n]) {
                    return not_written(given, &e);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return fails(NOT_READ),
        }
    }
    out.flush().map_or_else(|e| not_written(given, &e), |()| End::default())
}

/// KDE's says that all is well, and then somebody removes a file whose copy is empty.
fn not_written(given: &Given, e: &io::Error) -> End {
    if e.kind() == ErrorKind::BrokenPipe { End::code(NOBODY_READS) } else { fails(given, (NOT_WRITTEN, Path::new("/dev/stdout"))) }
}

const FOLDER: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);

/// Everything in an open folder, as it comes, with `.` and `..`
pub fn entries(folder: &OwnedFd) -> rustix::io::Result<Vec<(OsString, FileType)>> {
    let mut all = Vec::new();
    // To open it once more would need the right to enter it.
    for entry in Dir::new(folder.try_clone().map_err(|_| Errno::MFILE)?)? {
        let entry = entry?;
        let name = OsStr::from_bytes(entry.file_name().to_bytes());
        // Some file systems don't say it here.
        let kind = match entry.file_type() {
            FileType::Unknown => statat(folder, name, AtFlags::SYMLINK_NOFOLLOW).map_or(FileType::Unknown, |s| FileType::from_raw_mode(s.st_mode)),
            kind => kind,
        };
        all.push((name.to_owned(), kind));
    }
    Ok(all)
}

pub fn is_inside(name: &OsStr) -> bool { name != "." && name != ".." }

fn list(given: &Given, path: &str) -> End {
    let folder = match openat(CWD, path, FOLDER, Mode::empty()) {
        Ok(folder) => folder,
        Err(e) => {
            let text = match e {
                Errno::NOENT => GONE,
                Errno::NOTDIR => "%1 is a file, but a folder was expected.",
                _ => NOT_ENTERED,
            };
            return fails(given, (text, Path::new(path)));
        }
    };
    let mut all = entries(&folder).unwrap_or_default();
    // Nobody can say anything about what is in a folder that may only be read.
    all.retain(|(name, _)| statat(&folder, name, AtFlags::SYMLINK_NOFOLLOW).is_ok());
    let names: Vec<_> = all.into_iter().map(|(name, _)| qt::text(name.as_bytes()) + "\n").collect();
    // There is an empty line after each piece.
    End { text: names.chunks(LIST).map(|part| part.concat() + "\n").collect::<String>().into(), ..End::default() }
}

/// Lists of rights are left to KDE's program.
fn describe(given: &Given, path: &str) -> Option<End> {
    let file = itself(path);
    let Ok(about) = file.symlink_metadata() else { return Some(fails(given, (GONE, file))) };
    let has_list = |name: &str| getxattr(file, name, &mut [0u8; 0]).is_ok();
    if ["system.posix_acl_access", "system.posix_acl_default"].iter().any(|n| has_list(n)) || open::is_far(file) == Some(true) {
        return None;
    }
    let time = |t: io::Result<SystemTime>| Some(jiff::Timestamp::try_from(t.ok()?).ok()?.to_zoned(TimeZone::system()).strftime("%a %b %-d %H:%M:%S %Y").to_string());
    let to = fs::read_link(file).ok().map(|to| qt::text(to.as_os_str().as_bytes()));
    let kind = if about.is_dir() { "inode/directory".into() } else { Types::load().of(file) };
    let all = [
        ("NAME", path.rsplit('/').next().map(str::to_owned)),
        ("SIZE", Some(about.size().to_string())),
        ("FILE_TYPE", Some(format!("0{:06o}", about.mode() & 0o170_000))),
        ("DEVICE_ID", Some(about.dev().to_string())),
        ("INODE", Some(about.ino().to_string())),
        ("LINK_DEST", to),
        ("MIME_TYPE", Some(kind)),
        ("ACCESS", Some(format!("0{:03o}", about.mode() & 0o7777))),
        ("MODIFICATION_TIME", time(about.modified())),
        ("ACCESS_TIME", time(about.accessed())),
        ("CREATION_TIME", time(about.created())),
    ];
    Some(End { text: all.into_iter().filter_map(|(name, value)| Some(format!("{name:20}  {}\n", value?))).collect::<String>().into(), ..End::default() })
}

/// With the usual rights. KDE's takes a mark that no window is wanted for the rights, and nobody can use the new folder.
fn make(given: &Given, path: &str) -> End {
    let folder = Path::new(path);
    let problem = match folder.symlink_metadata() {
        Ok(about) if about.is_dir() => FOLDER_EXISTS,
        Ok(_) => FILE_EXISTS,
        Err(_) if fs::create_dir(folder).is_err() => NOT_MADE,
        Err(_) => {
            added(Connection::session().ok().as_ref(), folder.parent().unwrap_or(folder));
            return End::default();
        }
    };
    fails(given, (problem, folder))
}

/// Something is new in this folder.
pub fn added(bus: Option<&Connection>, folder: &Path) {
    if let Some(bus) = bus {
        let _ = bus.emit_signal(None::<&str>, "/", "org.kde.KDirNotify", "FilesAdded", &link(folder));
    }
}

/// Everything has to be there, or nothing is removed.
fn remove(given: &Given, all: &[String]) -> End {
    let mut kinds = Vec::new();
    for path in all {
        match itself(path).symlink_metadata() {
            Ok(about) => kinds.push((path, FileType::from_raw_mode(about.mode()))),
            Err(_) => return fails(given, (GONE, itself(path))),
        }
    }
    let (gone, result) = remove_all(&kinds);
    let links: Vec<_> = if result.is_ok() { all } else { &gone }.iter().map(|p| link(Path::new(p))).collect();
    if !links.is_empty() {
        tell(Connection::session().ok().as_ref(), "FilesRemoved", &links);
    }
    result.map_or_else(|(text, path)| fails(given, (text, &path)), |()| End::default())
}

/// Files go first, then links, then folders, and the last one of these before the others. Says what is gone, even if
/// something goes wrong.
fn remove_all(all: &[(&String, FileType)]) -> (Vec<String>, Result<(), Problem>) {
    let mut order: Vec<_> = all.iter().filter(|(_, k)| *k != FileType::Directory).collect();
    order.sort_by_key(|(_, k)| *k == FileType::Symlink);
    order.extend(all.iter().rev().filter(|(_, k)| *k == FileType::Directory));
    let mut gone = Vec::new();
    for (path, kind) in order {
        if let Err(problem) = if *kind == FileType::Directory { remove_folder(path) } else { remove_file(Path::new(path)) } {
            return (gone, Err(problem));
        }
        gone.push((*path).clone());
    }
    (gone, Ok(()))
}

fn remove_file(path: &Path) -> Result<(), Problem> { unlinkat(CWD, path, AtFlags::empty()).map_err(|e| (if is_denied(e) { DENIED } else { NOT_DELETED }, path.into())) }

fn remove_folder(typed: &str) -> Result<(), Problem> {
    let path = itself(typed);
    if unlinkat(CWD, path, AtFlags::REMOVEDIR).is_ok() {
        return Ok(());
    }
    // With a slash at its end if somebody has typed one, as KDE's says it
    remove_inside(inside, CWD, path.as_os_str(), Path::new(typed))?;
    unlinkat(CWD, path, AtFlags::REMOVEDIR).map_err(|e| (if is_denied(e) { DENIED } else { NOT_REMOVED }, typed.into()))
}

/// Opens a folder that is no link, and says what is in it.
pub type Open = fn(BorrowedFd, &OsStr) -> rustix::io::Result<(OwnedFd, Vec<(OsString, FileType)>)>;

/// Everything in this folder. Each one is opened from the one above it, so that nobody can put a link in its place
/// meanwhile and lead us somewhere else. What somebody else has removed by then is fine.
pub fn remove_inside(open: Open, above: BorrowedFd, name: &OsStr, path: &Path) -> Result<(), Problem> {
    let (folder, all) = open(above, name).map_err(|_| (NOT_ENTERED, path.to_owned()))?;
    for (name, kind) in all {
        let path = path.join(&name);
        let is_folder = kind == FileType::Directory;
        if is_folder && let Err(problem) = remove_inside(open, folder.as_fd(), &name, &path) {
            if statat(&folder, &name, AtFlags::SYMLINK_NOFOLLOW).err() == Some(Errno::NOENT) {
                continue;
            }
            return Err(problem);
        }
        match unlinkat(&folder, &name, if is_folder { AtFlags::REMOVEDIR } else { AtFlags::empty() }) {
            Ok(()) | Err(Errno::NOENT) => {}
            Err(_) => return Err((NOT_DELETED, path)),
        }
    }
    Ok(())
}

pub fn is_denied(e: Errno) -> bool { e == Errno::ACCESS || e == Errno::PERM }

fn inside(above: BorrowedFd, name: &OsStr) -> rustix::io::Result<(OwnedFd, Vec<(OsString, FileType)>)> {
    let folder = openat(above, name, FOLDER | OFlags::NOFOLLOW, Mode::empty())?;
    let mut all = entries(&folder)?;
    all.retain(|(name, _)| is_inside(name));
    Ok((folder, all))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn long_names() {
        let path = "/".to_owned() + &"a".repeat(79);
        assert_eq!(short(&path), path);
        assert_eq!(short(&(path + "/b")), format!("/{}...{}/b", "a".repeat(37), "a".repeat(36)));
        // Each of these is two pieces.
        assert_eq!(short(&"\u{1f43e}".repeat(41)), format!("{0}...{0}", "\u{1f43e}".repeat(19)));
    }

    #[test]
    fn removes_only_what_it_should() {
        let folder = std::env::temp_dir().join(format!("saphirre-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("keep/deep")).unwrap();
        fs::create_dir_all(folder.join("gone/a/b")).unwrap();
        fs::write(folder.join("keep/file"), "x").unwrap();
        fs::write(folder.join("gone/a").join(OsStr::from_bytes(b"\xff")), "x").unwrap();
        symlink(folder.join("keep"), folder.join("gone/a/link")).unwrap();
        symlink("keep", folder.join("link")).unwrap();
        let at = |name: &str| folder.join(name).into_os_string().into_string().unwrap();
        let (gone, link, through) = (at("gone"), at("link"), at("link/"));
        // A slash after a link doesn't make it a folder.
        assert_eq!(remove_all(&[(&through, FileType::Symlink), (&gone, FileType::Directory)]), (vec![], Err((NOT_DELETED, through.clone().into()))));
        assert_eq!(remove_all(&[(&gone, FileType::Directory), (&link, FileType::Symlink)]), (vec![link.clone(), gone.clone()], Ok(())));
        assert!(folder.join("keep/file").exists() && folder.join("keep/deep").exists() && fs::read_dir(&folder).unwrap().count() == 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
