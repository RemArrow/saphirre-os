// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Files in folders that somebody else can change while we work there. Each folder is opened once and never through a link,
//! and everything after that goes through what was opened: what is behind a name can change, what is open can't.
use rustix::event::{PollFd, PollFlags, Timespec};
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, RenameFlags, mkdirat, open, openat, renameat, renameat_with, unlinkat};
use rustix::io::Errno;
use rustix::process::{Gid, Uid};
use rustix::thread::{set_thread_groups, set_thread_res_gid, set_thread_res_uid};
use saphirre_login::person::Person;
use std::ffi::CString;
use std::fs::{self, File, Permissions};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const FOLDER: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

/// The numbers of this person, and of their groups
fn rights_of(who: &Person) -> io::Result<(Uid, Gid, Vec<Gid>)> {
    if who.user == 0 || who.group == 0 {
        return Err(io::Error::other(format!("{} is no usual user", who.name)));
    }
    Ok((Uid::from_raw(who.user), Gid::from_raw(who.group), who.groups()?.into_iter().map(Gid::from_raw).collect()))
}

/// Does something with the rights of this person and no others. Linux gives every thread rights of its own. This one could
/// have root's back, and so it still counts as root's: programs of this person can't stop us through it.
pub fn with_rights_of<T: Send>(who: &Person, work: impl FnOnce() -> io::Result<T> + Send) -> io::Result<T> {
    let (user, group, groups) = rights_of(who)?;
    let task = move || {
        set_thread_groups(&groups)?;
        set_thread_res_gid(Gid::ROOT, group, Gid::ROOT)?;
        set_thread_res_uid(Uid::ROOT, user, Uid::ROOT)?;
        work()
    };
    thread::scope(|s| s.spawn(task).join()).unwrap_or_else(|_| Err(io::Error::other("something here is broken")))
}

/// A name for something in a folder, and not for the folder itself or for something elsewhere
pub fn is_name(name: &str) -> bool { !["", ".", ".."].contains(&name) && name.len() <= 255 && !name.contains(['/', '\0']) }

pub struct Folder(OwnedFd);

impl Folder {
    /// A place that nobody but root can move
    pub fn open(path: &Path) -> io::Result<Self> { Ok(Self(open(path, FOLDER, Mode::empty())?)) }

    pub fn inside(&self, name: &str) -> io::Result<Self> { Ok(Self(openat(&self.0, name, FOLDER, Mode::empty())?)) }

    /// The folder with this name. A new one if there is none.
    pub fn make(&self, name: &str) -> io::Result<Self> {
        match mkdirat(&self.0, name, Mode::from_raw_mode(0o755)) {
            Err(e) if e != Errno::EXIST => Err(e.into()),
            _ => self.inside(name),
        }
    }

    /// A new file that was not there before
    pub fn create(&self, name: &str, mode: u32) -> io::Result<File> {
        let file = File::from(openat(&self.0, name, OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::RUSR | Mode::WUSR)?);
        file.set_permissions(Permissions::from_mode(mode))?;
        Ok(file)
    }

    /// Nobody ever sees half of it. A link with this name goes, and what it leads to stays as it is.
    pub fn write(&self, name: &str, mode: u32, bytes: &[u8]) -> io::Result<()> {
        self.fill(mode, |file| file.write_all(bytes), |new| Ok(renameat(&self.0, new, &self.0, name)?))
    }

