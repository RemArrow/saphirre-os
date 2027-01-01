// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's `kconf_update` next to ours, with made-up updates and with those of the system. Only for tests/services/compare.sh.
//!
//! Different on purpose:
//! - KDE's writes down that the last update of one file was also done for the next file.
//! - A script that reads something finds an end at once. With KDE's it waits for a minute, and then counts as not done.
//! - If a script hangs, everything that it has started ends with it, and all of them together have 100 seconds.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World, limit};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};
use zbus::blocking::Connection;

const PROGRAMS: [&str; 2] = ["/usr/lib/kf6/kconf_update", "/work/target/release/saphirre-settings-update"];
const DONE: &str = "config/kconf_updaterc";
/// These are there for both, so that they were made at the same time. Everything else is new for each of them.
const DATA: [&str; 3] = ["data", "more", "test"];
const OWN: [&str; 4] = ["config", "home", "state", "cache"];

/// A file, and what it may do
type Given = (String, Vec<u8>, u32);

#[derive(Clone, Default)]
struct Case {
    data: Vec<Given>,
    /// `@made` and `@changed` stand for the times of a file: `@made:more/kconf_update/a.upd@`
    own: Vec<Given>,
    arguments: Vec<OsString>,
    variables: Vec<(&'static str, String)>,
}

#[derive(Default, PartialEq)]
struct Seen {
    /// Below zero is a crash. Nothing if it had to be stopped.
    code: Option<i32>,
    out: String,
    complaints: String,
    files: BTreeMap<PathBuf, (u32, Vec<u8>)>,
    said: Vec<String>,
}

struct Stage {
    world: World,
    ears: [Child; 2],
    mouths: [Connection; 2],
    patience: Duration,
}

impl Drop for Stage {
    fn drop(&mut self) {
        for ear in &mut self.ears {
            _ = ear.kill();
            _ = ear.wait();
        }
    }
}

fn write(root: &Path, files: &[Given]) -> Result<()> {
    for (name, bytes, mode) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().context("no folder")?)?;
        fs::write(&path, bytes)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(*mode))?;
    }
    Ok(())
}

