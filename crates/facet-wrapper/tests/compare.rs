// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What keeps the compositor alive, next to KWin's `kwin_wayland_wrapper`. The compositor, systemd and KDE's start without
//! systemd are made up. Only for tests/services/compare.sh, which sets everything up.
//!
//! Mistakes of the original that ours doesn't have, each with a test that shows both:
//! - After it has replaced a compositor that hangs, it doesn't hear any more when one ends, neither a crash nor a logout.
//! - If the compositor can't be started at all, it waits for good, and the login with it.
//! - When it gives up, it says that all is well (exit code 0), so systemd doesn't say that the compositor has failed.
//!
//! Two more are only in the tests of src/keeper.rs: if nothing can end the last compositor, it has no next one, and if the
//! session should end while one starts again, it starts one more.
use anyhow::{Context, Result, ensure};
use rustix::process::{Pid, Signal, kill_process};
use saphirre_kde::testing::{Random, World, limit};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, connection};
use zbus::interface;

const PROGRAMS: [&str; 2] = ["/work/kwin-helpers/bin/kwin_wayland_wrapper", "/work/target/release/saphirre-facet-wrapper"];
const NAME: &str = "org.kde.KWinWrapper";

/// Writes down what it gets, and does what it is told, one thing each time. While it stays, it answers programs that connect
/// with how many there have been before it. It crashes when one of them says "c".
const COMPOSITOR: &str = r#"#!/usr/bin/python3 -I
import os, resource, select, signal, socket, struct, sys
# With this limit, nobody keeps a picture of a crash.
resource.setrlimit(resource.RLIMIT_CORE, (1, 1))
home = os.environ["HOME"]
args, seen, listening = sys.argv[1:], [], []
for name, value in zip(args, args[1:]):
    if name.endswith("fd"):
        s = socket.socket(fileno=int(value))
        listens = s.getsockopt(socket.SOL_SOCKET, socket.SO_ACCEPTCONN)
        seen.append(f"{name}: {s.getsockname()!r} {s.type.name} {listens} {os.get_inheritable(s.fileno())}")
        listening.append(s)
    elif name == "--xwayland-xauthority":
        data = open(value, "rb").read()
        cookies, at = set(), 0
        while at < len(data):
            family = struct.unpack_from(">H", data, at)[0]; at += 2
            parts = []
            for _ in range(4):
                size = struct.unpack_from(">H", data, at)[0]; at += 2
                parts.append(data[at:at + size]); at += size
            cookies.add(parts.pop())
            seen.append(f"secret for {family} {parts}")
        seen.append(f"{len(cookies)} secret of {[len(c) for c in cookies]}, mode {os.stat(value).st_mode:o}, {os.path.dirname(value)} {len(os.path.basename(value))} {value[-12:-6]}")
        args[args.index(value)] = "FILE"
fds = sum(1 for fd in os.listdir("/proc/self/fd") if int(fd) > 2) - 1
args = ["FD" if a.endswith("fd") else v for a, v in zip([""] + args, args)]
seen += [" ".join(args), f"{fds} files, restarts: {os.environ.get('KWIN_RESTART_COUNT')}", " ".join(sorted(k for k in os.environ if k in ("DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY", "WATCHDOG_USEC", "WATCHDOG_PID")))]
with open(home + "/seen", "a") as f:
    f.write("\n".join(seen) + "\n--\n")
try:
    says = open(home + "/say").read().split()
except FileNotFoundError:
    says = []
what = says[0] if says else "stay"
open(home + "/say", "w").write(" ".join(says[1:]))
if what.startswith("-"):
    os.kill(os.getpid(), int(what[1:]))
if what not in ("stay", "hang"):
    sys.exit(int(what))
def end(*_):
    open(home + "/seen", "a").write(f"told to end, socket there: {os.path.exists(os.environ['XDG_RUNTIME_DIR'] + '/wayland-1')}\n")
    if what == "stay":
        sys.exit(0)