    /// The same, but only if nothing has this name.
    pub fn add(&self, name: &str, mode: u32, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> { self.fill(mode, fill, |new| self.rename(new, name)) }

    fn fill(&self, mode: u32, fill: impl FnOnce(&mut File) -> io::Result<()>, name: impl FnOnce(&str) -> io::Result<()>) -> io::Result<()> {
        let new = format!(".new-{}", std::process::id());
        // From a program with the same number that has crashed
        self.remove(&new)?;
        let written = (|| {
            let mut file = self.create(&new, mode)?;
            fill(&mut file)?;
            file.sync_all()?;
            name(&new)
        })();
        if written.is_err() {
            let _ = self.remove(&new);
        }
        written
    }

    /// An error if the new name is taken
    pub fn rename(&self, old: &str, new: &str) -> io::Result<()> {
        match renameat_with(&self.0, old, &self.0, new, RenameFlags::NOREPLACE) {
            // Some file systems don't know how to do that at once.
            Err(Errno::INVAL) if !self.has(new) => Ok(renameat(&self.0, old, &self.0, new)?),
            result => Ok(result?),
        }
    }

    /// A usual file. An error if it is a link.
    pub fn file(&self, name: &str) -> io::Result<File> {
        let file = openat(&self.0, name, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty())?;
        if is_readable_file(&file) { Ok(file.into()) } else { Err(io::Error::other("this is no usual file")) }
    }

    /// Whether this is a file, or a link to anything
    pub fn has_file(&self, name: &str) -> bool {
        let kind = rustix::fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW).map(|s| FileType::from_raw_mode(s.st_mode));
        kind.is_ok_and(|k| [FileType::RegularFile, FileType::Symlink].contains(&k))
    }

    /// A file or a link, and never a folder
    pub fn unlink(&self, name: &str) -> io::Result<()> { Ok(unlinkat(&self.0, name, AtFlags::empty())?) }

    /// A folder with nothing in it
    pub fn remove_empty(&self, name: &str) -> io::Result<()> { Ok(unlinkat(&self.0, name, AtFlags::REMOVEDIR)?) }

    pub fn has(&self, name: &str) -> bool { rustix::fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW).is_ok() }

    /// `new` gets the place of `old`, all at once. What had it is `new` afterwards, or nothing.
    pub fn swap(&self, new: &str, old: &str) -> io::Result<()> {
        match renameat_with(&self.0, new, &self.0, old, RenameFlags::EXCHANGE) {
            Err(Errno::NOENT) => Ok(renameat(&self.0, new, &self.0, old)?),
            result => Ok(result?),
        }
    }

    /// A file, or a folder with all that is in it. Links go themselves, not what they lead to. Fine if there is nothing.
    pub fn remove(&self, name: &str) -> io::Result<()> { self.remove_raw(&CString::new(name)?) }

    fn remove_raw(&self, name: &std::ffi::CStr) -> io::Result<()> {
        match unlinkat(&self.0, name, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => return Ok(()),
            // Linux says the first one, others the second.
            Err(Errno::ISDIR | Errno::PERM) => {}
            Err(e) => return Err(e.into()),
        }
        // Each folder inside another one takes an open file here. Linux allows 1024, so somebody's endless ones are an error.
        let inside = Self(openat(&self.0, name, FOLDER, Mode::empty())?);
        for entry in Dir::read_from(&inside.0)? {
            let entry = entry?;
            if ![c".", c".."].contains(&entry.file_name()) {
                inside.remove_raw(entry.file_name())?;
            }
        }
        Ok(unlinkat(&self.0, name, AtFlags::REMOVEDIR)?)
    }
}

/// Something to do with files of somebody else, in a program of its own that has only their rights. People can have a file
/// system of their own that never answers, and a network disk can stop answering. Whoever does anything there hangs until it
/// does, and not even root can end that. So it must not be us.
pub struct Errand {
    child: Child,
    until: Instant,
}

/// What `main` starts for an errand. Then follows what to do.
pub const ERRAND: &str = "errand";
/// Writes what is in the file at its input, or in the one with this path.
pub const READ: &str = "read";
/// Puts what is in the file at its input into this folder, as a new file with this name.
pub const WRITE: &str = "write";
/// Removes these files.
pub const REMOVE: &str = "remove";