impl Stage {
    fn new() -> Result<Self> {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            limit(Duration::from_secs(1500));
            let _ = Command::new("localedef").args(["-i", "de_DE", "-f", "UTF-8", "de_DE.UTF-8"]).output();
            // A program that is found by its name alone
            fs::write("/usr/bin/found-by-name", SCRIPT).expect("script");
            fs::set_permissions("/usr/bin/found-by-name", fs::Permissions::from_mode(0o755)).expect("script");
        });
        let world = World::new("UTC")?;
        let ear = |address: &str, to: &str| Command::new("dbus-monitor").args(["--address", address]).stdout(File::create(world.folder.join(to))?).stderr(Stdio::null()).spawn();
        let ears = [ear(&world.session.address, "said-0")?, ear(&world.system.address, "said-1")?];
        let mouths = [world.session.connect()?, world.system.connect()?];
        Ok(Self { world, ears, mouths, patience: Duration::from_secs(30) })
    }

    fn prepare(&self, case: &Case) -> Result<()> {
        for name in DATA {
            _ = fs::remove_dir_all(self.world.folder.join(name));
            fs::create_dir(self.world.folder.join(name))?;
        }
        write(&self.world.folder, &case.data)?;
        for (n, (name, ..)) in case.data.iter().enumerate() {
            let time = UNIX_EPOCH + Duration::from_secs(1_700_000_000 + n as u64 * 1000) + Duration::from_millis(700);
            File::options().read(true).open(self.world.folder.join(name))?.set_modified(time)?;
        }
        Ok(())
    }

    /// Puts in the times.
    fn filled(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for (n, part) in bytes.split(|b| *b == b'@').enumerate() {
            match std::str::from_utf8(part).ok().and_then(|p| p.split_once(':')).filter(|_| n % 2 == 1) {
                Some((what, file)) => {
                    let about = fs::metadata(self.world.folder.join(file))?;
                    let time = if what == "made" { about.created()?.duration_since(UNIX_EPOCH)?.as_secs() as i64 } else { about.mtime() };
                    out.extend(time.to_string().bytes());
                }
                None => out.extend(part),
            }
        }
        Ok(out)
    }

    fn command(&self, program: &str, case: &Case) -> Command {
        let (mut c, folder) = (self.world.command(program), self.world.folder.display());
        c.arg0("kconf_update").env_remove("LD_PRELOAD").env("QT_QPA_PLATFORM", "offscreen").env("XDG_DATA_HOME", format!("{folder}/data")).env("XDG_DATA_DIRS", format!("{folder}/more")).env("XDG_CACHE_HOME", format!("{folder}/cache"));
        c.args(&case.arguments).envs(case.variables.iter().map(|(k, v)| (k, v))).current_dir(self.world.folder.join("more")).stdin(Stdio::null());
        c
    }

    fn run(&self, program: &str, case: &Case) -> Result<Seen> {
        let root = &self.world.folder;
        for name in OWN {
            _ = fs::remove_dir_all(root.join(name));
            fs::create_dir(root.join(name))?;
        }
        fs::create_dir(root.join("home/.qttest"))?;
        symlink(root.join("test"), root.join("home/.qttest/share"))?;
        write(root, &case.own.iter().map(|(n, b, m)| Ok((n.clone(), self.filled(b)?, *m))).collect::<Result<Vec<_>>>()?)?;
        let begin = self.said()?.len();
        let [out, err] = ["out", "err"].map(|f| root.join(f));
        let mut child = self.command(program, case).stdout(File::create(&out)?).stderr(File::create(&err)?).spawn()?;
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
        OWN.iter().try_for_each(|name| look(root, Path::new(name), &mut files))?;
        let text = |file: PathBuf| -> Result<String> { Ok(String::from_utf8_lossy(&fs::read(file)?).into_owned()) };
        Ok(Seen { code, out: text(out)?, complaints: text(err)?, files, said: self.said()?.split_off(begin) })
    }

    /// What anybody has said on both buses: who for, and what about
    fn said(&self) -> Result<Vec<String>> {
        let mut all = Vec::new();
        for (n, mouth) in self.mouths.iter().enumerate() {
            // Until our own word has arrived, others may be on their way as well.
            static WORDS: AtomicU32 = AtomicU32::new(0);
            let word = format!("OwnEnd{}x", WORDS.fetch_add(1, Ordering::Relaxed));
            let (file, start) = (self.world.folder.join(format!("said-{n}")), Instant::now());
            let mut told = None::<Instant>;
            let text = loop {
                let text = fs::read_to_string(&file)?;
                if text.contains(&word) && text.ends_with('\n') {
                    break text;
                }
                // Whoever listens may not have begun.
                if told.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
                    mouth.emit_signal(None::<&str>, "/", "test.Ear", &*word, &())?;
                    told = Some(Instant::now());
                }
                ensure!(start.elapsed() < Duration::from_secs(20), "a bus is silent");
                thread::sleep(Duration::from_millis(2));
            };
            all.extend(text.lines().filter(|l| l.contains("; member=") && !l.contains("org.freedesktop.DBus") && !l.contains("member=OwnEnd")).map(|l| l.split(" -> ").last().unwrap_or_default().split(' ').filter(|w| !w.starts_with("serial=")).collect::<Vec<_>>().join(" ")));
        }
        Ok(all)
    }

    fn both(&self, case: &Case) -> Result<[Seen; 2]> {
        self.prepare(case)?;
        Ok([self.run(PROGRAMS[0], case)?, self.run(PROGRAMS[1], case)?])
    }
}

fn look(root: &Path, name: &Path, all: &mut BTreeMap<PathBuf, (u32, Vec<u8>)>) -> Result<()> {
    let path = root.join(name);
    let about = fs::symlink_metadata(&path)?;
    all.insert(name.into(), (about.permissions().mode(), if about.is_file() { fs::read(&path)? } else { Vec::new() }));
    if about.is_dir() {
        for entry in fs::read_dir(&path)? {
            look(root, &name.join(entry?.file_name()), all)?;
        }
    }
    Ok(())
}

fn shown(bytes: &[u8]) -> String { bytes.escape_ascii().to_string().replace("\\n", "\n") }

