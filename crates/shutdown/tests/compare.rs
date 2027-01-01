// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The end of a session by us and by KDE's plasma-shutdown. Only for tests/services/compare.sh, which sets everything up.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, connection};
use zbus::fdo;
use zbus::interface;
use zbus::zvariant::OwnedObjectPath;

const NAME: &str = "org.kde.Shutdown";
const PROGRAMS: [&str; 2] = ["/usr/bin/plasma-shutdown", "/work/target/release/saphirre-shutdown"];
/// KDE's program for that, and ours
const SAVE_WINDOWS: [&str; 2] = ["/usr/lib/plasma-fallback-session-save", "/usr/lib/saphirre/last-session"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Yes,
    No,
    Error,
    /// It isn't running.
    Absent,
}

#[derive(Clone, Debug)]
struct Case {
    methods: Vec<&'static str>,
    login: Option<&'static str>,
    programs: Answer,
    windows: Answer,
    /// What systemd says about the desktop, if it knows it.
    systemd: Option<&'static str>,
    computer: Answer,
    /// Name, and whether it can be started.
    scripts: Vec<(bool, &'static str, bool)>,
    slow: bool,
}

/// Everything that happens to the session, in order.
#[derive(Clone)]
struct Diary(PathBuf);

impl Diary {
    fn write(&self, line: &str) {
        let mut file = File::options().append(true).create(true).open(&self.0).expect("diary");
        writeln!(file, "{line}").expect("diary");
    }

    fn read(&self) -> Vec<String> { fs::read_to_string(&self.0).unwrap_or_default().lines().map(Into::into).collect() }
}

fn say(answer: Answer) -> fdo::Result<bool> {
    match answer {
        Answer::Yes => Ok(true),
        Answer::No => Ok(false),
        _ => Err(fdo::Error::Failed("not today".into())),
    }
}

struct Sessions(Diary, Case);

#[interface(name = "org.kde.KSMServerInterface")]
impl Sessions {
    #[zbus(name = "closeSession")]
    fn close_session(&self) -> fdo::Result<bool> {
        self.0.write("programs");
        if self.1.slow {
            thread::sleep(Duration::from_millis(150));
        }
        say(self.1.programs)
    }

    #[zbus(name = "resetLogout")]
    fn reset_logout(&self) { self.0.write("the session goes on"); }

    #[zbus(name = "saveCurrentSession")]
    fn save(&self) { self.0.write("save"); }
}

struct Windows(Diary, Case);

#[interface(name = "org.kde.KWin.Session")]
impl Windows {
    #[zbus(name = "closeWaylandWindows")]
    fn close(&self) -> fdo::Result<bool> {
        self.0.write("windows");
        say(self.1.windows)
    }

    #[zbus(name = "quit")]
    fn quit(&self) { self.0.write("window manager ends"); }
}

struct Program(Diary);

#[interface(name = "org.qtproject.Qt.QCoreApplication")]
impl Program {
    #[zbus(name = "quit")]
    fn quit(&self) { self.0.write("session server ends"); }
}

struct Systemd(Diary, Case);

#[interface(name = "org.freedesktop.systemd1.Manager")]
impl Systemd {
    fn get_unit(&self, name: &str) -> fdo::Result<OwnedObjectPath> {
        self.0.write(&format!("unit {name}"));
        self.1.systemd.map(|_| OwnedObjectPath::try_from("/unit").expect("path")).ok_or(fdo::Error::Failed("no such unit".into()))
    }

    fn stop_unit(&self, name: &str, mode: &str) -> fdo::Result<OwnedObjectPath> {
        self.0.write(&format!("stop {name} {mode}"));
        Ok(OwnedObjectPath::try_from("/job").expect("path"))
    }
}

struct Unit(Case);

#[interface(name = "org.freedesktop.systemd1.Unit")]
impl Unit {
    #[zbus(property)]
    fn active_state(&self) -> String { self.0.systemd.unwrap_or_default().into() }
}

struct Computer(Diary, Case);

#[interface(name = "org.freedesktop.login1.Manager")]
impl Computer {
    fn power_off(&self, interactive: bool) -> fdo::Result<()> {
        self.0.write(&format!("power off {interactive}"));
        say(self.1.computer).map(|_| ())
    }