impl Errand {
    fn command<'a>(who: &Person, words: impl IntoIterator<Item = &'a str>, input: Option<OwnedFd>) -> io::Result<Command> {
        let (user, group, groups) = rights_of(who)?;
        let mut command = Command::new("/proc/self/exe");
        command.arg(ERRAND).args(words).env_clear().current_dir("/").stdin(input.map_or_else(Stdio::null, Stdio::from)).stdout(Stdio::null());
        // For good this time. It may be a thread with the rights of somebody that starts it, and those can't change anything.
        let give_up = move || {
            set_thread_res_uid(Uid::ROOT, Uid::ROOT, Uid::ROOT)?;
            set_thread_groups(&groups)?;
            set_thread_res_gid(group, group, group)?;
            Ok(set_thread_res_uid(user, user, user)?)
        };
        // Safety: between its birth and its start, the new program only asks Linux for these four things.
        unsafe { command.pre_exec(give_up) };
        Ok(command)
    }

    pub fn new<'a>(who: &Person, words: impl IntoIterator<Item = &'a str>, input: Option<OwnedFd>, until: Instant) -> io::Result<Self> {
        Ok(Self { child: Self::command(who, words, input)?.spawn()?, until })
    }

    /// Waits for it. An error if it had one.
    pub fn end(mut self) -> io::Result<()> {
        while self.child.try_wait()?.is_none() {
            if Instant::now() > self.until {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(1));
        }
        if self.child.wait()?.success() { Ok(()) } else { Err(io::Error::other("its owner can't do this")) }
    }
}

impl Drop for Errand {
    /// Waiting for it could take forever. If it still runs, it ends when it can.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.try_wait();
    }
}

/// What an errand reads
pub struct Reader {
    errand: Errand,
    out: ChildStdout,
}

impl Reader {
    fn start(mut command: Command, until: Instant) -> io::Result<Self> {
        let mut child = command.stdout(Stdio::piped()).spawn()?;
        let out = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(Self { errand: Errand { child, until }, out })
    }

    /// A file that somebody has handed us, read with the rights of this person
    pub fn new(who: &Person, file: OwnedFd, until: Instant) -> io::Result<Self> { Self::start(Errand::command(who, [READ], Some(file))?, until) }

    /// A file that this person can read
    pub fn of(who: &Person, path: &str, until: Instant) -> io::Result<Self> { Self::start(Errand::command(who, [READ, path], None)?, until) }

    /// `left` is how much more there may be. It can grow while we read it.
    pub fn copy(mut self, to: &mut File, left: &mut u64) -> io::Result<()> {
        let mut room = vec![0; 1 << 16];
        loop {
            let count = self.read(&mut room)?;
            if count == 0 {
                return self.errand.end();
            }
            *left = left.checked_sub(count as u64).ok_or_else(|| io::Error::other("these files are too large"))?;
            to.write_all(&room[..count])?;
        }
    }
}

impl Read for Reader {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        let left = self.errand.until.saturating_duration_since(Instant::now());
        let time = Timespec::try_from(left).map_err(io::Error::other)?;
        if rustix::event::poll(&mut [PollFd::new(&self.out, PollFlags::IN)], Some(&time))? == 0 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.out.read(room)
    }
}

