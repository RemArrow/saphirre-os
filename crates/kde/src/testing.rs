// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A service on buses of its own, with files, a time zone and a clock of its own. See tests/services/compare.sh.
pub mod pretend;

use anyhow::{Context, Result, ensure};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Once, OnceLock};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use std::thread;
use zbus::blocking::{Connection, connection};

/// Ends the test after this time, wherever it hangs. Everybody else waits for their turn.
pub fn limit(time: Duration) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        thread::spawn(move || {
            thread::sleep(time);
            eprintln!("the test hangs: it has taken {time:?}");
            std::process::exit(1);
        });
    });
}

pub struct Bus {
    pub address: String,
    daemon: Child,
}

impl Bus {
    fn new(folder: &Path, name: &str) -> Result<Self> {
        let config = folder.join(format!("{name}.conf"));
        fs::write(&config, format!(
            "<busconfig><type>session</type><listen>unix:path={}</listen><policy context='default'><allow send_destination='*' eavesdrop='true'/>\
             <allow eavesdrop='true'/><allow own='*'/><allow user='*'/></policy><servicedir>{}</servicedir></busconfig>", folder.join(name).display(), folder.join("services").display()))?;
        let mut daemon = Command::new("dbus-daemon").arg("--nofork").arg("--print-address").arg("--config-file").arg(config).stdout(Stdio::piped()).spawn()?;
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().context("no output")?).read_line(&mut address)?;
        Ok(Self { address: address.trim().into(), daemon })
    }

    pub fn connect(&self) -> Result<Connection> { Ok(connection::Builder::address(&*self.address)?.method_timeout(Duration::from_secs(15)).build()?) }
}

