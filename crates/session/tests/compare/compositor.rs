// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What keeps the compositor alive, next to KDE's `kwin_wayland_wrapper`. The compositor is made up.
use super::{ALIVE, State, Systemd};
use anyhow::{Context, Result, ensure};
use rustix::process::{Pid, Signal, kill_process};
use saphirre_kde::testing::World;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::connection;

const PROGRAMS: [&str; 2] = ["/usr/bin/kwin_wayland_wrapper", "/work/target/release/saphirre-session compositor"];

/// Writes down what it gets, and does what it is told, one thing each time.
const COMPOSITOR: &str = r#"#!/usr/bin/python3 -I
import os, signal, socket, struct, sys, time
home = os.environ["HOME"]
args, seen = sys.argv[1:], []
names = {}
for name, value in zip(args, args[1:]):
    if name.endswith("fd"):
        s = socket.socket(fileno=int(value))
        listens = s.getsockopt(socket.SOL_SOCKET, socket.SO_ACCEPTCONN)
        seen.append(f"{name}: {s.getsockname()!r} {s.type.name} {listens} {os.get_inheritable(s.fileno())}")
        s.detach()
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
seen += [" ".join(args), f"{fds} files, restarts: {os.environ.get('KWIN_RESTART_COUNT')}", " ".join(sorted(k for k in os.environ if k in ("DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY")))]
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
if what != "stay":
    sys.exit(int(what))
def end(*_):
    open(home + "/seen", "a").write(f"told to end, socket there: {os.path.exists(os.environ['XDG_RUNTIME_DIR'] + '/wayland-1')}\n")
    sys.exit(0)
signal.signal(signal.SIGTERM, end)
open(home + "/ready", "a").write("x")
while True:
    time.sleep(1)
"#;

struct Session {
    world: World,
    state: Arc<Mutex<State>>,
    _systemd: zbus::blocking::Connection,
    child: Child,
}

impl Session {
    fn new(program: &str, arguments: &str, says: &str, prepare: &dyn Fn(&mut World) -> Result<()>) -> Result<Self> {
        let mut world = World::new("Europe/Berlin")?;
        let folder = world.folder.to_string_lossy().into_owned();
        world.variables.extend([("XDG_RUNTIME_DIR".into(), format!("{folder}/home")), ("PATH".into(), format!("{folder}/bin:/usr/bin"))]);
        // Qt wants nobody else to see what's in there.
        fs::set_permissions(world.folder.join("home"), fs::Permissions::from_mode(0o700))?;
        fs::create_dir_all(world.folder.join("bin"))?;
        world.write("bin/kwin_wayland", COMPOSITOR)?;
        fs::set_permissions(world.folder.join("bin/kwin_wayland"), fs::Permissions::from_mode(0o755))?;
        world.write("home/say", says)?;
        prepare(&mut world)?;
        let state = Arc::new(Mutex::new(State::default()));
        let others = world.session.connect()?;
        let systemd = Systemd { state: state.clone(), others, stays: true };
        let systemd = connection::Builder::address(&*world.session.address)?.serve_at("/org/freedesktop/systemd1", systemd)?.name("org.freedesktop.systemd1")?.build()?;
        let child = world.command(&format!("{program}{arguments}")).stdin(Stdio::null()).stderr(fs::File::create(world.folder.join("log"))?).spawn()?;
        Ok(Self { world, state, _systemd: systemd, child })
    }

    fn wait(&mut self, what: &str, mut is_there: impl FnMut(&mut Self) -> Result<bool>) -> Result<Duration> {
        let start = Instant::now();
        while !is_there(self)? {
            ensure!(start.elapsed() < Duration::from_secs(15), "{what}: {}", self.world.read("log").unwrap_or_default());
            thread::sleep(Duration::from_millis(1));
        }
        Ok(start.elapsed())
    }

    fn has_name(&mut self) -> Result<Duration> {
        let bus = self.world.session.connect()?;
        let names = zbus::blocking::fdo::DBusProxy::new(&bus)?;
        let time = self.wait("no name", |_| Ok(names.name_has_owner(ALIVE.try_into()?)?))?;
        // It can't do anything, but whoever asks gets an answer.
        let start = Instant::now();
        bus.call_method(Some(ALIVE), "/", Some("org.freedesktop.DBus.Peer"), "Ping", &())?;
        ensure!(bus.call_method(Some(ALIVE), "/x", Some("org.example"), "Nothing", &()).is_err(), "it does something");
        ensure!(start.elapsed() < Duration::from_secs(2), "it answers after {:?}", start.elapsed());
        Ok(time)
    }

    fn ready(&mut self, times: usize) -> Result<Duration> { self.wait("no compositor", |s| Ok(s.world.read("home/ready").unwrap_or_default().len() == times)) }

    fn signal(&self, signal: Signal) -> Result<()> { Ok(kill_process(Pid::from_child(&self.child), signal)?) }

    fn ends(&mut self) -> Result<Duration> { self.wait("no end", |s| Ok(s.child.try_wait()?.is_some())) }