/// What is around the first letter that the other doesn't have there
fn apart<'a>(text: &'a str, other: &str) -> &'a str {
    let at = text.bytes().zip(other.bytes()).take_while(|(a, b)| a == b).count();
    let [from, to] = [at.saturating_sub(300), at + 300].map(|n| (0..=n.min(text.len())).rev().find(|n| text.is_char_boundary(*n)).unwrap_or(0));
    &text[from..to]
}

fn describe(case: &Case, [theirs, mine]: &[Seen; 2]) -> String {
    let mut out = format!("\n=== {:?} {:?}\n", case.arguments, case.variables);
    case.data.iter().chain(&case.own).filter(|(n, ..)| !n.ends_with(".sh")).for_each(|(name, bytes, mode)| out += &format!("--- {name} {mode:o}\n{}\n", shown(bytes)));
    for (side, seen, other) in [("KDE", theirs, mine), ("ours", mine, theirs)] {
        let mut others = other.said.clone();
        let said: Vec<_> = seen.said.iter().filter(|l| others.iter().position(|o| o == *l).map(|n| others.remove(n)).is_none()).collect();
        out += &format!("+++ {side}: {:?} {:?} {} things said, not by the other: {said:?}\n{}\n", seen.code, seen.out, seen.said.len(), if seen.complaints == other.complaints { "" } else { apart(&seen.complaints, &other.complaints) });
        for (name, (mode, bytes)) in seen.files.iter().filter(|(n, f)| other.files.get(*n) != Some(f)) {
            out += &format!("+++ {side}: {} {mode:o}\n{}\n", name.display(), shown(bytes));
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
    (0..case.data.len()).filter(|n| case.data[*n].0.ends_with(".upd") && !case.own.iter().any(|(_, b, _)| b.windows(case.data[*n].0.len()).any(|w| w == case.data[*n].0.as_bytes()))).for_each(|n| without(&|c| _ = c.data.remove(n)));
    (0..case.own.len()).for_each(|n| without(&|c| _ = c.own.remove(n)));
    for (n, (_, bytes, _)) in case.data.iter().enumerate().filter(|(_, (name, ..))| name.ends_with(".upd")) {
        let lines: Vec<_> = bytes.split_inclusive(|b| *b == b'\n').collect();
        (0..lines.len()).for_each(|l| without(&|c| c.data[n].1 = [&lines[..l], &lines[l + 1..]].concat().concat()));
    }
    all
}

fn compare(rounds: u64, make: impl Fn(&mut Random) -> Case + Sync, settle: impl Fn(&mut [Seen; 2]) + Sync, good: impl Fn(&Seen) -> usize + Sync) -> Result<usize> {
    let [bad, done, goods, again] = [0; 4].map(AtomicU32::new);
    let is_first = std::env::var_os("FIRST").is_some();
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let work = |thread: u64| -> Result<()> {
        let (stage, mut r) = (Stage::new()?, Random(seed * 7919 + thread * 977 + 13));
        for _ in 0..rounds {
            // For planted mistakes: one difference is enough.
            if is_first && bad.load(Ordering::Relaxed) > 0 {
                break;
            }
            let mut case = make(&mut r);
            let look = |case: &Case| -> Result<_> {
                let mut seen = stage.both(case)?;
                settle(&mut seen);
                Ok(seen)
            };
            let mut seen = look(&case)?;
            // Some of KDE's own programs end before their last words are out. That isn't always so.
            for _ in 0..4 {
                if seen[0].said == seen[1].said || (seen[0].code, &seen[0].files, &seen[0].complaints) != (seen[1].code, &seen[1].files, &seen[1].complaints) {
                    break;
                }
                again.fetch_add(1, Ordering::Relaxed);
                seen = look(&case)?;
            }
            goods.fetch_add(good(&seen[1]) as u32, Ordering::Relaxed);
            done.fetch_add(1, Ordering::Relaxed);
            if seen[0] == seen[1] || bad.fetch_add(1, Ordering::Relaxed) > 5 {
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
                    if start.elapsed() > Duration::from_secs(40) {
                        break 'smaller;
                    }
                    let now = look(&new)?;
                    if now[0] != now[1] {
                        (case, seen) = (new, now);
                        continue 'smaller;
                    }
                }
                break;
            }
            println!("{}", describe(&case, &seen).chars().take(6000).collect::<String>());
        }
        Ok(())
    };
    thread::scope(|scope| {
        let threads: Vec<_> = (0..4).map(|i| scope.spawn({ let work = &work; move || work(i + 1) })).collect();
        threads.into_iter().try_for_each(|t| t.join().expect("a thread failed"))
    })?;
    let [bad, done, goods, again] = [bad, done, goods, again].map(AtomicU32::into_inner);
    println!("{done} cases: {bad} differ. {again} times again because of lost words");
    ensure!(bad == 0);
    Ok(goods as usize)
}

/// Writes down everything that it can know, and changes a file.
const SCRIPT: &str = "#!/bin/sh\n{ echo \"ran ${0##*/} $# in $PWD\"; for a in \"$@\"; do echo \"<$a>\"; done; echo output; echo complaint >&2; } >> \"$HOME/log\"\necho nobody reads this; echo nor this >&2\nsed -i s/old/new/ \"$XDG_CONFIG_HOME/some\"\n";

fn some<T: Clone>(r: &mut Random, of: &[T], most: u64) -> Vec<T> { (0..r.below(most + 1)).map(|_| r.one(of)).collect() }

/// The names of updates begin with that of their file, so that one can see where they belong.
fn updates(r: &mut Random, file: &str) -> Vec<u8> {
    let mut lines: Vec<Vec<u8>> = vec![r.one(&["Version=6", "Version=6", "Version=6", "Version=6", "Version=6", "Version=5", " Version=6 ", "", "Version=6.0"]).into()];
    if r.below(8) == 0 {
        lines.insert(0, r.one(&["# text", "Script=good.sh,sh", "Id=early", "\u{feff}"]).into());
    }
    for _ in 0..r.below(5) {
        if r.below(12) > 0 {
            let usual = format!("{file}-{}", r.below(4));
            lines.push(format!("{}Id={}", r.one(&["", "", " \t"]), r.one(&[usual.clone(), usual.clone(), usual, format!("{file}-a, b\\"), format!("{file}-\u{fc}"), String::new()])).into());
        }
        for _ in 0..r.below(4) {
            lines.push(match r.below(12) {
                0 => r.one(&["# text", "", "File=some", "Group=a,b", "nonsense", "Id", "script=good.sh", "Options=copy", "Version=6"]).into(),
                1..=4 => format!("ScriptArguments={}", some(r, &["a", "b c", "\"d e\"", "\"\"\"f\"\"\"", "--g=\"h i\"j", "\"", "$HOME", "*", "\\", "\u{a0}", "'k l'"], 4).join(" ")).into(),
                5 => b"ScriptArguments=\xfc\xa0x".to_vec(),
                _ => {
                    let name = r.one(&["good.sh", "good.sh", "plain.sh", "bad.sh", "killed.sh", "gone.sh", "no-beginning.sh", "folder", "../kconf_update/good.sh", "found-by-name", "/usr/bin/found-by-name", "kwin-6.0-reset-active-mouse-screen", "", "own.sh", "dead-end.sh"]);
                    format!("Script={}{name}{}", r.one(&["", " "]), r.one(&["", "", "", ",sh", ",sh", ", bash ", ",/bin/sh", ",gone", ",", ",sh,x"])).into()
                }
            });
        }
    }
    let end: &[u8] = if r.below(6) == 0 { b"\r\n" } else { b"\n" };
    let mut out = lines.join(end);
    if r.below(5) > 0 {
        out.extend(end);
    }
    out
}

fn make(r: &mut Random) -> Case {
    let mut case = Case::default();
    let script = |place: &str, name: &str, more: &str, mode: u32| (format!("{place}/kconf_update/{name}"), format!("{SCRIPT}{more}\n").into_bytes(), mode);
    case.data = vec![script("more", "good.sh", "", 0o755), script("more", "plain.sh", "", 0o644), script("more", "bad.sh", "exit 3", 0o755), script("more", "killed.sh", "kill -9 $$", 0o755), script("more", "folder/x", "", 0o755), script("data", "own.sh", "", 0o755), script("test", "own.sh", "echo test >> \"$HOME/log\"", 0o755)];
    case.data.push(("more/kconf_update/no-beginning.sh".into(), SCRIPT.as_bytes()[10..].to_vec(), 0o755));
    case.data.push(("more/kconf_update/dead-end.sh".into(), format!("#!/gone\n{SCRIPT}").into(), 0o755));
    let mut done = String::from(r.one(&["", "", "", "autoUpdateDisabled=false\n", "autoUpdateDisabled=true\n", "updateInfoAdded=true\n"]));
    let mut names = vec!["a.upd", "B.upd", "c.UPD", "d.txt", "\u{fc} 1.upd", ".hidden.upd", "e.upd", "a.upd"];
    let mut files = Vec::new();
    for _ in 0..1 + r.below(4) {
        let (place, name) = (r.one(&["more", "more", "data", "test"]), names.remove(r.below(names.len() as u64) as usize));
        let (file, short) = (format!("{place}/kconf_update/{name}"), format!("{place}{}", mark(name)));
        if case.data.iter().any(|(n, ..)| *n == file) {
            continue;
        }
        case.data.push((file.clone(), updates(r, &short), 0o644));
        if r.below(3) == 0 {
            done += &format!("[{name}]\n");
            for (what, key) in [("made", "ctime"), ("changed", "mtime")] {
                done += &match r.below(6) { 0 => String::new(), 1 => format!("{key}=0\n"), 2 => format!("{key}=77\n"), _ => format!("{key}=@{what}:{file}@\n") };
            }
            let ids = some(r, &[format!("{short}-0"), format!("{short}-1"), format!("{short}-2"), format!("{short}-a\\\\, b\\\\\\\\")], 3);
            done += &if ids.is_empty() { String::new() } else { format!("done={}\n", ids.join(",")) };
        }
        files.push((place, name));
    }
    // In a group that is there twice, the later part counts.
    if r.below(3) > 0 {
        case.own.push((DONE.into(), done.into(), 0o600));
    }
    case.own.push(("config/some".into(), b"[a]\nb=old\n".into(), 0o600));
    let mut words: Vec<String> = Vec::new();
    if r.below(5) == 0 {
        words.push("--debug".into());
    }
    if r.below(5) == 0 {
        words.push("--testmode".into());
    }
    match r.below(6) {
        0 => words.extend(["--check".into(), files.first().map_or("gone.upd", |f| f.1).into()]),
        1 => words.extend((0..1 + r.below(3)).map(|_| {
            let (place, name) = r.one(&files);
            r.one(&[format!("../{place}/kconf_update/{name}"), format!("{place}/{name}"), "gone".into(), ".".into(), format!("kconf_update/{name}")])
        })),
        _ if r.below(20) == 0 => words.push(r.one(&["--check", "--help", "-v", "--x", "--check=", "--debug=1", "--help-all"]).into()),
        _ => {}
    }
    case.arguments = words.into_iter().map(OsString::from).collect();
    if r.below(6) == 0 {
        case.variables.push(("LANG", "de_DE.UTF-8".into()));
    }
    case
}

/// What the names of the updates in a file begin with
fn mark(name: &str) -> &str { if name.starts_with('\u{fc}') { "u" } else { name.trim_start_matches('.').split(['.', ' ', ']']).next().unwrap_or_default() } }

/// Takes away what KDE's has written down for the wrong file.
fn settle(seen: &mut [Seen; 2]) {
    let Some((_, bytes)) = seen[0].files.get_mut(Path::new(DONE)) else { return };
    let (mut out, mut group) = (Vec::new(), String::new());
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        let text = String::from_utf8_lossy(line).into_owned();
        if let Some(name) = text.strip_prefix('[') {
            group = mark(name).to_owned();
        }
        let Some(list) = text.trim_end().strip_prefix("done=") else {
            out.extend(line);
            continue;
        };
        // One of the names has a comma in it, and two backslashes come before that.
        let list = list.replace("\\\\, ", "\u{1}");
        let own: Vec<_> = list.split(',').filter(|id| DATA.iter().any(|d| id.starts_with(&format!("{d}{group}-"))) || *id == "early").collect();
        if !own.is_empty() {
            out.extend(format!("done={}\n", own.join(",").replace('\u{1}', "\\\\, ")).bytes());
        }
    }
    *bytes = out;
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_updates() -> Result<()> {
    let count = compare(1200, make, settle, |mine| mine.files.get(Path::new("home/log")).map_or(0, |(_, b)| shown(b).matches("ran ").count()))?;
    println!("{count} scripts ran");
    ensure!(count > 1000, "the cases are too easy");
    Ok(())
}

/// Settings from older versions, for the updates that the system has
fn old_settings(r: &mut Random) -> Vec<Given> {
    let files: [(&str, &[&str]); 12] = [
        ("dolphinrc", &["[DetailsMode]", "LeadingPadding=20", "SidePadding=7", "DirectorySizeCount=false", "[General]", "ShowStatusBar=false", "ShowStatusBar=true", "SplitView=true", "ShowFullPathInTitlebar=true", "[MainWindow]", "ToolBarsMovable=Disabled"]),
        ("kwinrc", &["[Windows]", "ActiveMouseScreen=true", "[TabBox]", "LayoutName=org.kde.breeze.desktop", "LayoutName=thumbnail_grid", "[Plugins]", "showpaintEnabled=true"]),
        ("kglobalshortcutsrc", &["[kwin]", "ShowDesktopGrid=Meta+F8,none,Show Desktop Grid", "Expose=Ctrl+F9,Ctrl+F9,Toggle Present Windows", "Walk Through Desktops=none,none,Walk", "Toggle=Meta+Ctrl+P,none,Toggle Show Paint", "[plasmashell]", "stop current activity=Meta+S,Meta+S,Stop", "repeat_action=none,Ctrl+Alt+R,Action Menu", "clipboard_action=Ctrl+Alt+X,Ctrl+Alt+X,Action Menu"]),
        ("spectaclerc", &["[General]", "autoSaveImage=true", "rememberLastRectangularRegion=Always", "useReleaseToCapture=true", "[Save]", "defaultSaveLocation=file:///home/x/Pictures", "saveFilenameFormat=Screenshot_%Y%M%D_%H%m%S", "defaultSaveImageFormat=PNG", "[GuiConfig]", "captureMode=3"]),
        ("krunnerrc", &["[General]", "ActivateWhenTypingOnDesktop=false", "FreeFloating=true", "[Plugins]", "baloosearchEnabled=false"]),
        ("arkrc", &["[ExtractDialog]", "DirHistory[$e]=/home/x,/tmp", "[General]", "a=b"]),
        ("plasmashellrc", &["[PlasmaViews][Panel 2]", "floating=0", "floating=1", "panelLengthMode=2", "[PlasmaViews][Panel 2][Defaults]", "thickness=44", "offset=10"]),
        ("plasma-org.kde.plasma.desktop-appletsrc", &["[Containments][2]", "plugin=org.kde.panel", "formfactor=2", "[Containments][2][Applets][5]", "plugin=org.kde.plasma.digitalclock", "[Containments][2][Applets][5][Configuration][Appearance]", "enabledCalendarPlugins=/usr/lib/qt6/plugins/plasmacalendarplugins/holidaysevents.so,astronomicalevents"]),
        ("plasmanotifyrc", &["[Notifications]", "x=1", "[DoNotDisturb]", "WhenFullscreen=false", "WhenScreensMirrored=false"]),
        ("kcmfonts", &["[General]", "forceFontDPI=120", "forceFontDPIWayland=96", "dontChangeAASettings=true"]),
        ("gtk-3.0/settings.ini", &["[Settings]", "gtk-theme-name=Breeze", "gtk-application-prefer-dark-theme=true", "gtk-font-name=Noto Sans 10"]),
        ("gtk-3.0/gtk.css", &["@import 'colors.css';", "@import 'window_decorations.css';"]),
    ];
    let mut all = Vec::new();
    for (name, lines) in files {
        if r.below(4) > 0 {
            let text: String = lines.iter().filter(|l| l.starts_with('[') || r.below(3) > 0).map(|l| format!("{l}\n")).collect();
            all.push((format!("config/{name}"), text.into(), 0o600));
        }
    }
    all
}

/// KDE's lists for the real ones: every update belongs to one file, and that is known.
fn settle_real(seen: &mut [Seen; 2]) {
    let mut owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in fs::read_dir("/usr/share/kconf_update").into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "upd")) {
        let text = fs::read_to_string(file.path()).unwrap_or_default();
        owners.insert(file.file_name().to_string_lossy().into_owned(), text.lines().filter_map(|l| l.strip_prefix("Id=").map(str::to_owned)).collect());
    }
    let Some((_, bytes)) = seen[0].files.get_mut(Path::new(DONE)) else { return };
    let (mut out, mut group) = (String::new(), String::new());
    for line in String::from_utf8_lossy(bytes).split_inclusive('\n') {
        if let Some(name) = line.trim_end().strip_prefix('[') {
            group = name.trim_end_matches(']').into();
        }
        match line.trim_end().strip_prefix("done=") {
            Some(ids) => out += &format!("done={}\n", ids.split(',').filter(|id| owners.get(&group).is_some_and(|o| o.iter().any(|i| i == id))).collect::<Vec<_>>().join(",")),
            None => out += line,
        }
    }
    *bytes = out.into();
}