signal.signal(signal.SIGTERM, end)
open(home + "/ready", "a").write("x")
count = len(open(home + "/ready").read())
while True:
    for s in select.select(listening, [], [], 1)[0]:
        program = s.accept()[0]
        if program.recv(1) == b"c":
            os._exit(1)
        program.sendall(f"{count}".encode())
        program.close()
"#;

/// What systemd and KDE's start without it have heard
#[derive(Clone, Default)]
struct Heard(Arc<Mutex<Vec<String>>>);

impl Heard {
    fn all(&self) -> MutexGuard<'_, Vec<String>> { self.0.lock().unwrap_or_else(PoisonError::into_inner) }
}

struct Systemd(Heard);

#[interface(name = "org.freedesktop.systemd1.Manager")]
impl Systemd {
    fn set_environment(&self, mut lines: Vec<String>) {
        lines.sort();
        self.0.all().push(format!("systemd: {lines:?}"));
    }
}

struct Startup(Heard);

#[interface(name = "org.kde.Startup")]
impl Startup {
    #[zbus(name = "updateLaunchEnv")]
    fn update_launch_env(&self, name: String, value: String) { self.0.all().push(format!("KDE's start: {name}={value}")); }
}

struct Session {
    world: World,
    heard: Heard,
    _others: [Connection; 2],
    child: Child,
}

impl Session {
    fn new(program: &str, arguments: &str, says: &str, prepare: &dyn Fn(&mut World) -> Result<()>) -> Result<Self> {
        limit(Duration::from_mins(10));
        let mut world = World::new("Europe/Berlin")?;
        let folder = world.folder.to_string_lossy().into_owned();
        world.variables.extend([("XDG_RUNTIME_DIR".into(), format!("{folder}/home")), ("PATH".into(), format!("{folder}/bin:/usr/bin"))]);
        // Qt wants nobody else to see what's in there.
        fs::set_permissions(world.folder.join("home"), fs::Permissions::from_mode(0o700))?;
        fs::create_dir_all(world.folder.join("bin"))?;
        world.write("bin/kwin_wayland", COMPOSITOR)?;
        fs::set_permissions(world.folder.join("bin/kwin_wayland"), fs::Permissions::from_mode(0o755))?;
        world.write("home/say", says)?;
        // The bus starts it, and it writes down what it finds. After a 0, the bus would wait for a program that comes later.
        world.write("services/org.example.Env.service", &format!("[D-BUS Service]\nName=org.example.Env\nExec=/bin/sh -c 'env > {folder}/home/env; exit 1'\n"))?;
        prepare(&mut world)?;
        let heard = Heard::default();
        let systemd = connection::Builder::address(&*world.session.address)?.serve_at("/org/freedesktop/systemd1", Systemd(heard.clone()))?.name("org.freedesktop.systemd1")?.build()?;
        let startup = connection::Builder::address(&*world.session.address)?.serve_at("/Startup", Startup(heard.clone()))?.name("org.kde.Startup")?.build()?;
        let child = world.command(&format!("{program}{arguments}")).stdin(Stdio::null()).stderr(fs::File::create(world.folder.join("log"))?).spawn()?;
        Ok(Self { world, heard, _others: [systemd, startup], child })
    }

    fn wait(&mut self, what: &str, mut is_there: impl FnMut(&mut Self) -> Result<bool>) -> Result<Duration> {
        let start = Instant::now();
        while !is_there(self)? {
            ensure!(start.elapsed() < Duration::from_secs(60), "{what}: {}", self.world.read("log").unwrap_or_default());
            thread::sleep(Duration::from_millis(1));
        }
        Ok(start.elapsed())
    }