    /// What the compositor and systemd have seen, and what is left over
    fn all(&self) -> Result<Vec<String>> {
        let folder = self.world.folder.to_string_lossy().into_owned();
        let hide = |t: &str| {
            let t = t.replace(&folder, "FOLDER");
            t.split_once("xauth_").map_or_else(|| t.clone(), |(before, _)| format!("{before}xauth_"))
        };
        let mut all: Vec<_> = self.world.read("home/seen").unwrap_or_default().lines().map(hide).collect();
        let state = self.state.lock().expect("state");
        all.extend(state.lists.iter().map(|(k, v)| format!("{k}: {:?}", v.iter().map(|l| hide(l)).collect::<Vec<_>>())));
        let mut files = BTreeSet::new();
        for place in [self.world.folder.join("home"), "/tmp".into(), "/tmp/.X11-unix".into()] {
            files.extend(fs::read_dir(&place)?.flatten().map(|f| hide(&f.path().to_string_lossy())).filter(|n| ["wayland", "xauth", "/X", "/.X"].iter().any(|p| n.contains(p))));
        }
        all.push(format!("files: {files:?}"));
        Ok(all)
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
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn both(name: &str, arguments: &str, says: &str, prepare: &dyn Fn(&mut World) -> Result<()>, mut then: impl FnMut(&mut Session) -> Result<Vec<String>>) -> Result<Vec<String>> {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    fs::create_dir_all("/tmp/.X11-unix")?;
    fs::set_permissions("/tmp/.X11-unix", fs::Permissions::from_mode(0o1777))?;
    let mut results = Vec::new();
    for program in PROGRAMS {
        let mut session = Session::new(program, arguments, says, prepare)?;
        let mut run = || {
            let mut all = then(&mut session)?;
            all.extend(session.all()?);
            Ok::<_, anyhow::Error>(all)
        };
        let result = run().with_context(|| format!("{name}: {program}"));
        let _ = session.child.kill();
        let _ = session.child.wait();
        results.push(result?);
    }
    let count = |all: &[String]| all.iter().fold(BTreeMap::new(), |mut m, l| { *m.entry(l.clone()).or_insert(0) += 1; m });
    let (kde, ours) = (count(&results[0]), count(&results[1]));
    ensure!(kde == ours, "{name}:\nKDE: {:#?}\nours: {:#?}", results[0], results[1]);
    println!("{name}: {} lines are the same", ours.len());
    Ok(results.remove(1))
}

#[test]
#[ignore = "needs KDE's program"]
fn same_compositor() -> Result<()> {
    let nothing = |_: &mut World| Ok(());
    let normal = both("with X", " --xwayland --more things", "", &nothing, |s| {
        s.has_name()?;
        s.ready(1)?;
        let there = s.all()?;
        s.signal(Signal::TERM)?;
        s.ends()?;
        Ok(there)
    })?;
    ensure!(normal.iter().any(|l| l.contains("--xwayland-xauthority FILE --xwayland --more things")) && normal.last().is_some_and(|l| l == "files: {\"/tmp/.X11-unix\"}"), "{normal:#?}");
    both("without X", "", "", &nothing, |s| {
        s.has_name()?;
        s.ready(1)?;
        s.signal(Signal::TERM)?;
        s.ends()?;
        Ok(vec![])
    })?;
    let crashes = both("crashes", " --xwayland", "-11 1 133 -6 stay", &nothing, |s| {
        s.ready(1)?;
        s.has_name()?;
        s.signal(Signal::HUP)?;
        s.ready(2)?;
        s.signal(Signal::TERM)?;
        s.ends()?;
        Ok(vec![])
    })?;
    ensure!(crashes.iter().filter(|l| l.contains("files, restarts")).count() == 6, "{crashes:#?}");
    both("it ends by itself", " --xwayland", "2 0", &nothing, |s| {
        s.ends()?;
        Ok(vec![])
    })?;
    let gives_up = both("too many crashes", " --xwayland", &"1 ".repeat(20), &nothing, |s| {
        s.ends()?;
        Ok(vec![])
    })?;
    ensure!(gives_up.iter().filter(|l| l.contains("files, restarts")).count() == 11, "{gives_up:#?}");
    // Others are there already, or have left something behind.
    let free = free_numbers();
    let [taken, left, odd, next] = free;
    let others = |w: &mut World| {
        fs::write(format!("/tmp/.X{taken}-lock"), format!("{:10}\n", std::process::id()))?;
        fs::write(format!("/tmp/.X{left}-lock"), "  99999999\n")?;
        fs::write(format!("/tmp/.X{odd}-lock"), "nonsense\n")?;
        fs::write(format!("/tmp/.X11-unix/X{left}"), "")?;
        w.write("home/wayland-1", "")?;
        w.write("home/wayland-1.lock", "")
    };
    let after = both("others", " --xwayland", "", &others, |s| {
        s.has_name()?;
        s.ready(1)?;
        s.signal(Signal::TERM)?;
        s.ends()?;
        for number in [taken, odd] {
            fs::remove_file(format!("/tmp/.X{number}-lock"))?;
        }
        Ok(vec![])
    })?;
    ensure!(after.iter().any(|l| l.contains(&format!("--xwayland-display :{left} ")) && l.contains(&format!("--xwayland-init-display :{next}"))), "{after:#?}");
    both("no folder for X", " --xwayland", "", &|_| Ok(fs::remove_dir_all("/tmp/.X11-unix")?), |s| {
        s.has_name()?;
        s.ready(1)?;
        s.signal(Signal::TERM)?;
        s.ends()?;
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
    }, |s| {
        s.has_name()?;
        s.ready(1)?;
        s.signal(Signal::TERM)?;
        s.ends()?;
        Ok(vec![])
    })?;
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost_of_the_compositors_keeper() -> Result<()> {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    fs::create_dir_all("/tmp/.X11-unix")?;
    fs::set_permissions("/tmp/.X11-unix", fs::Permissions::from_mode(0o1777))?;
    for program in PROGRAMS {
        let mut times = Vec::new();
        let mut memory = String::new();
        for _ in 0..5 {
            let mut session = Session::new(program, " --xwayland", "", &|_| Ok(()))?;
            times.push(session.has_name()?);
            session.ready(1)?;
            memory = super::memory(&session.child)?;
            session.signal(Signal::TERM)?;
            session.ends()?;
        }
        times.sort();
        println!("{program}: ready after {:.0?}, {memory}", times[2]);
    }
    Ok(())
}
