// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's program for the files that need its libraries. They are large, in C and C++, and now and then one of them can be
//! taken over by a file. So it gets a cell for a few files, and an index of its own with nothing else in it. What it has
//! written there, our reader reads, and only then does it come into the real one.
use super::Orders;
use super::sandbox::Cell;
use super::talk::Patience;
use crate::disk::Disk;
use crate::index::{Edit, File, Id};
use crate::reader;
use crate::store::Store;
use anyhow::{Context, Result, ensure};
use rustix::fd::AsFd;
use saphirre_kde::config::Config;
use saphirre_kde::mime::data_folders;
use std::collections::BTreeSet;
use std::fs::{self, DirBuilder};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Duration;

const PROGRAM: &str = "/usr/lib/kf6/baloo_file_extractor";
/// KDE's readers, and where more of them could be
const PLUGINS: &str = "/usr/lib/qt6/plugins/kf6/kfilemetadata";
const MORE: &str = "/usr/lib/libexec/kf6/kfilemetadata/externalextractors";
const KNOWN: [&str; 18] = [
    "appimageextractor", "csvextractor", "epubextractor", "exiv2extractor", "fb2extractor", "ffmpegextractor", "krita", "mobiextractor", "odfextractor", "office2007extractor",
    "officeextractor", "plaintextextractor", "pngextractor", "poextractor", "popplerextractor", "postscriptdscextractor", "taglibextractor", "xmlextractor",
];
/// KDE reads documents of old versions of Office with these, if somebody has installed them.
const OFFICE_TOOLS: [&str; 3] = ["/usr/bin/catdoc", "/usr/bin/xls2csv", "/usr/bin/catppt"];

/// How long it may work on one file, and how long we wait for that on a busy computer. Small files don't take long, so when
/// they do, there is no end to it.
const WORK: Duration = Duration::from_mins(5);
fn work_for(size: u64) -> Duration { Duration::from_secs(60 + (size >> 20) * 60).min(WORK) }
const WAIT: Duration = Duration::from_mins(30);
/// Of these, KDE's libraries tell everybody that they can't reach them. In the cell that's as it should be, and nobody has
/// to read it, least of all in a terminal with `balooctl6 index`. The one of Solid about devices has no name of its own.
const QUIET: &str = "default.warning=false;kf.solid.backends.fstab.warning=false;kf.solid.backends.udisks2.warning=false";
const MEMORY: u64 = 2 << 30;
const ROOM: u64 = 512 << 20;
/// No message is longer.
const MOST: usize = 1 << 20;
const FOLDER: &str = "saphirre-extractor-";

/// Whether the system has just KDE's own readers. Then we know which one reads what.
pub fn is_usual() -> bool {
    let names = |folder: &str| fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
    let there: BTreeSet<String> = names(PLUGINS).into_iter().filter(|n| n.ends_with(".so")).collect();
    there == KNOWN.iter().map(|k| format!("kfilemetadata_{k}.so")).collect() && names(MORE).is_empty()
}

/// Which other programs KDE's one may start
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tools {
    None,
    Office,
    /// Nobody knows what somebody else's readers need.
    All,
}

impl Tools {
    pub fn all(is_usual: bool) -> &'static [Self] { if is_usual { &[Self::None, Self::Office] } else { &[Self::All] } }

    fn programs(self) -> Vec<PathBuf> {
        let office = || OFFICE_TOOLS.iter().map(PathBuf::from).filter(|t| t.exists()).collect();
        match self {
            Self::None => Vec::new(),
            Self::Office => office(),
            Self::All if fs::read_dir(MORE).is_ok_and(|mut f| f.next().is_some()) => vec!["/usr".into()],
            Self::All => office(),
        }
    }
}

/// A folder that nobody else can look into, and that's gone afterwards
struct Room(PathBuf);

impl Drop for Room {
    fn drop(&mut self) { _ = fs::remove_dir_all(&self.0); }
}

impl Room {
    fn new() -> io::Result<Self> {
        let folder = std::env::var_os("XDG_RUNTIME_DIR").filter(|f| !f.is_empty()).map_or_else(std::env::temp_dir, PathBuf::from);
        // What is left of one that couldn't clean up
        for old in fs::read_dir(&folder)?.flatten() {
            let owner = old.file_name().to_str().and_then(|n| n.strip_prefix(FOLDER)?.parse::<u32>().ok());
            if owner.is_some_and(|id| id == std::process::id() || !Path::new("/proc").join(id.to_string()).exists()) {
                _ = fs::remove_dir_all(old.path());
            }
        }
        let room = folder.join(format!("{FOLDER}{}", std::process::id()));
        // An error if somebody else has made it.
        DirBuilder::new().mode(0o700).create(&room)?;
        Ok(Self(room))
    }
}

pub struct Round {
    child: Child,
    orders: ChildStdin,
    news: ChildStdout,
    bytes: Vec<u8>,
    patience: Patience,
    room: Room,
}

impl Drop for Round {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
    }
}