#[test]
#[ignore = "needs KDE's programs"]
fn real_updates() -> Result<()> {
    let make = |r: &mut Random| Case { own: old_settings(r), variables: vec![("XDG_DATA_DIRS", "/usr/share".into())], ..Case::default() };
    let settle = |seen: &mut [Seen; 2]| {
        settle_real(seen);
        // These programs don't write the same bytes twice themselves.
        for seen in seen {
            seen.files.retain(|name, _| !name.starts_with("cache"));
        }
    };
    let count = compare(10, make, settle, |mine| mine.files.get(Path::new(DONE)).map_or(0, |(_, b)| shown(b).matches("done=").count()))?;
    println!("{count} files with updates");
    ensure!(count >= 40 * 13, "some have not run");
    Ok(())
}

fn updates_of(files: &[(&str, &str)]) -> Vec<Given> { files.iter().map(|(name, text)| (format!("more/kconf_update/{name}"), (*text).into(), 0o755)).collect() }

/// What KDE's does wrong, and ours doesn't
#[test]
#[ignore = "needs KDE's programs"]
fn better_updates() -> Result<()> {
    let mut stage = Stage::new()?;
    stage.patience = Duration::from_secs(130);
    let log = |seen: &Seen| seen.files.get(Path::new("home/log")).map(|(_, b)| shown(b)).unwrap_or_default();
    // Two files that call their updates the same
    let case = Case { data: updates_of(&[("a.upd", "Version=6\nId=one\nScript=x.sh\n"), ("b.upd", "Version=6\nId=one\nScript=y.sh\n"), ("x.sh", "#!/bin/sh\necho x >> $HOME/log\n"), ("y.sh", "#!/bin/sh\necho y >> $HOME/log\n")]), ..Case::default() };
    let seen = stage.both(&case)?;
    println!("the same name in two files: KDE's runs {:?}, ours {:?}", log(&seen[0]), log(&seen[1]));
    ensure!(log(&seen[0]) == "x\n" && log(&seen[1]) == "x\ny\n");
    // One that reads, and one that never ends and has started something else
    let case = Case { data: updates_of(&[("a.upd", "Version=6\nId=one\nScript=reads.sh\nId=two\nScript=y.sh\n"), ("reads.sh", "#!/bin/sh\ncat\necho read >> $HOME/log\n"), ("y.sh", "#!/bin/sh\necho y >> $HOME/log\n")]), ..Case::default() };
    let start = Instant::now();
    let seen = stage.both(&case)?;
    println!("one that reads: KDE's runs {:?}, ours {:?} in {:?}", log(&seen[0]), log(&seen[1]), start.elapsed());
    ensure!(log(&seen[0]) == "y\n" && log(&seen[1]) == "read\ny\n");
    Ok(())
}