impl Bus {
    fn end(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

impl Drop for Bus {
    fn drop(&mut self) { self.end(); }
}

/// What KDE's programs need so that nobody has to look at their windows (`LD_PRELOAD`)
pub const WINDOWS: &str = "/tmp/ask.so";
/// Programs of ours look for the one that shows windows next to themselves.
pub const OURS: &str = "/tmp/ours";

/// In place of our window. Answers are only for the fields that people can change, like those for KDE's.
const WINDOW: &str = r#"#!/usr/bin/python3 -I
import json, os, re, select, sys
home = os.environ["HOME"]
line = b""
while not line.endswith(b"\n"):
    line += os.read(0, 1) or sys.exit()
with open(home + "/asked", "ab") as f:
    f.write(line)
fields = json.loads(line)["fields"]
mine = f"{home}/say"
while True:
    # The service closes the window.
    if select.select([0], [], [], 0.01)[0] and not os.read(0, 100):
        open(home + "/closed", "a").write("x")
        sys.exit()
    try:
        os.rename(mine, f"{home}/said-{os.getpid()}")
        break
    except FileNotFoundError:
        pass
with open(f"{home}/said-{os.getpid()}") as f:
    says = json.load(f)
if says:
    texts = says.get("texts", [])
    says["texts"] = texts = [f["text"] if f["fixed"] or not texts else texts.pop(0) for f in fields]
    if all(re.fullmatch(f["pattern"] or "(?s:.*)", t) and (not f["again"] or t == texts[i - 1]) for i, (f, t) in enumerate(zip(fields, texts))):
        os.write(0, json.dumps(says).encode() + b"\n")
"#;

/// Both kinds of windows write their questions into `home/asked`, and take the answer from `home/say`. This program of
/// ours comes to a place where it finds the window.
pub fn windows(program: &str) -> Result<()> {
    static ONCE: OnceLock<bool> = OnceLock::new();
    let is_done = *ONCE.get_or_init(|| {
        let flags = Command::new("pkg-config").args(["--cflags", "--libs", "Qt6Widgets"]).output().expect("pkg-config");
        let flags = String::from_utf8_lossy(&flags.stdout).into_owned();
        let kde = ["-I/usr/include/KF6/KWidgetsAddons", "-lKF6WidgetsAddons"];
        let built = Command::new("g++").args(["-O1", "-shared", "-fPIC", "-o", WINDOWS, "/src/tests/services/ask.cpp"]).args(flags.split_whitespace()).args(kde).status();
        // The texts of both are German.
        let _ = Command::new("localedef").args(["-i", "de_DE", "-f", "UTF-8", "de_DE.UTF-8"]).output();
        fs::create_dir_all(OURS).expect("folder");
        fs::write(format!("{OURS}/script"), WINDOW).expect("script");
        // Not by ourselves: what another thread starts meanwhile would hold them open, and they'd be busy.
        let copy = |from: &str, to: &str| Command::new("install").args([from, &format!("{OURS}/{to}")]).status().is_ok_and(|s| s.success());
        let is_copied = copy(&format!("{OURS}/script"), "ask-window") && copy(&format!("/work/target/release/saphirre-{program}"), program);
        built.is_ok_and(|b| b.success()) && is_copied
    });
    ensure!(is_done, "no windows");
    Ok(())
}

pub struct World {
    pub folder: PathBuf,
    pub session: Bus,
    pub system: Bus,
    pub zone: String,
    /// More variables for the programs.
    pub variables: Vec<(String, String)>,
    clock: File,
    child: Option<Child>,
}

impl World {
    pub fn new(zone: &str) -> Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // Not in /tmp, because some services ignore what is there.
        let folder = Path::new("/run").join(format!("world-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        for inside in ["config", "state", "system", "home", "services"] {
            fs::create_dir_all(folder.join(inside))?;
        }
        let clock = File::options().read(true).write(true).create(true).truncate(true).open(folder.join("clock"))?;
        let world = Self { session: Bus::new(&folder, "session")?, system: Bus::new(&folder, "sys")?, zone: zone.into(), variables: Vec::new(), clock, child: None, folder };
        world.set_clock(1_800_000_000)?;
        Ok(world)
    }

    /// Seconds since 1970, for the program. It doesn't hear about it, only sees it when it looks.
    pub fn set_clock(&self, time: i64) -> Result<()> { Ok(self.clock.write_all_at(&(time * 1_000_000_000).to_ne_bytes(), 0)?) }

    pub fn write(&self, file: &str, text: &str) -> Result<()> { Ok(fs::write(self.folder.join(file), text)?) }

    pub fn read(&self, file: &str) -> Option<String> { fs::read_to_string(self.folder.join(file)).ok() }

    /// The program may have arguments.
    pub fn command(&self, program: &str) -> Command {
        let mut words = program.split(' ');
        let mut c = Command::new(words.next().unwrap_or_default());
        c.args(words);
        c.env("DBUS_SESSION_BUS_ADDRESS", &self.session.address).env("DBUS_SYSTEM_BUS_ADDRESS", &self.system.address);
        c.env("XDG_CONFIG_HOME", self.folder.join("config")).env("XDG_STATE_HOME", self.folder.join("state")).env("XDG_CONFIG_DIRS", self.folder.join("system"));
        c.env("HOME", self.folder.join("home")).env("TZ", &self.zone).env("CLOCK", self.folder.join("clock")).env("LD_PRELOAD", "/tmp/clock.so");
        c.env("XDG_CURRENT_DESKTOP", "KDE");
        c.envs(self.variables.iter().map(|(name, value)| (name, value)));
        c
    }

    /// Start the program, and wait until it has its name.
    pub fn start(&mut self, program: &str, name: &str) -> Result<Connection> {
        let bus = self.session.connect()?;
        self.child = Some(self.command(program).stderr(File::create(self.folder.join("log"))?).spawn()?);
        let proxy = zbus::blocking::fdo::DBusProxy::new(&bus)?;
        let start = Instant::now();
        while !proxy.name_has_owner(name.try_into()?)? {
            ensure!(start.elapsed() < Duration::from_secs(10), "{program} did not start: {}", self.read("log").unwrap_or_default());
            thread::sleep(Duration::from_millis(5));
        }
        Ok(bus)
    }

    /// End the program that `start` started, and begin anew with this one.
    pub fn restart(&mut self, program: &str, name: &str) -> Result<Connection> {
        self.stop();
        let bus = self.session.connect()?;
        let proxy = zbus::blocking::fdo::DBusProxy::new(&bus)?;
        while proxy.name_has_owner(name.try_into()?)? {
            thread::sleep(Duration::from_millis(5));
        }
        self.start(program, name)
    }

    /// Memory of its own and shared with nobody in kB, and time on the processor in ms.
    pub fn cost(&self) -> Result<(u64, u64, u64)> {
        let id = self.child.as_ref().context("not running")?.id();
        let memory = fs::read_to_string(format!("/proc/{id}/smaps_rollup"))?;
        let number = |key: &str| memory.lines().filter(|l| l.starts_with(key)).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum();
        let stat = fs::read_to_string(format!("/proc/{id}/stat"))?;
        let ticks: u64 = stat.rsplit(") ").next().unwrap_or_default().split(' ').skip(11).take(2).filter_map(|t| t.parse::<u64>().ok()).sum();
        Ok((number("Private"), number("Rss:"), ticks * 10))
    }

    /// The way that the end of a session ends it
    pub fn quit(&mut self) -> Result<bool> {
        let Some(child) = self.child.as_mut() else { return Ok(false) };
        ensure!(Command::new("kill").arg(child.id().to_string()).status()?.success(), "it's gone");
        for _ in 0..500 {
            if child.try_wait()?.is_some() {
                self.child = None;
                return Ok(true);
            }
            thread::sleep(Duration::from_millis(10));
        }
        Ok(false)
    }

    pub fn running(&mut self) -> bool { self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) }

    /// How it ended and what it said.
    pub fn end(&mut self) -> String {
        let status = self.child.as_mut().and_then(|c| c.try_wait().ok().flatten());
        format!("{status:?} {}", self.read("log").unwrap_or_default())
    }

    pub fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        self.stop();
        // They'd complain about their files.
        self.session.end();
        self.system.end();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// Numbers that are the same every time.
pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % limit.max(1)
    }