impl Round {
    /// Lets it begin with these files. Also says what is missing in its cell.
    pub fn start(disk: &Disk, files: &[(Id, &str)], is_busy: bool, tools: Tools) -> Result<(Self, Option<&'static str>)> {
        let room = Room::new().context("no room")?;
        let store = Store::open(&room.0)?;
        let mut edit = Edit::new(store.change()?);
        let mut folders = BTreeSet::new();
        for (id, path) in files {
            let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
            folders.insert(if folder.is_empty() { "/" } else { folder });
            let parent = if folder.is_empty() { 0 } else { disk.id_of(folder.as_bytes()).unwrap_or(0) };
            edit.add(&File { id: *id, parent, path: (*path).into(), is_unread: true, ..File::default() }, &|path| disk.id_of(path))?;
        }
        edit.commit()?;
        drop(store);
        // Whether a file belongs into the index, we have decided already. It needs none of the user's settings for that.
        fs::create_dir(room.0.join("config"))?;
        let mut settings = Config::at("baloofilerc", room.0.join("config"), Vec::new(), false);
        let folders: Vec<String> = folders.into_iter().map(Into::into).collect();
        settings.set("General", "folders", &folders);
        settings.set("General", "index hidden folders", &true);
        settings.set("General", "exclude filters version", &i32::MAX);
        for list in ["exclude folders", "exclude mimetypes"] {
            settings.set("General", list, &Vec::<String>::new());
        }
        // Without any ending on this list, KDE's leaves out everything with a dot at the end. No file has this one.
        settings.set("General", "exclude filters", &vec!["*./".to_owned()]);
        settings.save()?;

        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let own = |name: &str| text(room.0.join(name));
        let mut read: Vec<PathBuf> = ["/usr", "/etc", "/sys/devices/system/cpu", "/dev/null", "/dev/urandom"].map(Into::into).into();
        read.extend(data_folders().into_iter().map(|f| f.join("mime")));
        read.extend(files.iter().map(|(_, path)| path.into()));
        // Later rules win, so these go in front of somebody's own.
        let quiet = std::env::var("QT_LOGGING_RULES").map_or_else(|_| QUIET.into(), |more| format!("{QUIET};{more}"));
        let variables = [
            ("BALOO_DB_PATH", text(room.0.clone())), ("XDG_CONFIG_HOME", own("config")), ("XDG_CACHE_HOME", own("cache")), ("XDG_STATE_HOME", own("state")),
            ("XDG_RUNTIME_DIR", text(room.0.clone())), ("TMPDIR", text(room.0.clone())), ("QT_QPA_PLATFORM", "offscreen".into()), ("QT_LOGGING_RULES", quiet),
        ].map(|(name, value)| (name.to_owned(), value));
        let cell = Cell { program: PROGRAM.into(), read, write: vec![room.0.clone()], helpers: tools.programs(), variables: variables.into(), memory: MEMORY, room: ROOM };
        let (walls, door) = cell.door()?;
        let mut command = Command::new(PROGRAM);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        // SAFETY: It only makes calls to the kernel, and needs no memory.
        unsafe { command.pre_exec(door) };
        let mut child = command.spawn().context(PROGRAM)?;
        let (orders, news) = child.stdin.take().zip(child.stdout.take()).context("no pipes")?;
        let patience = Patience::new(child.id(), WORK, WAIT);
        let mut round = Self { child, orders, news, bytes: Vec::new(), patience, room };
        round.set_busy(is_busy);
        let mut order = vec![b'B'];
        order.extend(u32::try_from(files.len())?.to_be_bytes());
        files.iter().for_each(|(id, _)| order.extend(id.to_be_bytes()));
        // If it's gone, we hear of that when we read.
        _ = round.orders.write_all(&order);
        Ok((round, walls.complaint()))
    }

    pub fn set_busy(&mut self, is_busy: bool) { _ = self.orders.write_all(if is_busy { b"S" } else { b"F" }); }

    /// The next thing that it says, and about which file. Nothing if it's gone, and no word if something else has happened.
    pub fn next(&mut self, orders: &mut Orders) -> Result<Option<(Option<u8>, String)>> {
        if let Some((what, path)) = reader::message(&mut self.bytes) {
            let work = if what == b'S' { fs::metadata(&path).map_or(WORK, |m| work_for(m.len())) } else { WORK };
            self.patience = Patience::new(self.child.id(), work, WAIT);
            return Ok(Some((Some(what), path)));
        }
        if let Err(e) = self.patience.check() {
            eprintln!("KDE's reader: {e:#}");
            return Ok(None);
        }
        let is_ready = orders.hear(Some(self.news.as_fd()), Some(Duration::from_secs(5)))?;
        if is_ready {
            let mut buffer = [0; 4096];
            let size = self.news.read(&mut buffer)?;
            self.bytes.extend(&buffer[..size]);
            if size == 0 || self.bytes.len() > MOST {
                return Ok(None);
            }
        }
        Ok(Some((None, String::new())))
    }

    /// Ends it, and gives back what it has written.
    pub fn end(mut self) -> Result<fs::File> {
        self.child.kill()?;
        self.child.wait()?;
        let file = fs::File::options().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(self.room.0.join("index"))?;
        ensure!(file.metadata()?.is_file(), "its index is no file");
        Ok(file)
    }
}