/// Two that never end: the first one has its minute, the second one what is left. What comes after them waits for the
/// next login.
#[test]
#[ignore = "needs KDE's programs"]
fn nobody_waits() -> Result<()> {
    let mut stage = Stage::new()?;
    stage.patience = Duration::from_secs(130);
    let hangs = "#!/bin/sh\necho hangs >> $HOME/log\nsleep 777 &\nsleep 777\n";
    let good = "Version=6\nId=one\nScript=y.sh\nId=two\nScript=hangs.sh\n";
    let case = Case { data: updates_of(&[("a.upd", good), ("b.upd", good), ("c.upd", good), ("hangs.sh", hangs), ("y.sh", "#!/bin/sh\necho y >> $HOME/log\n")]), ..Case::default() };
    stage.prepare(&case)?;
    let start = Instant::now();
    let seen = stage.run(PROGRAMS[1], &case)?;
    let left = Command::new("pgrep").args(["-fx", "sleep 777"]).output()?;
    let file = |name: &str| seen.files.get(Path::new(name)).map(|(_, b)| shown(b)).unwrap_or_default();
    println!("after {:?}: {:?}\n{}", start.elapsed(), file("home/log"), file(DONE));
    ensure!(seen.code == Some(0) && (99..104).contains(&start.elapsed().as_secs()) && left.stdout.is_empty(), "{:?} {}", seen.code, shown(&left.stdout));
    ensure!(file("home/log") == "y\nhangs\ny\nhangs\n" && file(DONE).matches("done=one\n").count() == 2 && file(DONE).matches("mtime").count() == 1 && !file(DONE).contains("c.upd"));
    // Files that are none, or far too big
    let case = Case { data: updates_of(&[("z.upd", good), ("y.sh", "#!/bin/sh\necho y >> $HOME/log\n")]), ..Case::default() };
    stage.prepare(&case)?;
    let folder = stage.world.folder.join("more/kconf_update");
    ensure!(Command::new("mkfifo").arg(folder.join("a.upd")).status()?.success(), "no pipe");
    symlink("/dev/zero", folder.join("b.upd"))?;
    File::create(folder.join("c.upd"))?.set_len(1 << 40)?;
    let start = Instant::now();
    let seen = stage.run(PROGRAMS[1], &case)?;
    println!("after {:?}: {}", start.elapsed(), seen.complaints);
    ensure!(seen.code == Some(0) && start.elapsed() < Duration::from_secs(5) && seen.complaints.matches("Could not open").count() == 3 && seen.files.contains_key(Path::new("home/log")));
    Ok(())
}

