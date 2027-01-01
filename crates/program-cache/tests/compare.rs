// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's `kbuildsycoca6 --noincremental` next to ours, with made-up programs, menus and kinds of files, and with those of
//! the system. Every byte of the file has to be the same, except the time when it was written. Only for
//! tests/services/compare.sh.
//!
//! Different on purpose:
//! - The order in KDE's tables is another one each time. Here, a small library gives KDE's program the order of ours.
//! - Ours always reads everything. Without `--noincremental`, KDE's keeps programs whose `TryExec` has gone.
//! - A menu that takes in itself, also over a missing file in `applications-merged`, fills the memory with KDE's. Ours leaves
//!   it out inside itself, and takes no more than 500 files.
//! - If a menu and one inside it name the same old folder, KDE's uses a menu that it has deleted, and mostly never ends. The
//!   small library makes that certain. With ours, both have what is in the folder.
//! - There are no more than 8000 menus, 4000 of them old folders, 200 menus inside each other, 4096 bytes in the path of a menu, eight
//!   megabytes of layouts, and four megabytes in an entry. Pipes and devices count as broken files, KDE's waits for them.
//! - What ours leaves to KDE's program: languages with more than one alphabet, menus with rules of their own, in other
//!   letters or with odd names of elements, and kinds of files for which nobody has called `update-mime-database`.
//! - `--menutest` also says where the file of each program is. With KDE's, nothing comes after the last tabulator.
//! - Complaints about broken files are in other words.
use anyhow::{Context, Result, ensure};
use rustix::process::{Pid, Resource, Rlimit, prlimit};
use saphirre_kde::testing::{Random, World, limit};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

#[path = "compare/made.rs"]
mod made;
#[path = "compare/real.rs"]
mod real;
#[path = "compare/trees.rs"]
mod trees;
#[path = "../src/xml.rs"]
#[allow(dead_code)]
mod xml;

const PROGRAMS: [&str; 2] = ["/usr/bin/kbuildsycoca6", "/work/target/release/saphirre-program-cache"];
/// Gives KDE's tables the same order as ours.
const ORDER: &str = "/tmp/order.so";
/// Asks KDE's library about everything that is in the file.
const READER: &str = "/tmp/reader";
/// The same for both of them. Only the cache is new each time.
const GIVEN: [&str; 6] = ["home", "config", "system", "data", "more", "much"];

#[derive(Clone, Debug)]
enum What {
    Text(Vec<u8>),
    Link(String),
    /// Nobody writes into it, and whoever reads it waits.
    Pipe,
    /// A file that nobody may read
    Locked,
}

