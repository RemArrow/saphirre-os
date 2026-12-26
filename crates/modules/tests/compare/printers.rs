// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Printers without paper, ink or drivers. The test is the printing system, and somebody who clicks on the messages.
use super::questions::{answer, desk};
use super::{ALONE, Log, PROGRAMS, begin_with, settled};
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use zbus::blocking::{Connection, connection};
use zbus::{fdo, interface};

const ONLY: [&str; 2] = ["statusnotifierwatcher", "printmanager"];
const NOTIFIER: &str = "/org/cups/cupsd/Notifier";
const FRESH: [&str; 3] = ["com.redhat.NewPrinterNotification", "/com/redhat/NewPrinterNotification", "com.redhat.NewPrinterNotification"];
const NAMES: [&str; 4] = ["Office", "Büro_2", "Old<b>One", "gone"];

const NUMBER: u8 = 0x21;
const ENUM: u8 = 0x23;
const TEXT: u8 = 0x41;
const NAME: u8 = 0x42;
const URI: u8 = 0x45;
/// Name, kind, values
type Attributes = Vec<(String, u8, Vec<Vec<u8>>)>;

fn number(name: &str, kind: u8, values: &[i32]) -> (String, u8, Vec<Vec<u8>>) { (name.into(), kind, values.iter().map(|v| v.to_be_bytes().into()).collect()) }

fn text(name: &str, kind: u8, values: &[&str]) -> (String, u8, Vec<Vec<u8>>) { (name.into(), kind, values.iter().map(|v| v.as_bytes().into()).collect()) }

/// What it knows about its printers
type Printers = Arc<Mutex<BTreeMap<String, Attributes>>>;

fn read(message: &[u8]) -> Option<(Attributes, &[u8])> {
    let (mut all, mut rest) = (Attributes::new(), message.get(8..)?);
    loop {
        let (&kind, after) = rest.split_first()?;
        rest = after;
        if kind == 3 {
            return Some((all, rest));
        }
        if kind < 0x10 {
            continue;
        }
        let mut part = || {
            let len = usize::from(u16::from_be_bytes([*rest.first()?, *rest.get(1)?]));
            let part = rest.get(2..2 + len)?;
            rest = &rest[2 + len..];
            Some(part.to_vec())
        };
        let (name, value) = (part()?, part()?);
        if name.is_empty() { all.last_mut()?.2.push(value) } else { all.push((String::from_utf8(name).ok()?, kind, vec![value])) }
    }
}

/// KDE's writes some names as they are.
fn plain(address: &str) -> String { address.replace("%C3%BC", "ü").replace("%3C", "<").replace("%3E", ">") }

/// What it says to a message, and what matters in it
fn reply(message: &[u8], printers: &Printers) -> Option<(Vec<u8>, Option<String>)> {
    let (asked, file) = read(message)?;
    let words = |name: &str| asked.iter().find(|a| a.0 == name).map(|a| a.2.iter().map(|v| String::from_utf8_lossy(v).into_owned()).collect::<Vec<_>>()).unwrap_or_default();
    let what = message[3];
    let uri = plain(words("printer-uri").first()?);
    let printer = uri.rsplit('/').next()?.to_owned();
    let mut wanted = words("requested-attributes");
    wanted.sort();
    let mut line = Some(format!("{what:#x} {printer:?} {:?} {wanted:?} {:?} {:?} {:?} {}", words("requesting-user-name"), words("notify-events"), words("notify-recipient-uri"), words("job-name"), file.len()));
    let (mut status, mut group, mut answer) = (0_u16, 4, Attributes::new());
    match what {
        0x0b => {
            match printers.lock().expect("printers").get(&printer) {
                Some(all) => answer = all.iter().filter(|a| wanted.contains(&a.0)).cloned().collect(),
                None => status = 0x406,
            }
            // KDE's library also wants to know which computer the printer belongs to.
            if wanted.iter().any(|w| w == "printer-uri-supported") {
                answer.push(text("printer-uri-supported", URI, &[&*words("printer-uri")[0]]));
                line = None;
            }
        }
        0x16 => (group, answer) = (6, vec![number("notify-subscription-id", NUMBER, &[7])]),
        _ => {}
    }
    let mut out = vec![2, 0];
    out.extend(status.to_be_bytes());
    out.extend(&message[4..8]);
    out.push(1);
    let mut all = vec![text("attributes-charset", 0x47, &["utf-8"]), text("attributes-natural-language", 0x48, &["en"])];
    let own = all.len();
    all.extend(answer);
    for (i, (name, kind, values)) in all.iter().enumerate() {
        if i == own {
            out.push(group);
        }
        for (j, value) in values.iter().enumerate() {
            let name = if j == 0 { name.as_bytes() } else { b"" };
            out.push(*kind);
            for part in [name, value] {
                out.extend((part.len() as u16).to_be_bytes());
                out.extend(part);
            }
        }
    }
    out.push(3);
    Some((out, line))
}