const PEAK: &str = r#"
#include <stdio.h>
#include <stdlib.h>
__attribute__((destructor)) static void end(void) {
    char line[256];
    long all = 0, own = 0, n;
    FILE *in = fopen("/proc/self/status", "r"), *out = fopen(getenv("PEAK"), "w");
    while (in && fgets(line, sizeof line, in)) {
        if (sscanf(line, "VmHWM: %ld", &n) == 1) all = n;
        if (sscanf(line, "RssAnon: %ld", &n) == 1) own = n;
    }
    if (out) fprintf(out, "%ld kB, %ld kB of its own", all, own), fclose(out);
}"#;

/// As after nearly every login: all updates of the system are done.
#[test]
#[ignore = "needs KDE's programs"]
fn costs() -> Result<()> {
    let stage = Stage::new()?;
    let [source, library, peak] = ["peak.c", "peak.so", "peak"].map(|f| stage.world.folder.join(f));
    fs::write(&source, PEAK)?;
    ensure!(Command::new("gcc").args(["-shared", "-fPIC", "-o"]).args([&library, &source]).status()?.success(), "no gcc");
    let case = Case { variables: vec![("XDG_DATA_DIRS", "/usr/share".into())], ..Case::default() };
    stage.prepare(&case)?;
    for (side, program) in ["KDE's", "ours"].iter().zip(PROGRAMS) {
        // The first time, everything runs.
        stage.run(program, &case)?;
        let mut times = Vec::new();
        for _ in 0..40 {
            let start = Instant::now();
            ensure!(stage.command(program, &case).status()?.success());
            times.push(start.elapsed());
        }
        times.sort();
        ensure!(stage.command(program, &case).env("LD_PRELOAD", &library).env("PEAK", &peak).status()?.success());
        println!("{side}: {:.1} ms, {}", times[times.len() / 2].as_secs_f64() * 1000., fs::read_to_string(&peak)?);
    }
    Ok(())
}