#[derive(Clone, Default)]
struct Case {
    files: Vec<(String, What)>,
    arguments: Vec<OsString>,
    variables: Vec<(&'static str, String)>,
}

#[derive(Default, PartialEq)]
struct Seen {
    /// Below zero is a crash. Nothing if it had to be stopped.
    code: Option<i32>,
    out: String,
    files: BTreeMap<PathBuf, (u32, Vec<u8>)>,
}

struct Stage {
    world: World,
    patience: Duration,
    /// How often ours has left the work to KDE's program. Those cases compare nothing, so there must be few of them.
    left: AtomicU32,
}

/// A program for the test, made from C++ with KDE's library
fn build(source: &str, to: &str, options: &str) {
    let file = format!("{to}.cpp");
    fs::write(&file, source).expect("source");
    let line = format!("g++ -std=c++20 -O1 -fPIC -I/usr/include/KF6/KService -I/usr/include/KF6/KConfigCore -I/usr/include/KF6/KCoreAddons -I/usr/include/KF6/KConfig {options} $(pkg-config --cflags Qt6Core) {file} -o {to} -lKF6Service -lKF6ConfigCore -lKF6CoreAddons $(pkg-config --libs Qt6Core)");
    assert!(Command::new("sh").args(["-c", &line]).status().expect("no compiler").success(), "{to}");
}

impl Stage {
    fn new() -> Result<Self> {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            limit(Duration::from_secs(1500));
            // Without them, Qt complains.
            for place in ["de_DE", "de_AT", "en_US", "en_GB", "fr_FR", "pt_BR", "zh_TW"] {
                let _ = Command::new("localedef").args(["-i", place, "-f", "UTF-8", &format!("{place}.UTF-8")]).output();
            }
            build(include_str!("compare/order.cpp"), ORDER, "-shared");
            build(include_str!("compare/reader.cpp"), READER, "");
        });
        Ok(Self { world: World::new("UTC")?, patience: Duration::from_secs(30), left: AtomicU32::new(0) })
    }

    fn prepare(&self, case: &Case) -> Result<()> {
        let root = &self.world.folder;
        for name in GIVEN {
            _ = fs::remove_dir_all(root.join(name));
            fs::create_dir(root.join(name))?;
        }
        let here = root.to_str().context("a strange folder")?;
        for (name, what) in &case.files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().context("no folder")?)?;
            _ = fs::remove_file(&path);
            match what {
                What::Text(bytes) => fs::write(&path, with(bytes, here))?,
                What::Link(to) => symlink(to.replace('@', here), &path)?,
                What::Pipe => ensure!(Command::new("mkfifo").arg(&path).status()?.success()),
                What::Locked => {
                    fs::write(&path, "[Desktop Entry]\n")?;
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o0))?;
                }
            }
        }
        for folder in ["data", "more", "much"].map(|f| root.join(f).join("mime")) {
            if folder.join("packages").exists() {
                ensure!(Command::new("update-mime-database").env("PKGSYSTEM_ENABLE_FSYNC", "0").arg(&folder).stdout(Stdio::null()).stderr(Stdio::null()).status()?.success());
            }
        }
        Ok(())
    }

    fn command(&self, program: &str, case: &Case) -> Command {
        let (mut c, folder) = (self.world.command(program), self.world.folder.display().to_string());
        c.env_remove("LD_PRELOAD").env_remove("LC_ALL").env_remove("LANGUAGE").env("LANG", "C.UTF-8").env("QT_QPA_PLATFORM", "offscreen").env("HOME", format!("{folder}/home"));
        c.env("XDG_CONFIG_HOME", format!("{folder}/config")).env("XDG_CONFIG_DIRS", format!("{folder}/system")).env("XDG_DATA_HOME", format!("{folder}/data")).env("XDG_DATA_DIRS", format!("{folder}/more:{folder}/much")).env("XDG_CACHE_HOME", format!("{folder}/cache"));
        c.args(&case.arguments).envs(case.variables.iter().map(|(k, v)| (k, v.replace('@', &folder)))).current_dir(self.world.folder.join("home")).stdin(Stdio::null());
        c
    }

    /// Runs it with an empty cache.
    fn run(&self, side: usize, case: &Case) -> Result<Seen> {
        for folder in ["cache", "home/.qttest/cache"] {
            _ = fs::remove_dir_all(self.world.folder.join(folder));
        }
        fs::create_dir(self.world.folder.join("cache"))?;
        let mut case = case.clone();
        if side == 0 {
            case.arguments.insert(0, "--noincremental".into());
            case.variables.push(("LD_PRELOAD", ORDER.into()));
        }
        let mut command = self.command(PROGRAMS[side], &case);
        command.arg0("kbuildsycoca6");
        let mut seen = self.finish(command)?;
        if side == 1 && self.complaints().contains("left to KDE's") {
            self.left.fetch_add(1, Ordering::Relaxed);
        }
        if side == 1 && case.arguments.iter().any(|a| a == "--menutest") {
            let short: Vec<_> = seen.out.lines().map(|l| l.rsplit_once('\t').filter(|(_, file)| Path::new(file).is_absolute() && Path::new(file).exists()).map_or(l.into(), |(l, _)| format!("{l}\t"))).collect();
            seen.out = short.iter().map(|l| format!("{l}\n")).collect();
        }
        Ok(seen)
    }

    fn finish(&self, mut command: Command) -> Result<Seen> {
        let root = &self.world.folder;
        let out = root.join("out");
        let mut child = command.stdout(File::create(&out)?).stderr(File::create(root.join("err"))?).spawn()?;
        // A mistake must not fill the memory of the whole computer.
        let most = Some(3 << 30);
        _ = prlimit(Some(Pid::from_child(&child)), Resource::As, Rlimit { current: most, maximum: most });
        let start = Instant::now();
        let code = loop {
            if let Some(status) = child.try_wait()? {
                break status.code().or_else(|| status.signal().map(|s| -s));
            } else if start.elapsed() > self.patience {
                child.kill()?;
                child.wait()?;
                break None;
            }
            thread::sleep(Duration::from_micros(500));
        };
        let mut files = BTreeMap::new();
        for name in ["cache", "home/.qttest"] {
            if root.join(name).exists() {
                look(root, Path::new(name), &mut files)?;
            }
        }
        Ok(Seen { code, out: String::from_utf8_lossy(&fs::read(out)?).into_owned(), files })
    }

    /// Whether a menu names the folder of the test itself. The time of its last change is in the file then, and a test changes it.
    fn is_inside_out(&self, seen: &Seen) -> bool {
        let name: Vec<u8> = self.world.folder.to_string_lossy().encode_utf16().flat_map(u16::to_be_bytes).collect();
        let name = [&(name.len() as u32).to_be_bytes(), &*name].concat();
        seen.files.iter().filter(|(f, _)| f.to_string_lossy().contains("ksycoca")).any(|(_, (_, bytes))| bytes.windows(name.len()).any(|w| w == name))
    }

    fn complaints(&self) -> String { fs::read_to_string(self.world.folder.join("err")).unwrap_or_default() }

    fn both(&self, case: &Case) -> Result<[Seen; 2]> {
        self.prepare(case)?;
        Ok([self.run(0, case)?, self.run(1, case)?])
    }
}