    fn reboot(&self, interactive: bool) -> fdo::Result<()> {
        self.0.write(&format!("restart {interactive}"));
        say(self.1.computer).map(|_| ())
    }

    // KDE's asks for all of these and doesn't use the answers.
    fn can_power_off(&self) -> &str { "yes" }
    fn can_reboot(&self) -> &str { "yes" }
    fn can_suspend(&self) -> &str { "yes" }
    fn can_hybrid_sleep(&self) -> &str { "yes" }
    fn can_hibernate(&self) -> &str { "yes" }
    fn can_suspend_then_hibernate(&self) -> &str { "yes" }
}

struct Session {
    world: World,
    diary: Diary,
    others: Vec<Connection>,
    bus: Option<Connection>,
}

impl Session {
    fn new(case: &Case) -> Result<Self> {
        let world = World::new("UTC")?;
        let diary = Diary(world.folder.join("diary"));
        if let Some(login) = case.login {
            world.write("config/ksmserverrc", &format!("[General]\nloginMode={login}\n"))?;
        }
        for (own, name, starts) in &case.scripts {
            let folder = world.folder.join(if *own { "config" } else { "system" }).join("plasma-workspace/shutdown");
            fs::create_dir_all(&folder)?;
            write_script(&folder.join(name), &format!("{name} {own}"), *starts)?;
        }
        let mut others = Vec::new();
        if case.programs != Answer::Absent {
            others.push(connection::Builder::address(&*world.session.address)?
                .serve_at("/KSMServer", Sessions(diary.clone(), case.clone()))?.serve_at("/MainApplication", Program(diary.clone()))?.name("org.kde.ksmserver")?.build()?);
        }
        if case.windows != Answer::Absent {
            others.push(connection::Builder::address(&*world.session.address)?.serve_at("/Session", Windows(diary.clone(), case.clone()))?.name("org.kde.KWin")?.build()?);
        }
        others.push(connection::Builder::address(&*world.session.address)?
            .serve_at("/org/freedesktop/systemd1", Systemd(diary.clone(), case.clone()))?.serve_at("/unit", Unit(case.clone()))?.name("org.freedesktop.systemd1")?.build()?);
        others.push(connection::Builder::address(&*world.system.address)?.serve_at("/org/freedesktop/login1", Computer(diary.clone(), case.clone()))?.name("org.freedesktop.login1")?.build()?);
        Ok(Self { world, diary, others, bus: None })
    }

    fn start(&mut self, program: &str) -> Result<()> {
        self.bus = Some(self.world.start(program, NAME)?);
        Ok(())
    }

    fn call(&self, method: &str) -> Result<()> {
        self.bus.as_ref().context("not started")?.call_method(Some(NAME), "/Shutdown", Some(NAME), method, &())?;
        Ok(())
    }