    /// From then on, everybody knows where the compositor is.
    fn has_name(&mut self) -> Result<Duration> {
        let bus = self.world.session.connect()?;
        let names = zbus::blocking::fdo::DBusProxy::new(&bus)?;
        let time = self.wait("no name", |_| Ok(names.name_has_owner(NAME.try_into()?)?))?;
        ensure!(self.heard.all().iter().any(|l| l.starts_with("systemd")), "it has the name before systemd knows");
        // It can't do anything, but whoever asks gets an answer.
        let start = Instant::now();
        bus.call_method(Some(NAME), "/", Some("org.freedesktop.DBus.Peer"), "Ping", &())?;
        ensure!(bus.call_method(Some(NAME), "/x", Some("org.example"), "Nothing", &()).is_err(), "it does something");
        ensure!(start.elapsed() < Duration::from_secs(2), "it answers after {:?}", start.elapsed());
        names.reload_config()?;
        let _ = names.start_service_by_name("org.example.Env".try_into()?, 0);
        self.wait("nothing from the bus", |s| Ok(s.world.read("home/env").is_some_and(|e| e.contains("HOME="))))?;
        Ok(time)
    }

    fn ready(&mut self, times: usize) -> Result<Duration> { self.wait("no compositor", |s| Ok(s.world.read("home/ready").unwrap_or_default().len() == times)) }

    fn signal(&self, signal: Signal) -> Result<()> { Ok(kill_process(Pid::from_child(&self.child), signal)?) }

    fn ends(&mut self) -> Result<Duration> { self.wait("no end", |s| Ok(s.child.try_wait()?.is_some())) }

    fn quit(&mut self) -> Result<Duration> {
        self.signal(Signal::TERM)?;
        self.ends()
    }