/// `@` is the folder of the test.
fn with(bytes: &[u8], here: &str) -> Vec<u8> { bytes.split(|b| *b == b'@').collect::<Vec<_>>().join(here.as_bytes()) }

fn look(root: &Path, name: &Path, all: &mut BTreeMap<PathBuf, (u32, Vec<u8>)>) -> Result<()> {
    let path = root.join(name);
    let about = fs::symlink_metadata(&path)?;
    let bytes = if about.is_file() { fs::read(&path)? } else { Vec::new() };
    all.insert(name.into(), (about.permissions().mode(), if ["ksycoca", "own/file"].iter().any(|n| name.to_string_lossy().contains(n)) { without_time(bytes) } else { bytes }));
    if about.is_dir() {
        for entry in fs::read_dir(&path)? {
            look(root, &name.join(entry?.file_name()), all)?;
        }
    }
    Ok(())
}

/// The time when it was written comes after the numbers of the parts and the folders.
fn without_time(mut bytes: Vec<u8>) -> Vec<u8> {
    let length = bytes.get(40..44).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if let Some(time) = bytes.get_mut(44 + length..52 + length) {
        time.fill(0);
    }
    bytes
}

fn shown(bytes: &[u8]) -> String { bytes.escape_ascii().to_string().replace("\\n", "\n") }

/// What both have around the first byte that isn't the same
fn differ([theirs, mine]: [&[u8]; 2]) -> String {
    let at = theirs.iter().zip(mine).take_while(|(a, b)| a == b).count();
    let part = |bytes: &[u8]| {
        let part = &bytes[at.saturating_sub(120).min(bytes.len())..(at + 120).min(bytes.len())];
        part.iter().map(|b| if (32..127).contains(b) { char::from(*b).to_string() } else if *b == 0 { "\u{b7}".into() } else { format!("<{b:x}>") }).collect::<String>()
    };
    format!("{} and {} bytes, different at {at}\n  KDE: {}\n  ours: {}\n", theirs.len(), mine.len(), part(theirs), part(mine))
}

fn describe(case: &Case, [theirs, mine]: &[Seen; 2]) -> String {
    let mut out = format!("\n=== {:?} {:?}\n", case.arguments, case.variables);
    case.files.iter().for_each(|(name, what)| out += &format!("--- {name}: {}\n", if let What::Text(bytes) = what { shown(bytes) } else { format!("{what:?}") }));
    for (side, seen) in [("KDE", theirs), ("ours", mine)] {
        out += &format!("+++ {side}: {:?} {:?}\n", seen.code, seen.out);
    }
    let names: std::collections::BTreeSet<_> = theirs.files.keys().chain(mine.files.keys()).collect();
    for name in names {
        match (theirs.files.get(name), mine.files.get(name)) {
            (Some(t), Some(m)) if t != m => out += &format!("+++ {} {:o} {:o}: {}", name.display(), t.0, m.0, differ([&t.1, &m.1])),
            (t, m) if t.is_none() || m.is_none() => out += &format!("+++ only {}: {}\n", if t.is_some() { "KDE" } else { "ours" }, name.display()),
            _ => {}
        }
    }
    out
}