    pub fn range(&mut self, from: f64, to: f64) -> f64 { from + (to - from) * self.below(1 << 50) as f64 / (1u64 << 50) as f64 }

    pub fn one<T: Clone>(&mut self, of: &[T]) -> T { of[self.below(of.len() as u64) as usize].clone() }
}

/// Interfaces with their methods, signals, properties and types, without names of arguments and Qt's remarks.
pub fn interface(bus: &Connection, service: &str, path: &str) -> Result<Vec<String>> {
    let reply = bus.call_method(Some(service), path, Some("org.freedesktop.DBus.Introspectable"), "Introspect", &())?;
    let xml: String = reply.body().deserialize()?;
    let (mut out, mut place, mut member) = (Vec::new(), String::new(), String::new());
    let value = |tag: &str, key: &str| tag.split_once(&format!("{key}=\"")).and_then(|(_, r)| Some(r.split_once('"')?.0.to_owned())).unwrap_or_default();
    let mut depth = 0;
    for tag in xml.split('<') {
        // Some describe what is below as well.
        depth += i32::from(tag.starts_with("node ") || tag.starts_with("node>")) - i32::from(tag.starts_with("/node") || (tag.starts_with("node ") && tag.contains("/>")));
        if depth > 1 && !tag.starts_with("node ") {
            continue;
        }
        match tag.split([' ', '>', '/']).next() {
            Some("interface") => place = value(tag, " name"),
            Some(kind @ ("method" | "signal" | "property")) => {
                member = format!("{place} {kind} {} {} {}", value(tag, " name"), value(tag, " type"), value(tag, " access"));
                out.push(member.trim_end().to_owned());
            }
            Some("arg") => {
                let way = if member.contains(" signal ") { String::new() } else { value(tag, " direction") };
                if let Some(last) = out.last_mut() {
                    // What goes in comes first.
                    let new = format!(" {}:{}", if way.is_empty() { "out" } else { &*way }, value(tag, " type"));
                    let at = if way == "in" { last.find(" out:").unwrap_or(last.len()) } else { last.len() };
                    last.insert_str(at, &new);
                }
            }
            // Only what is right below.
            Some("node") if !value(tag, " name").is_empty() && !out.is_empty() && depth == if tag.contains("/>") { 1 } else { 2 } => out.push(format!("node {}", value(tag, " name"))),
            _ => {}
        }
    }
    out.retain(|l| !l.starts_with("org.freedesktop.DBus."));
    out.sort();
    Ok(out)
}