fn serve(stream: UnixStream, printers: &Printers, log: &Log) -> Result<()> {
    let (mut lines, mut out) = (BufReader::new(stream.try_clone()?), stream);
    loop {
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            if lines.read_line(&mut head)? == 0 {
                return Ok(());
            }
        }
        let small = head.to_lowercase();
        let value = |key: &str| small.lines().find_map(|l| l.strip_prefix(key)).map(|v| v.trim().to_owned());
        if value("expect:").is_some() {
            out.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        }
        let mut message = vec![0; value("content-length:").map_or(Ok(0), |l| l.parse())?];
        lines.read_exact(&mut message)?;
        let (answer, line) = if head.starts_with("GET") {
            let what = plain(head.split(' ').nth(1).context("nothing")?);
            (format!("this is {what}").into_bytes(), Some(format!("GET {what}")))
        } else {
            reply(&message, printers).context("a strange message")?
        };
        log.lock().expect("log").extend(line);
        out.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\n\r\n", answer.len()).as_bytes())?;
        out.write_all(&answer)?;
        if value("connection:").is_some_and(|c| c == "close") {
            return Ok(());
        }
    }
}

/// Knows which programs a driver needs.
struct Config {
    log: Log,
    missing: Arc<Mutex<Option<Vec<String>>>>,
}

#[interface(name = "org.fedoraproject.Config.Printing")]
impl Config {
    fn missing_executables(&self, file: &str) -> fdo::Result<Vec<String>> {
        self.log.lock().expect("log").push(format!("driver {:?}", fs::read_to_string(file).ok()));
        self.missing.lock().expect("missing").clone().ok_or_else(|| fdo::Error::Failed("nobody knows".into()))
    }
}

struct Side {
    world: World,
    panel: Connection,
    messages: Log,
    asked: Log,
    system: Connection,
    _config: Connection,
    _bus: Connection,
    /// What is on the screen
    open: Vec<(String, u32)>,
}

fn side(program: &str, printers: &Printers, missing: &Arc<Mutex<Option<Vec<String>>>>) -> Result<Side> {
    let (mut world, panel, messages) = desk(program, &ONLY)?;
    let (socket, asked) = (world.folder.join("cups.sock"), Log::default());
    let listener = UnixListener::bind(&socket)?;
    let (all, log) = (printers.clone(), asked.clone());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (all, log) = (all.clone(), log.clone());
            thread::spawn(move || {
                if let Err(e) = serve(stream, &all, &log) {
                    log.lock().expect("log").push(format!("broken: {e:#}"));
                }
            });
        }
    });
    world.variables.push(("CUPS_SERVER".into(), socket.to_string_lossy().into()));
    let config = Config { log: asked.clone(), missing: missing.clone() };
    let config = connection::Builder::address(&*world.session.address)?.name("org.fedoraproject.Config.Printing")?.serve_at("/org/fedoraproject/Config/Printing", config)?.build()?;
    let bus = begin_with(&mut world, program, &ONLY)?;
    let system = world.system.connect()?;
    Ok(Side { world, panel, messages, asked, system, _config: config, _bus: bus, open: Vec::new() })
}

impl Side {
    /// What has happened since the last time
    fn news(&mut self) -> Result<Vec<String>> {
        let mut all: Vec<_> = self.asked.lock().expect("log").drain(..).collect();
        for line in self.messages.lock().expect("log").drain(..) {
            if let Some(id) = line.strip_prefix("close ") {
                let id: u32 = id.parse()?;
                // After a click, KDE's closes what is already gone.
                if let Some(at) = self.open.iter().position(|(_, i)| *i == id) {
                    all.push(format!("closes {}", self.open.remove(at).0));
                }
            } else {
                let (id, text) = line.split_once(": ").context("no number")?;
                self.open.push((text.into(), id.parse()?));
                all.push(text.into());
            }
        }
        let started = self.world.folder.join("home/started");
        if let Ok(text) = fs::read_to_string(&started) {
            fs::remove_file(started)?;
            all.extend(text.lines().map(|l| format!("starts {l}")));
        }
        all.sort();
        self.open.sort();
        Ok(all)
    }
}