/// All cases with a little less in them
fn less(case: &Case) -> Vec<Case> {
    let mut all = Vec::new();
    let mut without = |change: &dyn Fn(&mut Case)| {
        let mut new = case.clone();
        change(&mut new);
        all.push(new);
    };
    (0..case.files.len()).for_each(|n| without(&|c| _ = c.files.remove(n)));
    (0..case.variables.len()).filter(|n| case.variables[*n].0 != "LD_PRELOAD").for_each(|n| without(&|c| _ = c.variables.remove(n)));
    (0..case.arguments.len()).for_each(|n| without(&|c| _ = c.arguments.remove(n)));
    for (n, (_, what)) in case.files.iter().enumerate() {
        let What::Text(bytes) = what else { continue };
        let lines: Vec<_> = bytes.split_inclusive(|b| *b == b'\n').collect();
        if lines.len() < 60 {
            (0..lines.len()).for_each(|l| without(&|c| c.files[n].1 = What::Text([&lines[..l], &lines[l + 1..]].concat().concat())));
        }
    }
    all
}

fn seed() -> u64 { std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1) }

fn compare(rounds: u64, make: impl Fn(&mut Random) -> Case + Sync, good: impl Fn(&Seen) -> usize + Sync) -> Result<usize> {
    let [bad, done, goods, crashes, left] = [0; 5].map(AtomicU32::new);
    let is_first = std::env::var_os("FIRST").is_some();
    let work = |thread: u64| -> Result<()> {
        let (stage, mut r) = (Stage::new()?, Random(seed() * 7919 + thread * 977 + 13));
        for _ in 0..rounds {
            // For planted mistakes: one difference is enough.
            if is_first && bad.load(Ordering::Relaxed) > 0 {
                break;
            }
            let mut case = make(&mut r);
            let mut seen = stage.both(&case)?;
            goods.fetch_add(good(&seen[1]) as u32, Ordering::Relaxed);
            done.fetch_add(1, Ordering::Relaxed);
            // With some menus, KDE's ends with a crash, or only when the name of a folder is too long. Ours has to know what to do.
            let (is_bad, says) = (seen[0].code.is_none_or(|c| c < 0), stage.complaints());
            if is_bad && says.contains("left to KDE's") || (is_bad || says.contains("takes in itself")) && seen[1].code == Some(0) {
                if crashes.fetch_add(1, Ordering::Relaxed) == 0 {
                    println!("KDE's ends with {:?}: {}", seen[0].code, describe(&case, &seen).chars().take(9000).collect::<String>());
                }
                continue;
            }
            if seen[0] == seen[1] || stage.is_inside_out(&seen[1]) || bad.fetch_add(1, Ordering::Relaxed) > 5 {
                continue;
            }
            if is_first {
                println!("{}", describe(&case, &seen).chars().rev().take(700).collect::<Vec<_>>().into_iter().rev().collect::<String>());
                break;
            }
            // The smallest case is easier to read.
            let start = Instant::now();
            'smaller: loop {
                for new in less(&case) {
                    if start.elapsed() > Duration::from_secs(60) {
                        break 'smaller;
                    }
                    let now = stage.both(&new)?;
                    if now[0] != now[1] && now[0].code == Some(0) {
                        (case, seen) = (new, now);
                        continue 'smaller;
                    }
                }
                break;
            }
            println!("{}", describe(&case, &seen).chars().take(40_000).collect::<String>());
        }
        left.fetch_add(stage.left.into_inner(), Ordering::Relaxed);
        Ok(())
    };
    thread::scope(|scope| {
        let threads: Vec<_> = (0..4).map(|i| scope.spawn({ let work = &work; move || work(i + 1) })).collect();
        threads.into_iter().try_for_each(|t| t.join().expect("a thread failed"))
    })?;
    let [bad, done, goods, crashes, left] = [bad, done, goods, crashes, left].map(AtomicU32::into_inner);
    println!("{done} cases: {bad} differ, KDE's crashed {crashes} times, and {left} are left to it");
    ensure!(bad == 0 && crashes * 12 < done && (is_first || left * 8 < done));
    Ok(goods as usize)
}