/// The other program
pub fn errand(mut words: impl Iterator<Item = String>) -> io::Result<()> {
    let input = || Ok::<_, io::Error>(File::from(io::stdin().as_fd().try_clone_to_owned()?));
    match (words.next().as_deref(), words.next(), words.next()) {
        (Some(READ), path, None) => {
            // A pipe would have us wait until somebody writes into it.
            let mut file = path.map_or_else(input, |p| File::options().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY).open(p))?;
            if !file.metadata()?.is_file() {
                return Err(io::Error::other("this is no usual file"));
            }
            let mut out = io::stdout().lock();
            io::copy(&mut file, &mut out)?;
            out.flush()
        }
        (Some(WRITE), Some(folder), Some(name)) => {
            fs::create_dir_all(&folder)?;
            // People can have links wherever they want.
            let folder = Folder(open(&*folder, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty())?);
            folder.add(&name, 0o644, |to| io::copy(&mut input()?, to).map(drop))
        }
        (Some(REMOVE), first, second) => first.into_iter().chain(second).chain(words).try_for_each(fs::remove_file),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

/// Whether somebody has handed us a usual file that we can read. Others can hold us up for good.
pub fn is_readable_file(file: &OwnedFd) -> bool {
    let is_file = rustix::fs::fstat(file).is_ok_and(|s| FileType::from_raw_mode(s.st_mode) == FileType::RegularFile);
    is_file && rustix::fs::fcntl_getfl(file).is_ok_and(|f| !f.contains(OFlags::PATH) && f & OFlags::ACCMODE != OFlags::WRONLY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, symlink};
    use std::path::PathBuf;

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let place = std::env::temp_dir().join(format!("root-helpers-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&place);
            fs::create_dir(&place).unwrap();
            Self(place)
        }

        fn folder(&self) -> Folder { Folder::open(&self.0).unwrap() }
    }

    impl Drop for Place {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn names() {
        assert!(["a", "...", "a..b", ".a", "ä b", &"x".repeat(255)].into_iter().all(is_name));
        assert!(["", ".", "..", "a/b", "/", "a\0", &"x".repeat(256)].into_iter().all(|n| !is_name(n)));
    }

    #[test]
    fn links_lead_nowhere() {
        let (place, outside) = (Place::new("links"), Place::new("outside"));
        fs::write(outside.0.join("file"), "theirs").unwrap();
        for name in ["one", "two", "three"] {
            symlink(&outside.0, place.0.join(name)).unwrap();
        }
        symlink(outside.0.join("file"), place.0.join("file")).unwrap();
        let folder = place.folder();
        assert!(Folder::open(&place.0.join("one")).is_err());
        assert!(folder.inside("one").is_err() && folder.make("one").is_err() && folder.create("file", 0o644).is_err());
        folder.write("file", 0o644, b"ours").unwrap();
        folder.remove("two").unwrap();
        folder.make("deep").unwrap();
        symlink(&outside.0, place.0.join("deep/link")).unwrap();
        folder.remove("deep").unwrap();
        folder.make("new").unwrap();
        folder.swap("new", "three").unwrap();
        folder.remove("new").unwrap();
        assert_eq!(fs::read(outside.0.join("file")).unwrap(), b"theirs");
        assert_eq!(fs::read_dir(&outside.0).unwrap().count(), 1);
        let mut left: Vec<_> = fs::read_dir(&place.0).unwrap().map(|f| f.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["file", "one", "three"]);
        assert!(place.0.join("three").symlink_metadata().unwrap().is_dir());
        let file = place.0.join("file").symlink_metadata().unwrap();
        assert_eq!((file.is_file(), file.mode() & 0o7777, file.len()), (true, 0o644, 4));
    }

    #[test]
    fn whole_trees() {
        let place = Place::new("trees");
        let folder = place.folder();
        let mut inner = folder.make("a").unwrap();
        for name in ["b", "c", "d"] {
            inner.write("file", 0o600, b"x").unwrap();
            inner = inner.make(name).unwrap();
        }
        assert!(folder.has("a") && !folder.has("b"));
        folder.remove("a").unwrap();
        folder.remove("a").unwrap();
        assert_eq!(fs::read_dir(&place.0).unwrap().count(), 0);
    }

    #[test]
    fn swapping_with_nothing() {
        let place = Place::new("swap");
        let folder = place.folder();
        folder.make("new").unwrap();
        folder.swap("new", "old").unwrap();
        assert!(folder.has("old") && !folder.has("new") && folder.swap("new", "other").is_err());
    }

    #[test]
    fn what_can_be_read() {
        let place = Place::new("readable");
        let file = place.0.join("file");
        fs::write(&file, "x").unwrap();
        assert!(is_readable_file(&File::open(&file).unwrap().into()));
        assert!(!is_readable_file(&File::options().write(true).open(&file).unwrap().into()));
        assert!(!is_readable_file(&File::open(&place.0).unwrap().into()));
        assert!(!is_readable_file(&File::open("/dev/zero").unwrap().into()));
        assert!(!is_readable_file(&open(&file, OFlags::PATH, Mode::empty()).unwrap()));
    }

    #[test]
    fn nothing_with_the_rights_of_root() {
        let mut who = Person::find("root").unwrap();
        assert!(with_rights_of(&who, || Ok(())).is_err());
        who.user = 1000;
        assert!(with_rights_of(&who, || Ok(())).is_err());
    }
}