/// Paper, ink and drivers, as good or bad as it gets
fn printer(r: &mut Random) -> Attributes {
    let state = r.one(&[3, 3, 4, 5]);
    let mut all = vec![
        number("printer-state", ENUM, &[state]),
        text("printer-info", TEXT, &[r.one(&["Office <printer>", "A & B", "Drucker"])]),
        text("printer-state-message", TEXT, &[r.one(&["", "", "is Offline now", "Paused", "ready"])]),
        number("printer-type", ENUM, &[4]),
    ];
    if r.below(3) > 0 {
        all.push(text("printer-make-and-model", TEXT, &[r.one(&["HP DeskJet", "Generic PCL <6>"])]));
    }
    let count = r.below(4) as usize;
    if count > 0 {
        let mut levels = |of: &[i32]| Vec::from_iter((0..count).map(|_| r.one(of)));
        let (now, low, high) = (levels(&[-1, 0, 1, 3, 4, 50, 90, 99, 100]), levels(&[0, 0, 1, 10]), levels(&[100, 100, 90, 101]));
        let mut names = |of: &[&'static str]| Vec::from_iter((0..count).map(|_| r.one(of)));
        let (kinds, inks) = (names(&["toner", "waste-ink", "ink"]), names(&["Black", "Cyan & Blue", "Waste <box>"]));
        all.extend([number("marker-levels", NUMBER, &now), number("marker-low-levels", NUMBER, &low), number("marker-high-levels", NUMBER, &high), text("marker-names", NAME, &inks)]);
        // Some printers forget something.
        let less = if r.below(6) == 0 { 1 } else { 0 };
        if count > less {
            all.push(text("marker-types", 0x44, &kinds[less..]));
        }
    }
    all
}

#[test]
#[ignore = "needs KDE's program"]
fn same_printers() -> Result<()> {
    let steps = std::env::var("STEPS").ok().and_then(|s| s.parse().ok()).unwrap_or(60_usize);
    let mut shown = BTreeMap::<String, usize>::new();
    for seed in 1..=2 {
        let mut r = Random(seed);
        let (printers, missing) = (Printers::default(), Arc::new(Mutex::new(None)));
        let mut sides = [side(PROGRAMS[0], &printers, &missing)?, side(ALONE, &printers, &missing)?];
        thread::sleep(Duration::from_millis(300));
        // KDE's changes its wish while it starts.
        let wishes = sides.each_mut().map(|s| s.news().map(|n| n.into_iter().rfind(|l| l.starts_with("0x16"))));
        let [theirs, ours] = wishes;
        let (theirs, ours) = (theirs?, ours?);
        ensure!(theirs.is_some() && theirs == ours, "{theirs:?}\n{ours:?}");
        let mut done = Vec::new();
        for _ in 0..steps {
            let name = r.one(&NAMES);
            if name != "gone" && r.below(2) == 0 {
                printers.lock().expect("printers").insert(name.into(), printer(&mut r));
            }
            let job = r.below(4) as u32 + 1;
            let step = match r.below(10) {
                kind @ 0..6 => {
                    let what = ["JobCreated", "JobCreated", "JobProgress", "JobProgress", "JobProgress", "JobCompleted"][kind as usize];
                    let words = r.one(&["Job created.", "", "Unable to locate printer \"x\".", "The printer is unavailable <now>.", "Printing page 1"]);
                    let (state, reasons) = (r.one(&[3_u32, 4, 4, 5]), r.one(&["none", "offline-report", "Paused", "media-empty", "cups-shutdown"]));
                    let body = (words, format!("ipp://localhost/printers/{name}"), name, state, reasons, true, job, 3_u32, "job-incoming", "letter.pdf", 0_u32);
                    for side in &sides {
                        side.system.emit_signal(None::<&str>, NOTIFIER, "org.cups.cupsd.Notifier", what, &body)?;
                    }
                    format!("{what} {body:?}")
                }
                6 | 7 => {
                    *missing.lock().expect("missing") = r.one(&[Some(vec![]), Some(vec![]), Some(vec![]), Some(vec!["hpijs".to_owned(), "a&b".to_owned()]), None]);
                    let name = r.one(&[name, name, "usb://Maker/Model?serial=1"]);
                    let body = (r.below(4) as i32, name, r.one(&["HP", "HP", ""]), r.one(&["PSC <1400>", ""]), r.one(&["A printer", ""]), "PCL");
                    for side in &sides {
                        side.system.call_method(Some(FRESH[0]), FRESH[1], Some(FRESH[2]), "NewPrinter", &body)?;
                    }
                    format!("NewPrinter {body:?}")
                }
                _ => {
                    let count = sides[0].open.len() as u64;
                    if count == 0 {
                        continue;
                    }
                    let (which, button) = (r.below(count) as usize, r.below(4));
                    let text = sides[0].open[which].0.clone();
                    let button = match button {
                        _ if text.contains("\"default\"") => (button > 0).then_some("default"),
                        1 | 3 if text.contains("[\"1\"") => Some("1"),
                        2 if text.contains("\"2\"") => Some("2"),
                        _ => None,
                    };
                    for side in &mut sides {
                        let (_, id) = side.open.remove(which);
                        answer(&side.panel, id, button)?;
                    }
                    format!("{button:?} on {text}")
                }
            };
            done.push(step);
            thread::sleep(Duration::from_millis(60));
            let mut all = [Vec::new(), Vec::new()];
            settled(|| {
                thread::sleep(Duration::from_millis(15));
                for (side, all) in sides.iter_mut().zip(&mut all) {
                    all.extend(side.news()?);
                    all.sort();
                }
                Ok((all.clone(), all[0] == all[1]))
            }, None)?;
            let [theirs, ours] = &all;
            ensure!(theirs == ours, "seed {seed}: {done:#?}\nKDE's: {theirs:#?}\nours: {ours:#?}\n{}", sides[1].world.read("log").unwrap_or_default());
            for line in ours {
                *shown.entry(line.split([' ', '"']).next().unwrap_or_default().into()).or_default() += 1;
            }
        }
        for side in &mut sides {
            ensure!(side.world.running(), "{}", side.world.end());
        }
    }
    println!("{} steps, 0 differ: {shown:?}", steps * 2);
    Ok(())
}