    /// What the compositor and the others have seen, and what is left over
    fn all(&mut self) -> Result<Vec<String>> {
        let folder = self.world.folder.to_string_lossy().into_owned();
        let hide = |t: &str| {
            let t = t.replace(&folder, "FOLDER");
            t.split_once("xauth_").map_or_else(|| t.clone(), |(before, _)| format!("{before}xauth_"))
        };
        let mut all: Vec<_> = self.world.read("home/seen").unwrap_or_default().lines().map(hide).collect();
        all.extend(self.heard.all().iter().map(|l| hide(l)));
        let names = ["DISPLAY=", "XAUTHORITY=", "WAYLAND_DISPLAY="];
        all.extend(self.world.read("home/env").unwrap_or_default().lines().filter(|l| names.iter().any(|n| l.starts_with(n))).map(|l| format!("the bus: {}", hide(l))));
        let mut files = BTreeSet::new();
        for place in [self.world.folder.join("home"), "/tmp".into(), "/tmp/.X11-unix".into()] {
            files.extend(fs::read_dir(&place)?.flatten().map(|f| hide(&f.path().to_string_lossy())).filter(|n| ["wayland", "xauth", "/X", "/.X"].iter().any(|p| n.contains(p))));
        }
        all.push(format!("files: {files:?}"));
        all.push(format!("exit code: {:?}", self.child.try_wait()?.map(|s| s.code())));
        Ok(all)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The computer that the test runs on can have X servers of its own.
fn free_numbers() -> [u32; 4] {
    use std::os::linux::net::SocketAddrExt;
    let is_free = |n: &u32| {
        let address = std::os::unix::net::SocketAddr::from_abstract_name(format!("/tmp/.X11-unix/X{n}"));
        address.and_then(|a| std::os::unix::net::UnixListener::bind_addr(&a)).is_ok()
    };
    let mut all = (0..100).filter(is_free);
    std::array::from_fn(|_| all.next().expect("a free number"))
}

/// Both use the same folders for X, and the same numbers.
fn alone() -> Result<MutexGuard<'static, ()>> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    fs::create_dir_all("/tmp/.X11-unix")?;
    fs::set_permissions("/tmp/.X11-unix", fs::Permissions::from_mode(0o1777))?;
    Ok(one)
}

type Prepare<'a> = &'a dyn Fn(&mut World) -> Result<()>;

/// What each of the two has seen
fn each(name: &str, arguments: &str, says: &str, prepare: Prepare, mut then: impl FnMut(&mut Session) -> Result<Vec<String>>) -> Result<[Vec<String>; 2]> {
    let _one = alone()?;
    let mut results = Vec::new();
    for program in PROGRAMS {
        let mut session = Session::new(program, arguments, says, prepare)?;
        let mut run = || {
            let mut all = then(&mut session)?;
            all.extend(session.all()?);
            Ok::<_, anyhow::Error>(all)
        };
        results.push(run().with_context(|| format!("{name}: {program}"))?);
    }
    let ours = results.remove(1);
    Ok([results.remove(0), ours])
}

fn same(name: &str, [kde, ours]: [Vec<String>; 2]) -> Result<Vec<String>> {
    let count = |all: &[String]| all.iter().fold(BTreeMap::new(), |mut m, l| { *m.entry(l.clone()).or_insert(0) += 1; m });
    ensure!(count(&kde) == count(&ours), "{name}:\nKDE: {kde:#?}\nours: {ours:#?}");
    println!("{name}: {} lines are the same", ours.len());
    Ok(ours)
}

fn both(name: &str, arguments: &str, says: &str, prepare: Prepare, then: impl FnMut(&mut Session) -> Result<Vec<String>>) -> Result<Vec<String>> { same(name, each(name, arguments, says, prepare, then)?) }

fn nothing(_: &mut World) -> Result<()> { Ok(()) }

fn starts(all: &[String]) -> usize { all.iter().filter(|l| l.contains("files, restarts")).count() }

/// It works, and then the session is over.
fn normal(s: &mut Session) -> Result<Vec<String>> {
    s.has_name()?;
    s.ready(1)?;
    s.quit()?;
    Ok(vec![])
}

#[test]
#[ignore = "needs KDE's program"]
fn same_sockets() -> Result<()> {
    let with_x = both("with X", " --xwayland --more things", "", &nothing, |s| {
        s.has_name()?;
        s.ready(1)?;
        let there = s.all()?;
        s.quit()?;
        Ok(there)
    })?;
    ensure!(with_x.iter().any(|l| l.contains("--xwayland-xauthority FILE --xwayland --more things")) && with_x.contains(&"files: {\"/tmp/.X11-unix\"}".to_owned()), "{with_x:#?}");
    ensure!(with_x.iter().filter(|l| l.starts_with("the bus: ")).count() == 6 && with_x.iter().filter(|l| l.starts_with("KDE's start: ")).count() == 6, "{with_x:#?}");
    both("without X", "", "", &nothing, normal)?;
    // Others are there already, or have left something behind.
    let [taken, left, odd, next] = free_numbers();
    let others = |w: &mut World| {
        fs::write(format!("/tmp/.X{taken}-lock"), format!("{:10}\n", std::process::id()))?;
        fs::write(format!("/tmp/.X{left}-lock"), "  99999999\n")?;
        fs::write(format!("/tmp/.X{odd}-lock"), "nonsense\n")?;
        fs::write(format!("/tmp/.X11-unix/X{left}"), "")?;
        w.write("home/wayland-1", "")?;
        w.write("home/wayland-1.lock", "")
    };
    let after = both("others", " --xwayland", "", &others, |s| {
        normal(s)?;
        for number in [taken, odd] {
            fs::remove_file(format!("/tmp/.X{number}-lock"))?;
        }
        Ok(vec![])
    })?;
    ensure!(after.iter().any(|l| l.contains(&format!("--xwayland-display :{left} ")) && l.contains(&format!("--xwayland-init-display :{next}"))), "{after:#?}");
    both("no folder for X", " --xwayland", "", &|_| Ok(fs::remove_dir_all("/tmp/.X11-unix")?), |s| {
        normal(s)?;
        fs::create_dir_all("/tmp/.X11-unix")?;
        fs::set_permissions("/tmp/.X11-unix", fs::Permissions::from_mode(0o1777))?;
        Ok(vec![])
    })?;
    both("a second one", " --xwayland", "", &|w| {
        // Somebody has the lock of the first name for as long as the test runs.
        let lock = fs::File::create(w.folder.join("home/wayland-1.lock"))?;
        lock.lock()?;
        std::mem::forget(lock);
        Ok(())
    }, normal)?;
    // KDE's makes an empty file then, which lets everybody in as well.
    let [kde, ours] = each("without a secret", " --xwayland", "", &|w| {
        w.variables.push(("KWIN_WAYLAND_NO_XAUTHORITY".into(), "1".into()));
        Ok(())
    }, normal)?;
    let excused = |all: Vec<String>| -> Vec<_> {
        let file = |l: &str| l.split(", ").find(|p| p.contains("XAUTHORITY=/tmp/")).map(|p| format!(", {}", p.trim_end_matches(']')));
        let all = all.into_iter().map(|l| file(&l).map_or(l.clone(), |f| l.replace(&f, "")).replace(" --xwayland-xauthority FILE", ""));
        all.filter(|l| !l.starts_with("0 secret of []") && !l.contains(": XAUTHORITY=/tmp/")).collect()
    };
    ensure!(kde.iter().any(|l| l.starts_with("0 secret of []")) && !ours.iter().any(|l| l.contains("XAUTHORITY") || l.contains("xauthority")), "{kde:#?}\n{ours:#?}");
    same("without a secret", [excused(kde), excused(ours)])?;
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_restarts() -> Result<()> {
    let crashes = both("crashes", " --xwayland", "-11 1 133 -6 stay", &nothing, |s| {
        s.ready(1)?;
        s.has_name()?;
        s.signal(Signal::HUP)?;
        s.ready(2)?;
        s.quit()?;
        Ok(vec![])
    })?;
    ensure!(starts(&crashes) == 6, "{crashes:#?}");
    both("only told to start again", "", "", &nothing, |s| {
        s.ready(1)?;
        s.has_name()?;
        for times in 2..5 {
            s.signal(Signal::HUP)?;
            s.ready(times)?;
        }
        s.quit()?;
        Ok(vec![])
    })?;
    both("it ends by itself", " --xwayland", "2 0", &nothing, |s| {
        s.ends()?;
        Ok(vec![])
    })?;
    // Each time, the count starts from the beginning. Only 0 ends it.
    let all = (1..=255).map(|code| if code == 133 { "133 ".into() } else { format!("{code} 133 ") }).collect::<String>() + "0";
    let codes = both("every exit code", "", &all, &nothing, |s| {
        s.ends()?;
        Ok(vec![])
    })?;
    ensure!(starts(&codes) == 510, "{} starts", starts(&codes));
    let mut random = Random(0x5eed);
    for round in 0..8 {
        let mut says = Vec::new();
        let mut crashes = 0;
        for _ in 0..30 {
            let what = random.one(&[1, 2, 15, 128, 133, 133, 134, 139, 255, -1, -4, -6, -9, -11, -15]);
            crashes = if what == 133 { 0 } else { crashes + 1 };
            says.push(if crashes > 10 { 133 } else { what }.to_string());
            crashes %= 11;
        }
        says.push("0".into());
        both(&format!("random {round}"), "", &says.join(" "), &nothing, |s| {
            s.ends()?;
            Ok(vec![])
        })?;
    }
    let [mut kde, ours] = each("too many crashes", " --xwayland", &"1 ".repeat(20), &nothing, |s| {
        s.ends()?;
        Ok(vec![])
    })?;
    ensure!(starts(&ours) == 11 && kde.last().is_some_and(|l| l == "exit code: Some(Some(0))"), "{kde:#?}");
    kde.pop();
    kde.push("exit code: Some(Some(1))".into());
    same("too many crashes", [kde, ours])?;
    Ok(())
}

/// Programs that know how to do that connect again, and wait until the next compositor is there.
#[test]
#[ignore = "needs KDE's program"]
fn same_for_programs() -> Result<()> {
    let result = both("programs", " --xwayland", "", &nothing, |s| {
        s.ready(1)?;
        s.has_name()?;
        let x = s.all()?.iter().find_map(|l| Some(l.split_once("--xwayland-display :")?.1.split(' ').next()?.to_owned())).context("no X")?;
        let places = [s.world.folder.join("home/wayland-1"), format!("/tmp/.X11-unix/X{x}").into()];
        let mut says = Vec::new();
        for (times, place) in places.iter().chain(&places).enumerate() {
            let ask = |what: &[u8]| {
                let mut program = UnixStream::connect(place).context("nobody listens")?;
                program.set_read_timeout(Some(Duration::from_secs(10)))?;
                program.write_all(what)?;
                let mut answer = String::new();
                // One that has crashed says nothing.
                let _ = program.read_to_string(&mut answer);
                Ok::<_, anyhow::Error>(answer)
            };
            says.push(ask(b"a")?);
            says.push(ask(b"c")?);
            // From the first moment on. This one waits for the next compositor.
            says.push(ask(b"a")?);
            s.ready(times + 2)?;
        }
        s.quit()?;
        ensure!(UnixStream::connect(&places[0]).is_err() && UnixStream::connect(&places[1]).is_err(), "somebody still listens");
        Ok(says)
    })?;
    ensure!(result[..6] == ["1", "", "2", "2", "", "3"], "{result:#?}");
    Ok(())
}

fn watchdog(world: &mut World) -> Result<()> {
    world.variables.extend([("WATCHDOG_USEC".into(), "2000000".into()), ("WATCHDOG_PID".into(), "1".into())]);
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_for_one_that_hangs() -> Result<()> {
    let time = |name: &str, time: Duration, limits: [u64; 2]| {
        println!("{name}: {time:.1?}");
        ensure!(time >= Duration::from_millis(limits[0]) && time < Duration::from_millis(limits[1]), "{name}: {time:?}");
        Ok(())
    };
    both("it hangs", " --xwayland", "hang hang stay", &watchdog, |s| {
        s.ready(1)?;
        s.has_name()?;
        for times in [2, 3] {
            s.signal(Signal::HUP)?;
            time("the next one is there after", s.ready(times)?, [500, 2000])?;
        }
        s.quit()?;
        Ok(vec![])
    })?;
    both("the session ends while it hangs", "", "hang stay", &watchdog, |s| {
        s.ready(1)?;
        s.has_name()?;
        s.signal(Signal::HUP)?;
        thread::sleep(Duration::from_millis(100));
        time("all of it is over after", s.quit()?, [300, 5000])?;
        // Whether the next one has come so far that it hears about its end is a matter of milliseconds.
        fs::write(s.world.folder.join("home/seen"), "")?;
        Ok(vec![])
    })?;
    both("it hangs at the end", "", "hang", &watchdog, |s| {
        s.ready(1)?;
        s.has_name()?;
        time("it's gone after", s.quit()?, [15000, 17000])?;
        Ok(vec![])
    })?;
    Ok(())
}

/// What the original does wrong. If one of these fails for KDE's, it has learned something.
#[test]
#[ignore = "needs KDE's program"]
fn mistakes_of_kdes() -> Result<()> {
    let is_left = |s: &mut Session, times| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            if s.child.try_wait()?.is_some() || s.world.read("home/ready").unwrap_or_default().len() == times {
                return Ok::<_, anyhow::Error>(false);
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(true)
    };
    let [kde, ours] = each("a crash after it was told to start again", "", "stay stay", &nothing, |s| {
        s.ready(1)?;
        s.signal(Signal::HUP)?;
        s.ready(2)?;
        UnixStream::connect(s.world.folder.join("home/wayland-1"))?.write_all(b"c")?;
        let alone = is_left(s, 3)?;
        s.quit()?;
        Ok(vec![format!("alone: {alone}")])
    })?;
    ensure!([&*kde[0], &*ours[0]] == ["alone: true", "alone: false"] && starts(&ours) == 3, "{kde:#?}\n{ours:#?}");
    let missing = |w: &mut World| {
        w.variables.retain(|(name, _)| name != "PATH");
        w.variables.push(("PATH".into(), "/nowhere".into()));
        Ok(())
    };
    let [kde, ours] = each("no compositor", "", "", &missing, |s| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) && s.child.try_wait()?.is_none() {
            thread::sleep(Duration::from_millis(5));
        }
        println!("without a compositor: {:.1?}", start.elapsed());
        Ok(vec![])
    })?;
    ensure!(kde.last().is_some_and(|l| l == "exit code: None") && ours.last().is_some_and(|l| l == "exit code: Some(Some(1))"), "{kde:#?}\n{ours:#?}");
    println!("both mistakes are still there");
    Ok(())
}

/// Without a bus, or once it's gone, there is still a compositor.
#[test]
#[ignore = "needs KDE's program"]
fn same_without_a_bus() -> Result<()> {
    let nowhere = |w: &mut World| {
        w.variables.push(("DBUS_SESSION_BUS_ADDRESS".into(), "unix:path=/nowhere".into()));
        Ok(())
    };
    both("no bus", "", "1 stay", &nowhere, |s| {
        s.ready(1)?;
        s.quit()?;
        Ok(vec![])
    })?;
    both("the bus goes away", "", "stay stay", &nothing, |s| {
        s.has_name()?;
        s.ready(1)?;
        let bus = s.world.session.connect()?;
        let id = zbus::blocking::fdo::DBusProxy::new(&bus)?.get_connection_unix_process_id("org.freedesktop.DBus".try_into()?)?;
        kill_process(Pid::from_raw(id.try_into()?).context("no bus")?, Signal::KILL)?;
        thread::sleep(Duration::from_millis(300));
        let before = ticks(&s.child)?;
        UnixStream::connect(s.world.folder.join("home/wayland-1"))?.write_all(b"c")?;
        s.ready(2)?;
        thread::sleep(Duration::from_secs(1));
        let used = ticks(&s.child)? - before;
        ensure!(used < 20, "{used} ticks for nothing");
        s.quit()?;
        Ok(vec![])
    })?;
    Ok(())
}

fn ticks(child: &Child) -> Result<u64> {
    let stat = fs::read_to_string(format!("/proc/{}/stat", child.id()))?;
    Ok(stat.rsplit(") ").next().unwrap_or_default().split(' ').skip(11).take(2).filter_map(|t| t.parse::<u64>().ok()).sum())
}

fn memory(child: &Child) -> Result<String> {
    let all = fs::read_to_string(format!("/proc/{}/smaps_rollup", child.id()))?;
    let lines = all.lines().filter(|l| ["Rss", "Pss:", "Anonymous:"].iter().any(|n| l.starts_with(n))).map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "));
    Ok(lines.collect::<Vec<_>>().join(", "))
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    let _one = alone()?;
    for program in PROGRAMS {
        let (mut times, mut starts, mut last) = (Vec::new(), Vec::new(), String::new());
        for _ in 0..7 {
            let mut session = Session::new(program, " --xwayland", "", &nothing)?;
            let start = Instant::now();
            session.wait("no compositor", |s| Ok(s.world.read("home/seen").is_some()))?;
            starts.push(start.elapsed());
            times.push(start.elapsed() + session.has_name()?);
            session.ready(1)?;
            last = memory(&session.child)?;
            session.quit()?;
        }
        times.sort();
        starts.sort();
        println!("{program}: the compositor has started after {:.0?}, all is ready after {:.0?}, {last}", starts[3], times[3]);
    }
    Ok(())
}