    /// Whether it has ended by itself. If not, it has nothing left to do.
    fn ends(&mut self) -> bool {
        let (mut quiet, mut lines) = (Instant::now(), 0);
        while self.world.running() {
            let now = self.diary.read().len();
            if now != lines {
                (quiet, lines) = (Instant::now(), now);
            }
            if quiet.elapsed() > Duration::from_millis(700) {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
        true
    }
}

fn write_script(path: &Path, line: &str, starts: bool) -> Result<()> {
    fs::write(path, format!("#!/bin/sh\necho 'script {line}' >> \"$HOME/../diary\"\n"))?;
    Ok(fs::set_permissions(path, fs::Permissions::from_mode(if starts { 0o755 } else { 0o644 }))?)
}

/// The real one looks for a window manager. This is thrown away after the test.
fn prepare() -> Result<()> {
    fs::create_dir_all("/usr/lib/saphirre")?;
    write_script(Path::new(SAVE_WINDOWS[0]), "saves windows", true)?;
    // Ours can do two things.
    write_script(Path::new(SAVE_WINDOWS[1]), "'$(test \"$*\" = save && echo saves windows)'", true)
}

fn any(r: &mut Random) -> Case {
    let yes = [Answer::Yes, Answer::Yes, Answer::Yes, Answer::Yes, Answer::No, Answer::Error, Answer::Absent];
    let names = ["last", "First.sh", "second.sh", "copy~", "old.bak", "%auto%", "#auto#", "%half", ".hidden", "with space", "Ärger", "Zoo", "zebra", "10", "9"];
    let mut scripts: Vec<_> = (0..r.below(6)).map(|_| (r.below(2) == 0, r.one(&names), r.below(5) > 0)).collect();
    scripts.sort();
    scripts.dedup_by_key(|(own, name, _)| (*own, *name));
    let method = r.one(&["logout", "logoutAndShutdown", "logoutAndReboot", "saveSession"]);
    let slow = method != "saveSession" && r.below(4) == 0;
    Case {
        methods: if slow { vec![method, r.one(&["logout", "logoutAndShutdown", "logoutAndReboot"])] } else { vec![method] },
        login: r.one(&[None, Some("restorePreviousLogout"), Some("restoreSavedSession"), Some("emptySession"), Some("")]),
        programs: r.one(&yes),
        windows: r.one(&yes),
        systemd: r.one(&[None, Some("active"), Some("active"), Some("active"), Some("inactive"), Some("activating")]),
        computer: r.one(&[Answer::Yes, Answer::Yes, Answer::Error]),
        scripts,
        slow,
    }
}

/// When the computer doesn't obey, or there is nothing to do, KDE's stays for good, and nobody sees a login screen or can
/// log out any more. Ours ends.
fn better(case: &Case, diary: &[String]) -> bool {
    let refused = case.computer == Answer::Error && diary.last().is_some_and(|l| l.starts_with("power off") || l.starts_with("restart"));
    refused || (case.methods == ["saveSession"] && case.login != Some("restoreSavedSession"))
}

fn compare(case: &Case) -> Result<usize> {
    let sides = thread::scope(|s| {
        PROGRAMS.map(|program| s.spawn(move || -> Result<_> {
            let mut session = Session::new(case)?;
            session.start(program)?;
            for method in &case.methods {
                session.call(method)?;
            }
            let ends = session.ends();
            Ok((session.diary.read(), ends))
        })).map(|t| t.join().expect("a side"))
    });
    let [theirs, ours] = sides;
    let ((theirs, they_end), (ours, we_end)) = (theirs.context("KDE's")?, ours.context("ours")?);
    ensure!(theirs == ours, "{case:?}\nKDE's: {theirs:#?}\nours: {ours:#?}");
    ensure!(we_end == (they_end || better(case, &ours)), "{case:?}: KDE's ends: {they_end}, ours: {we_end}\n{ours:#?}");
    ensure!(!better(case, &ours) || !they_end, "KDE's ends now as well: {case:?}");
    Ok(ours.len())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_ends() -> Result<()> {
    prepare()?;
    let mut r = Random(4711);
    let cases: Vec<_> = (0..320).map(|_| any(&mut r)).collect();
    let steps: usize = thread::scope(|s| {
        let all: Vec<_> = cases.chunks(cases.len().div_ceil(8)).map(|part| s.spawn(move || part.iter().map(compare).sum::<Result<usize>>())).collect();
        all.into_iter().map(|t| t.join().expect("a part")).sum::<Result<usize>>()
    })?;
    println!("{} sessions with {steps} steps, 0 differ", cases.len());
    ensure!(steps > 1000, "too little happened");
    Ok(())
}

fn plain() -> Case {
    Case { methods: Vec::new(), login: None, programs: Answer::Yes, windows: Answer::Yes, systemd: Some("active"), computer: Answer::Yes, scripts: Vec::new(), slow: false }
}

/// Links, folders, and files that aren't programs.
#[test]
#[ignore = "needs KDE's program"]
fn odd_scripts() -> Result<()> {
    prepare()?;
    let mut diaries = Vec::new();
    for program in PROGRAMS {
        let mut session = Session::new(&plain())?;
        let folder = session.world.folder.join("config/plasma-workspace/shutdown");
        fs::create_dir_all(folder.join("folder"))?;
        write_script(&session.world.folder.join("elsewhere"), "behind a link", true)?;
        symlink(session.world.folder.join("elsewhere"), folder.join("link"))?;
        symlink("/nowhere", folder.join("broken"))?;
        fs::write(folder.join("no-first-line"), "echo 'script without a first line' >> \"$HOME/../diary\"\n")?;
        fs::set_permissions(folder.join("no-first-line"), fs::Permissions::from_mode(0o755))?;
        fs::write(folder.join("fails"), "#!/bin/sh\necho fails >> \"$HOME/../diary\"\nexit 3\n")?;
        fs::set_permissions(folder.join("fails"), fs::Permissions::from_mode(0o755))?;
        session.start(program)?;
        session.call("logout")?;
        ensure!(session.ends(), "{program} stays");
        diaries.push(session.diary.read());
    }
    ensure!(diaries[0] == diaries[1], "{diaries:#?}");
    ensure!(diaries[1].iter().any(|l| l.contains("behind a link")) && diaries[1].iter().any(|l| l == "fails"), "{diaries:#?}");
    Ok(())
}

/// Things that KDE's gets wrong.
#[test]
#[ignore = "needs KDE's program"]
fn stays_out_of_the_way() -> Result<()> {
    prepare()?;
    thread::scope(|s| {
        // Somebody only had a look.
        let idle = s.spawn(|| -> Result<()> {
            let mut session = Session::new(&plain())?;
            session.start(PROGRAMS[1])?;
            thread::sleep(Duration::from_secs(5));
            ensure!(session.world.running(), "too early");
            thread::sleep(Duration::from_millis(5600));
            ensure!(!session.world.running(), "still there");
            ensure!(session.diary.read().is_empty(), "it did something: {:?}", session.diary.read());
            Ok(())
        });
        // Saving while the session ends doesn't stop that. KDE's forgets the logout halfway.
        let save = s.spawn(|| -> Result<()> {
            let mut session = Session::new(&Case { login: Some("restoreSavedSession"), slow: true, ..plain() })?;
            session.start(PROGRAMS[1])?;
            session.call("logout")?;
            session.call("saveSession")?;
            ensure!(session.ends(), "it stays");
            let diary = session.diary.read();
            ensure!(diary == ["programs", "windows", "unit plasma-workspace.target", "stop graphical-session.target fail"], "{diary:?}");
            Ok(())
        });
        // The session server may crash while it closes the programs.
        let crash = s.spawn(|| -> Result<()> {
            let mut session = Session::new(&Case { slow: true, ..plain() })?;
            session.start(PROGRAMS[1])?;
            session.call("logout")?;
            thread::sleep(Duration::from_millis(50));
            session.others.remove(0).close()?;
            ensure!(session.ends(), "it stays");
            ensure!(session.diary.read().last().is_some_and(|l| l.starts_with("stop ")), "{:?}", session.diary.read());
            Ok(())
        });
        for part in [idle, save, crash] {
            part.join().expect("a part")?;
        }
        Ok(())
    })
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    for (program, who) in PROGRAMS.iter().zip(["KDE's", "ours"]) {
        let mut session = Session::new(&plain())?;
        let start = Instant::now();
        session.start(program)?;
        let begins = start.elapsed().as_millis();
        let (own, with_libraries, time) = session.world.cost()?;
        println!("{who}: there after {begins} ms, {own} kB of its own, {with_libraries} kB with libraries, {time} ms on the processor");
    }
    Ok(())
}
