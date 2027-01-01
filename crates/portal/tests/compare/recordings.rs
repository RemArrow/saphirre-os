// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Screens and windows for programs, next to KDE's. Each side has a compositor and a PipeWire of its own, both real, on
//! screens that nobody sees. What counts is what PipeWire has: a recording that anybody could look at.
use super::questions::{Desk, handle, list};
use super::*;
use saphirre_kde::plain::plain as unformatted;
use saphirre_portal::restore::{Kept, REGION, VIRTUAL};
use serde_json::{Value as Json, json};
use std::process::{Child, ChildStdin, ChildStdout};
use zbus::message::Header;

const KDE_THERE: [&str; 2] = ["/usr/bin/env QT_QPA_PLATFORM=wayland WAYLAND_DISPLAY=stage WAYLAND_DEBUG=client /usr/lib/xdg-desktop-portal-kde", KDE[1]];
const OURS_THERE: [&str; 2] = ["/usr/bin/env QT_QPA_PLATFORM=wayland WAYLAND_DISPLAY=stage WAYLAND_DEBUG=client /run/watched/portal 2", OURS[1]];
const PART: &str = "ScreenCast";
const SECOND: Duration = Duration::from_secs(1);
const PROGRAMS: [&str; 4] = ["org.example.Known", "org.example.Unknown", "", "org.example.<b>Odd</b>"];
const ALLOW: &str = "Allow the application to do this without asking next time";

fn build() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let script = "set -e; g++ -std=c++20 -O1 -fPIC -o /tmp/window /src/tests/services/window.cpp $(pkg-config --cflags --libs Qt6Gui)
            gcc -O1 -o /tmp/watch /src/tests/services/watch.c $(pkg-config --cflags --libs libpipewire-0.3)
            mkdir -p /run/watched; cp /work/target/release/saphirre-portal /run/watched/portal
            printf '#!/bin/sh\nexec env -u WAYLAND_DEBUG /run/ours/portal-window\n' > /run/watched/portal-window; chmod +x /run/watched/portal-window";
        assert!(Command::new("bash").args(["-c", script]).status().is_ok_and(|s| s.success()), "no windows, or nobody who looks at them");
    });
}

/// In place of the panel: which signs there are
struct Watcher(Heard);

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: &str, #[zbus(header)] header: Header<'_>) {
        let sender = header.sender().map(ToString::to_string).unwrap_or_default();
        self.0.lock().expect("signs").push(if service.starts_with('/') { sender } else { service.into() });
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool { true }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 { 0 }

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> { Vec::new() }
}

/// In place of what shows messages
#[derive(Default)]
struct Messages {
    said: Vec<String>,
    /// Who wants quiet, for which program and why
    quiet: Vec<(u32, String, String)>,
    next: u32,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Messages {
    fn inhibit(&mut self, program: &str, why: &str, _more: HashMap<String, OwnedValue>, #[zbus(header)] header: Header<'_>) -> u32 {
        self.next += 1;
        self.quiet.push((self.next, header.sender().map(ToString::to_string).unwrap_or_default(), format!("{program}: {why}")));
        self.next
    }

    #[zbus(name = "UnInhibit")]
    fn uninhibit(&mut self, number: u32) { self.quiet.retain(|(n, ..)| *n != number); }

    #[allow(clippy::too_many_arguments)]
    fn notify(&mut self, _program: &str, _id: u32, icon: &str, title: &str, text: &str, _buttons: Vec<String>, _hints: HashMap<String, OwnedValue>, _time: i32) -> u32 {
        self.said.push(format!("{icon} | {title} | {text}"));
        self.next += 1;
        self.next
    }

    fn close_notification(&self, _id: u32) {}

    fn get_capabilities(&self) -> Vec<String> { vec!["body".into(), "body-markup".into()] }

    fn get_server_information(&self) -> (&str, &str, &str, &str) { ("test", "test", "1", "1.2") }
}

/// A program with windows
struct Program(Child, ChildStdin, BufReader<ChildStdout>);

impl Program {
    fn tell(&mut self, order: &str) -> Result<()> {
        writeln!(self.1, "{order}")?;
        self.2.read_line(&mut String::new())?;
        Ok(())
    }
}

struct Helper(Child);

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Somebody who looks at a recording
struct Viewer(Child, Receiver<String>);

impl Viewer {
    fn next(&self) -> Result<String> { self.1.recv_timeout(10 * SECOND).context("nothing to see") }

    /// When nothing moves any more
    fn picture(&self) -> Result<String> {
        let mut last = self.next()?;
        let start = Instant::now();
        while let Ok(line) = self.1.recv_timeout(SECOND) {
            println!("{last}, then after {:?} {line}", start.elapsed());
            last = line;
        }
        Ok(last)
    }

    /// The last picture before everything is over
    fn last(&self) -> Result<Option<String>> {
        let mut last = None;
        loop {
            match self.next()? {
                line if line.starts_with("over") => return Ok(last),
                line => last = Some(line),
            }
        }
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Studio {
    desk: Desk,
    bell: Connection,
    signs: Heard,
    windows: Mutex<BTreeMap<String, Program>>,
    /// In the order in which they have to go
    helpers: Vec<Helper>,
}

impl Drop for Studio {
    fn drop(&mut self) {
        for program in self.windows.get_mut().expect("windows").values_mut() {
            let _ = program.0.kill();
            let _ = program.0.wait();
        }
        self.desk.side.world.stop();
        self.helpers.clear();
    }
}

/// Many bytes, which say nothing to people
struct Data(OwnedValue);

impl std::fmt::Debug for Data {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("data") }
}

/// What both have got for the same thing
struct Before {
    data: [OwnedValue; 2],
    program: &'static str,
    options: Options,
    /// How many new screens there were
    screens: usize,
    /// Programs and titles
    windows: Vec<(String, String)>,
}

/// What a program gets to hear
#[derive(Debug, Default)]
struct Got {
    number: Option<u32>,
    streams: Vec<(u32, u64, BTreeMap<String, String>)>,
    persist: Option<u32>,
    data: Option<Data>,
    kept: Option<Kept>,
}

impl Got {
    fn read(reply: &zbus::Message) -> Result<Self> {
        if let Some(error) = reply.header().error_name() {
            anyhow::bail!("{error}");
        }
        let (number, mut all): (u32, HashMap<String, OwnedValue>) = reply.body().deserialize()?;
        let mut got = Self { number: Some(number), persist: all.remove("persist_mode").and_then(|v| v.try_into().ok()), data: all.remove("restore_data").map(Data), ..Self::default() };
        if let Some(streams) = all.remove("streams") {
            let streams: Vec<(u32, HashMap<String, OwnedValue>)> = streams.try_into()?;
            for (node, mut about) in streams {
                let serial: u64 = about.remove("pipewire-serial").context("no serial")?.try_into()?;
                got.streams.push((node, serial, about.iter().map(|(k, v)| (k.clone(), sorted(v))).collect()));
            }
        }
        if let Some(Value::Structure(data)) = got.data.as_ref().map(|d| &*d.0) {
            let [Value::Str(whose), Value::U32(1), Value::Value(content)] = data.fields() else { anyhow::bail!("odd data: {data:?}") };
            ensure!(whose == "KDE", "{whose}");
            got.kept = Some(Kept::read(&Vec::<u8>::try_from(content.try_clone()?)?).context("nobody can read this data")?);
        }
        ensure!(all.is_empty(), "more results: {all:?}");
        Ok(got)
    }

    /// Without the numbers, which are others each time
    fn about(&self) -> Vec<&BTreeMap<String, String>> {
        let mut all: Vec<_> = self.streams.iter().map(|s| &s.2).collect();
        all.sort();
        all
    }
}

/// Only what counts for both
fn common(kept: Option<&Kept>) -> Option<Kept> {
    let mut kept = kept?.clone();
    kept.outputs.sort();
    kept.windows.sort();
    kept.region = kept.region.filter(|_| kept.outputs.iter().any(|o| o == REGION));
    kept.size = kept.size.filter(|_| kept.outputs.iter().any(|o| o == VIRTUAL));
    (kept.program, kept.screens) = (None, None);
    Some(kept)
}

type Options = BTreeMap<&'static str, OwnedValue>;
/// What a program hears about a recording
type About = BTreeMap<String, String>;

fn value<'a>(what: impl Into<Value<'a>>) -> OwnedValue { what.into().try_to_owned().expect("value") }

fn path(session: u64) -> OwnedObjectPath { OwnedObjectPath::try_from(monitor(session)).expect("path") }

impl Studio {
    fn new(which: [&'static str; 2], screens: u32) -> Result<Self> {
        build();
        let signs = Heard::default();
        let more = Mutex::new(None);
        let desk = Desk::new(which, |w| {
            let home = w.folder.join("home");
            let start = |program: &str, socket: &str| -> Result<Helper> {
                let name = program.split(' ').next().unwrap_or_default().rsplit('/').next().unwrap_or_default().to_owned();
                let out = File::create(w.folder.join(format!("{name}.log")))?;
                let mut command = w.command(program);
                // A bus where it bothers nobody, and the right time
                command.env("DBUS_SESSION_BUS_ADDRESS", &w.system.address).env("XDG_RUNTIME_DIR", &home).env_remove("LD_PRELOAD").env_remove("QT_QPA_PLATFORM").env("KWIN_WAYLAND_NO_PERMISSION_CHECKS", "1");
                let helper = Helper(command.stdout(out.try_clone()?).stderr(out).spawn()?);
                let start = Instant::now();
                while !socket.is_empty() && !home.join(socket).exists() {
                    ensure!(start.elapsed() < 20 * SECOND, "no {name}: {}", w.read(&format!("{name}.log")).unwrap_or_default());
                    thread::sleep(Duration::from_millis(20));
                }
                Ok(helper)
            };
            let pipewire = start("/usr/bin/pipewire", "pipewire-0")?;
            // Brings those who look and what they look at together, and leaves the cameras of this computer alone
            let manager = start("/usr/bin/wireplumber --profile policy", "")?;
            let compositor = start(&format!("/usr/bin/kwin_wayland --virtual --no-lockscreen --no-global-shortcuts --socket stage --width 1280 --height 800 --output-count {screens}"), "stage")?;
            let bell = connection::Builder::address(&*w.session.address)?
                .serve_at("/StatusNotifierWatcher", Watcher(signs.clone()))?.name("org.kde.StatusNotifierWatcher")?
                .serve_at("/org/freedesktop/Notifications", Messages::default())?.name("org.freedesktop.Notifications")?.build()?;
            *more.lock().expect("more") = Some((vec![compositor, manager, pipewire], bell));
            Ok(())
        })?;
        let (helpers, bell) = more.into_inner().expect("more").context("nothing")?;
        Ok(Self { desk, bell, signs, windows: Mutex::default(), helpers })
    }

    fn command(&self, program: &str) -> Command {
        let mut command = self.desk.side.world.command(program);
        command.env_remove("LD_PRELOAD").env("XDG_RUNTIME_DIR", self.desk.file("")).env("WAYLAND_DISPLAY", "stage").env("QT_QPA_PLATFORM", "wayland");
        command
    }

    /// A program opens a window, or does something else with its windows.
    fn window(&self, program: &str, order: &str) -> Result<()> {
        let mut all = self.windows.lock().expect("windows");
        if let Some(known) = all.get_mut(program) {
            return known.tell(order);
        }
        let title = order.strip_prefix("open ").context("no such program")?;
        let mut child = self.command("/tmp/window").args([program, title]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let (to, from) = (child.stdin.take().context("no input")?, BufReader::new(child.stdout.take().context("no output")?));
        all.insert(program.into(), Program(child, to, from));
        Ok(())
    }

    /// Everything that somebody could look at, with its serial number
    fn nodes(&self) -> Result<BTreeMap<u32, u64>> {
        let out = self.command("/usr/bin/pw-dump").output()?;
        let all: Json = serde_json::from_slice(&out.stdout).with_context(|| format!("no list: {}", String::from_utf8_lossy(&out.stderr)))?;
        let is_node = |o: &&Json| o["type"] == "PipeWire:Interface:Node" && o["info"]["props"]["media.class"].as_str().is_some_and(|c| c.contains("Video"));
        Ok(all.as_array().into_iter().flatten().filter(is_node).filter_map(|o| Some((u32::try_from(o["id"].as_u64()?).ok()?, o["info"]["props"]["object.serial"].as_u64()?))).collect())
    }

    /// Waits until there are only these, and says how long that took.
    fn only<'a>(&self, wanted: impl IntoIterator<Item = &'a Got>) -> Result<Duration> {
        let wanted: BTreeMap<_, _> = wanted.into_iter().flat_map(|w| &w.streams).map(|s| (s.0, s.1)).collect();
        let start = Instant::now();
        loop {
            let now = self.nodes()?;
            if now == wanted {
                return Ok(start.elapsed());
            }
            ensure!(start.elapsed() < 5 * SECOND, "PipeWire has {now:?}, and not {wanted:?}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Which streams of which sessions are left when nothing changes any more. A picture of all screens ends when one of them goes,
    /// also if that belongs to another session.
    fn left(&self, open: &mut BTreeMap<u64, Got>) -> Result<Vec<(u64, Vec<About>)>> {
        let mut last = self.nodes()?;
        let start = Instant::now();
        loop {
            thread::sleep(Duration::from_millis(300));
            let now = self.nodes()?;
            if now == last && now.keys().all(|n| open.values().any(|got| got.streams.iter().any(|s| s.0 == *n))) {
                break;
            }
            ensure!(start.elapsed() < 5 * SECOND, "PipeWire has {now:?}, and open are {open:?}");
            last = now;
        }
        open.values_mut().for_each(|got| got.streams.retain(|s| last.contains_key(&s.0)));
        open.retain(|_, got| !got.streams.is_empty());
        Ok(open.iter().map(|(n, got)| (*n, got.about().into_iter().cloned().collect())).collect())
    }

    fn watch(&self, serial: u64) -> Result<Viewer> {
        let mut child = self.command("/tmp/watch").arg(serial.to_string()).stdout(Stdio::piped()).spawn()?;
        let (sender, lines) = channel();
        let out = BufReader::new(child.stdout.take().context("no output")?);
        thread::spawn(move || out.lines().map_while(Result::ok).for_each(|line| drop(sender.send(line))));
        Ok(Viewer(child, lines))
    }

    fn call<B: serde::Serialize + zbus::zvariant::DynamicType>(&self, member: &str, body: &B) -> String { self.desk.side.call(PATH, &format!("{PORTAL}.{PART}"), member, body) }

    fn create(&self, session: u64, program: &str) -> String { self.call("CreateSession", &(handle(1), path(session), program, Options::new())) }

    fn select(&self, session: u64, program: &str, options: &Options) -> String { self.call("SelectSources", &(handle(2), path(session), program, options)) }

    fn close(&self, session: u64) -> String { self.desk.side.call(&monitor(session), &format!("{PORTAL}.Session"), "Close", &()) }

    /// What people see, if anything, and what the program gets after these steps
    fn start(&self, session: u64, program: &str, steps: &Json) -> Result<(Option<Json>, Got)> {
        let answer = self.desk.send(PART, "Start", &(handle(3), path(session), program, "", Options::new()))?;
        let start = Instant::now();
        let is_asked = || fs::read_to_string(self.desk.file("asked")).is_ok_and(|t| t.contains('\n'));
        let (mut reply, mut window) = (None, None);
        while reply.is_none() && window.is_none() {
            ensure!(start.elapsed() < 20 * SECOND, "neither a window nor an answer: {}", self.desk.log());
            reply = answer.recv_timeout(Duration::from_millis(10)).ok();
            if reply.is_none() && is_asked() {
                window = Some(self.desk.window(0)?);
                self.desk.act(steps)?;
            }
        }
        let reply = match reply {
            Some(reply) => reply,
            // The portal itself waits for 20 seconds until the compositor answers.
            None => answer.recv_timeout(25 * SECOND).with_context(|| format!("no answer after {steps}: {} {}\n{}", fs::read_to_string(self.desk.file("asked")).unwrap_or_default(), self.desk.log(), self.talk()))?,
        };
        let asked = fs::read_to_string(self.desk.file("asked")).unwrap_or_default();
        ensure!(!asked.contains("impossible"), "{asked}");
        Ok((window, Got::read(&reply.context("no answer")?)?))
    }

    /// The last words between the portal and the compositor
    fn talk(&self) -> String {
        let log = self.desk.side.world.read("log").unwrap_or_default();
        let lines: Vec<_> = log.lines().filter(|l| l.contains("zkde_screencast") || l.contains("wl_output") || l.contains("wl_registry")).collect();
        lines[lines.len().saturating_sub(40)..].join("\n")
    }

    /// What the portal has said to everybody. How often it speaks of windows that come and go has a test of its own.
    fn said(&self) -> Vec<String> { self.desk.side.said().into_iter().filter(|s| !s.contains("RunningApplicationsChanged")).collect() }

    fn messages(&self) -> Result<InterfaceRef<Messages>> { Ok(self.bell.object_server().interface("/org/freedesktop/Notifications")?) }

    /// Who doesn't want messages now. Whoever is gone doesn't count, as in the panel.
    fn quiet(&self) -> Result<Vec<String>> {
        let names = DBusProxy::new(&self.bell)?;
        let all = self.messages()?;
        let all = all.get();
        Ok(all.quiet.iter().filter(|(_, who, _)| names.name_has_owner((&**who).try_into().expect("name")).unwrap_or(false)).map(|(.., why)| why.clone()).collect())
    }

    /// The signs that are there now, with everything that the panel reads about them
    fn signs(&self) -> Result<Vec<(String, BTreeMap<String, String>)>> {
        let names = DBusProxy::new(&self.bell)?;
        let all: Vec<_> = self.signs.lock().expect("signs").iter().filter(|s| names.name_has_owner((&***s).try_into().expect("name")).unwrap_or(false)).cloned().collect();
        all.into_iter().map(|service| {
            let reply = self.bell.call_method(Some(&*service), "/StatusNotifierItem", Some("org.freedesktop.DBus.Properties"), "GetAll", &"org.kde.StatusNotifierItem")?;
            let about: HashMap<String, OwnedValue> = reply.body().deserialize()?;
            Ok((service, about.iter().map(|(k, v)| (k.clone(), sorted(v))).collect()))
        }).collect()
    }

    /// Somebody clicks on the only thing in the menu of the sign. Says what it's called.
    fn end(&self, service: &str) -> Result<String> {
        type Entry = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);
        const MENU: &str = "com.canonical.dbusmenu";
        let call = |member: &str, body: &(dyn Fn(&str) -> zbus::Result<zbus::Message> + '_)| body(member);
        let reply = call("GetLayout", &|m| self.bell.call_method(Some(service), "/MenuBar", Some(MENU), m, &(0, -1, Vec::<String>::new())))?;
        let (_, (_, _, mut below)): (u32, Entry) = reply.body().deserialize()?;
        ensure!(below.len() == 1, "{below:?}");
        let (id, about, _): Entry = below.remove(0).try_into()?;
        call("Event", &|m| self.bell.call_method(Some(service), "/MenuBar", Some(MENU), m, &(id, "clicked", Value::from(""), 0u32)))?;
        Ok(format!("{} {}", sorted(&about["label"]), sorted(&about["icon-name"])))
    }

    /// The last streams that were wanted from the compositor, without its own numbers: what, and with which pointer
    fn wanted(&self, count: usize) -> Vec<String> {
        let log = self.desk.side.world.read("log").unwrap_or_default();
        let all: Vec<_> = log.lines().filter_map(|l| l.split_once(".stream_").filter(|(before, _)| before.contains("-> zkde_screencast_unstable_v1"))).collect();
        let mut all: Vec<_> = all[all.len().saturating_sub(count)..].iter().map(|(_, what)| {
            let (what, values) = what.split_once('(').unwrap_or((what, ""));
            // Objects have numbers, and so do windows.
            let values = values.replace("Some(\"", "\"").replace("\")", "\"");
            let values: Vec<_> = values.trim_end().trim_end_matches(')').split(", ").filter(|v| !v.contains(['#', '@', '{']) && !v.is_empty()).map(|v| v.parse::<f64>().map_or_else(|_| if what == "window" { "x".into() } else { v.trim_matches('"').to_owned() }, |n| n.to_string())).collect();
            format!("{what} {}", values.join(" "))
        }).collect();
        all.sort();
        all
    }
}

fn studios(screens: u32) -> Result<[Studio; 2]> {
    thread::scope(|s| {
        let [a, b] = [KDE_THERE, OURS_THERE].map(|which| s.spawn(move || Studio::new(which, screens)));
        Ok([a.join().expect("KDE's").context("KDE's")?, b.join().expect("ours").context("ours")?])
    })
}

fn both_studios<T: Send>(all: &[Studio; 2], what: impl Fn(&Studio, bool) -> Result<T> + Sync) -> Result<[T; 2]> {
    thread::scope(|s| {
        let [a, b] = [0, 1].map(|i| s.spawn({ let (what, studio) = (&what, &all[i]); move || what(studio, i == 1) }));
        let both = [a.join().expect("KDE's").context("KDE's")?, b.join().expect("ours").context("ours")?];
        all[1].desk.no_mistakes()?;
        Ok(both)
    })
}

/// What a person does with the window of one of the two
#[derive(Clone, Debug, Default)]
struct Choice {
    cards: Vec<String>,
    size: Option<usize>,
    draws: Option<[i32; 4]>,
    /// Whether the next time is without a question
    forgets: bool,
    no: Option<Json>,
}

impl Choice {
    /// A click is a yes in KDE's if only one thing can be chosen. Ours has a button for that.
    fn steps(&self, multiple: bool, is_ours: bool, keeps: bool) -> Json {
        if let Some(no) = &self.no {
            return no.clone();
        }
        let mut steps: Vec<Json> = Vec::new();
        if !is_ours && let Some(size) = self.size {
            steps.push(json!(["pick", 0, size]));
        }
        if self.forgets && (!is_ours || keeps) {
            steps.push(json!(["click", ALLOW]));
        }
        steps.extend(self.cards.iter().map(|card| json!(["card", card])));
        if is_ours && let Some(size) = self.size {
            steps.push(json!(["pick", 0, size]));
        }
        if is_ours || multiple {
            steps.push(json!(["click", "Share"]));
        }
        if let Some([x, y, to_x, to_y]) = self.draws {
            // Nobody draws while the windows for that are still coming.
            steps.push(json!(["wait", 1000]));
            steps.push(json!(["draw", x, y, to_x, to_y]));
        }
        json!(steps)
    }
}

/// The same words, apart from what only one has on purpose
fn same_words(kde: &Json, ours: &Json, program: &str, keeps: bool) -> Result<()> {
    let is_only_kde = |t: &str| t == "No windows open" || t == "Resolution:" || t.starts_with('+') || (t == ALLOW && !keeps);
    let all = |w: &Json| {
        let items = list(w, "items").into_iter().flat_map(|i| i.split("<nl/>").map(str::to_owned).collect::<Vec<_>>());
        let ticks = w["ticks"].as_array().into_iter().flatten().filter_map(|t| t[0].as_str().map(str::to_owned)).collect::<Vec<_>>();
        list(w, "texts").into_iter().chain(items).chain(ticks).filter(|t| !t.trim().is_empty() && !is_only_kde(t)).map(|t| unformatted(&t)).collect::<BTreeSet<_>>()
    };
    let (mut theirs, mut own) = (all(kde), all(ours));
    let (who, texts) = (if program.is_empty() { "Only share anything if you know which application made the request." } else { program }, list(ours, "texts"));
    ensure!(texts.iter().any(|t| t == who), "nobody knows who asks: {texts:?}");
    // The name isn't formatting in ours.
    let name = match program { "org.example.Known" => "A & <i>B</i>", "" => "unidentifiable", name => name };
    ensure!(texts[0].contains(name), "nobody knows who asks: {texts:?}");
    for all in [&mut theirs, &mut own] {
        all.remove(&unformatted(who));
    }
    ensure!(theirs == own, "KDE's says {theirs:#?}, ours {own:#?}");
    ensure!(list(ours, "formatted").is_empty(), "formatted: {}", ours["formatted"]);
    ensure!(kde["title"] == ours["title"], "{} {}", kde["title"], ours["title"]);
    Ok(())
}

/// Windows that come and go, the same ones for both. Each is of a program, with a number there.
#[derive(Default)]
struct Crowd {
    open: Vec<(&'static str, usize, String)>,
    count: BTreeMap<&'static str, usize>,
}

const TITLES: [&str; 7] = ["Some window", "A <b>bold</b> one", "Größe & 日本", "Mail (3)", "A title that is so long that it does not fit into the place that there is for it, whatever people do", "x", "Text - Editor"];

impl Crowd {
    fn change(&mut self, random: &mut Random, studios: &[Studio; 2]) -> Result<()> {
        let tell = |program: &str, order: String| {
            both_studios(studios, |s, _| s.window(program, &order))?;
            thread::sleep(Duration::from_millis(200));
            Ok(())
        };
        let free: Vec<_> = TITLES.iter().filter(|t| self.open.iter().all(|o| o.2 != **t)).collect();
        let at = random.below(self.open.len().max(1) as u64) as usize;
        match random.below(3) {
            0 if self.open.len() > 2 => {
                let (program, number, _) = self.open.remove(at);
                tell(program, format!("close {number}"))
            }
            1 if !self.open.is_empty() && !free.is_empty() => {
                self.open[at].2 = (*random.one(&free)).to_string();
                let (program, number, title) = &self.open[at];
                tell(program, format!("title {number} {title}"))
            }
            _ if !free.is_empty() => {
                let (program, title) = (random.one(&["org.example.One", "org.example.Two"]), random.one(&free));
                let number = self.count.entry(program).or_default();
                self.open.push((program, *number, (*title).to_string()));
                *number += 1;
                tell(program, format!("open {title}"))
            }
            _ => Ok(()),
        }
    }
}

fn odd(random: &mut Random) -> Options {
    let mut options = Options::new();
    let mut more = |key: &'static str, random: &mut Random, all: Vec<OwnedValue>| {
        let what = all[random.below(all.len() as u64) as usize].try_clone().expect("value");
        if random.below(5) > 0 {
            options.insert(key, what);
        }
    };
    more("types", random, [0u32, 1, 2, 3, 4, 5, 6, 7, 7].into_iter().map(value).collect());
    more("multiple", random, vec![value(true), value(false)]);
    more("cursor_mode", random, [1u32, 2, 4].into_iter().map(value).collect());
    more("persist_mode", random, [0u32, 1, 2].into_iter().map(value).collect());
    options
}

fn number(options: &Options, key: &str) -> u32 { options.get(key).and_then(|v| v.downcast_ref::<u32>().ok()).unwrap_or_default() }

#[test]
#[ignore = "needs KDE's program"]
fn same_recordings() -> Result<()> {
    let studios = studios(2)?;
    let mut random = Random(std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(77));
    let mut crowd = Crowd::default();
    for _ in 0..4 {
        crowd.change(&mut random, &studios)?;
    }
    // How the screens are called
    let first = both_studios(&studios, |s, _| {
        s.create(1000, "");
        s.select(1000, "", &Options::from([("types", value(1u32))]));
        let (window, _) = s.start(1000, "", &json!([["close"]]))?;
        Ok(list(&window.context("no window")?, "items"))
    })?;
    let screens: Vec<_> = first[1].iter().filter(|c| c.starts_with("Share “")).cloned().collect();
    ensure!(screens.len() == 2 && screens.iter().all(|s| first[0].iter().any(|t| t.split("<nl/>").any(|t| t == s))), "{first:?}");
    let mut open: [BTreeMap<u64, Got>; 2] = Default::default();
    let mut kept: Option<Before> = None;
    let (mut asked, mut agreed, mut again, mut mistaken, mut shared) = (0, 0, 0, 0, BTreeMap::<String, u32>::new());
    for n in 1..=120 {
        if random.below(3) == 0 {
            crowd.change(&mut random, &studios)?;
            kept = None;
            // With a window, its recording ends.
            let left = [studios[0].left(&mut open[0])?, studios[1].left(&mut open[1])?];
            ensure!(left[0] == left[1], "round {n}, before the question: {left:#?}");
        }
        let mut program = random.one(&PROGRAMS);
        let mut options = odd(&mut random);
        let (mut data, mut before) = (None, Vec::new());
        // With other screens than before, only ours asks again about all of them.
        let screens_there = open[1].values().flat_map(|got| &got.streams).filter(|s| s.2.get("source_type").is_some_and(|t| t == "uint32 4")).count();
        if random.below(2) == 0 && let Some(all) = kept.take_if(|k| k.screens == screens_there) {
            (program, options, before) = (all.program, all.options, all.windows);
            // Each gets what the other one has said.
            data = Some(if random.below(2) == 0 { all.data } else { let [a, b] = all.data; [b, a] });
        }
        let types = match number(&options, "types") { 0 => 1, types => types };
        let multiple = options.get("multiple").is_some_and(|v| *v == value(true));
        let mut cards: Vec<String> = Vec::new();
        if types & 1 != 0 {
            cards.extend(screens.clone());
            cards.extend(["Share full Workspace".into(), "Share region".into()]);
        }
        if types & 5 != 0 {
            cards.push("Share virtual screen".into());
        }
        if types & 2 != 0 {
            cards.extend(crowd.open.iter().map(|o| o.2.clone()));
        }
        let count = cards.len();
        // KDE's also asks about the next time if the program doesn't want one.
        let mut choice = Choice { forgets: number(&options, "persist_mode") != 0 && random.below(5) == 0, ..Choice::default() };
        for _ in 0..if multiple { 1 + random.below(3) } else { 1 } {
            let at = random.below(cards.len().max(1) as u64) as usize;
            if at < cards.len() {
                choice.cards.push(cards.remove(at));
            }
        }
        if choice.cards.iter().any(|c| c == "Share region") {
            let [x, y] = [random.below(2000), random.below(500)].map(|n| i32::try_from(n).unwrap_or_default());
            choice.draws = Some([x, y, x + 20 + i32::try_from(random.below(500))?, y + 20 + i32::try_from(random.below(200))?]);
        }
        if choice.cards.iter().any(|c| c == "Share virtual screen") && random.below(2) == 0 {
            choice.size = Some(random.below(15) as usize);
        }
        if random.below(6) == 0 {
            choice.no = Some(random.one(&[json!([["keys", "Escape"]]), json!([["close"]])]));
        }
        // The only thing is chosen already.
        let is_only = multiple && count == 1;
        if is_only {
            choice.cards.clear();
        }
        let keeps = number(&options, "persist_mode") != 0;
        let results = both_studios(&studios, |s, is_ours| {
            let mut wishes: Options = options.iter().map(|(k, v)| (*k, v.try_clone().expect("value"))).collect();
            if let Some(data) = &data {
                wishes.insert("restore_data", data[usize::from(is_ours)].try_clone()?);
            }
            ensure!([s.create(n, program), s.select(n, program, &wishes)].iter().all(|r| r == "uint32 0, {}"));
            let (window, got) = s.start(n, program, &choice.steps(multiple, is_ours, keeps))?;
            let there = s.nodes()?;
            ensure!(got.streams.iter().all(|s| there.get(&s.0) == Some(&s.1)), "PipeWire has {there:?}, and not {got:?}");
            Ok((window, got))
        });
        let context = format!("round {n}, {program:?} wants {options:?}, with data: {}, and gets {choice:?}", data.is_some());
        let context = || context.clone();
        let [mut kde, mut ours] = results.with_context(context)?;
        // KDE's compares titles with a number that nobody has set. If the program of the window has another one, it sometimes
        // believes to have found both, and asks. Ours has to come back with exactly what was there.
        let has_others = before.iter().any(|(program, _)| crowd.open.iter().filter(|o| o.0 == program).count() > 1);
        if kde.0.is_some() && ours.0.is_none() && has_others && ours.1.streams.len() == before.len() && ours.1.kept.as_ref().is_some_and(|k| k.windows == before) {
            println!("{n}: KDE's asks about {before:?}, which is all there");
            mistaken += 1;
            both_studios(&studios, |s, _| { s.close(n); Ok(()) })?;
            let left = [studios[0].left(&mut open[0])?, studios[1].left(&mut open[1])?];
            ensure!(left[0] == left[1], "{}: {left:#?}", context());
            let _ = [0, 1].map(|i| studios[i].said());
            continue;
        }
        ensure!(kde.0.is_some() == ours.0.is_some(), "{}: only one asks: {kde:#?} {ours:#?}", context());
        if let (Some(a), Some(b)) = (&kde.0, &ours.0) {
            same_words(a, b, program, keeps).with_context(context)?;
            asked += 1;
        } else {
            again += 1;
        }
        let (a, b) = (&kde.1, &ours.1);
        ensure!(a.number == b.number && a.persist == b.persist && a.about() == b.about() && common(a.kept.as_ref()) == common(b.kept.as_ref()), "{}:\n{a:#?}\n{b:#?}", context());
        if !a.streams.is_empty() {
            agreed += 1;
            let wanted = [0, 1].map(|i| studios[i].wanted(a.streams.len()));
            ensure!(wanted[0] == wanted[1], "{}: {wanted:#?}", context());
            for what in &wanted[1] {
                *shared.entry(what.split(' ').next().unwrap_or_default().into()).or_default() += 1;
            }
        }
        if let (Some(a), Some(b)) = (kde.1.data.take(), ours.1.data.take()) {
            let windows = ours.1.kept.as_ref().map(|k| k.windows.clone()).unwrap_or_default();
            kept = Some(Before { data: [a.0, b.0], program, options, screens: screens_there, windows });
        }
        open[0].insert(n, kde.1);
        open[1].insert(n, ours.1);
        if open[0].len() > 2 {
            let over = *random.one(&open[0].keys().collect::<Vec<_>>());
            open.iter_mut().for_each(|o| drop(o.remove(&over)));
            both_studios(&studios, |s, _| { ensure!(s.close(over).is_empty()); Ok(()) })?;
        }
        let left = [studios[0].left(&mut open[0])?, studios[1].left(&mut open[1])?];
        ensure!(left[0] == left[1], "{}: {left:#?}", context());
        let said = [0, 1].map(|i| studios[i].said());
        ensure!(said[0] == said[1], "{}: {said:#?}", context());
        if n % 20 == 0 {
            println!("{n}: {asked} questions, {agreed} times with a yes, {again} times without a question, {mistaken} times only KDE's asks, {shared:?}");
        }
    }
    ensure!(again > 5 && shared.len() == 4, "too few of some: {again} {shared:?}");
    Ok(())
}

/// Something of each kind, and what somebody who looks at it has to see: a window is blue.
fn kinds() -> [(u32, Choice); 5] {
    let one = |card: &str| Choice { cards: vec![card.into()], ..Choice::default() };
    [
        (1, one("Share “Virtual-0”")),
        // It begins on the words in the middle of the screen.
        (1, Choice { draws: Some([600, 390, 700, 430]), ..one("Share region") }),
        (1, one("Share full Workspace")),
        (4, one("Share virtual screen")),
        (2, one(TITLES[1])),
    ]
}

impl Studio {
    /// Everything from the wish to the yes
    fn begin(&self, session: u64, types: u32, choice: &Choice, is_ours: bool, more: Options) -> Result<Got> {
        let mut options = Options::from([("types", value(types)), ("persist_mode", value(2u32)), ("cursor_mode", value(1u32))]);
        options.extend(more);
        ensure!(self.create(session, PROGRAMS[0]) == "uint32 0, {}" && self.select(session, PROGRAMS[0], &options) == "uint32 0, {}");
        let (_, got) = self.start(session, PROGRAMS[0], &choice.steps(false, is_ours, true))?;
        ensure!(got.number == Some(0) && !got.streams.is_empty(), "{got:?} {}", self.desk.log());
        Ok(got)
    }

    /// Nothing is left of anything.
    fn is_quiet(&self) -> Result<Duration> {
        let time = self.only([])?;
        let start = Instant::now();
        while !self.signs()?.is_empty() || !self.quiet()?.is_empty() {
            ensure!(start.elapsed() < 2 * SECOND, "{:?} {:?}", self.signs()?, self.quiet()?);
            thread::sleep(Duration::from_millis(20));
        }
        Ok(time)
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_pictures() -> Result<()> {
    let studios = studios(2)?;
    both_studios(&studios, |s, _| s.window("org.example.One", &format!("open {}", TITLES[1])))?;
    thread::sleep(SECOND / 2);
    for (n, (types, choice)) in kinds().iter().enumerate() {
        let results = both_studios(&studios, |s, is_ours| {
            let got = s.begin(n as u64, *types, choice, is_ours, Options::new())?;
            let mut viewer = s.watch(got.streams[0].1)?;
            let picture = viewer.picture().or_else(|e| {
                // With thirty tests at the same time, the compositor's first picture has been lost once, and nothing moved later.
                println!("{types}, {}: {e:#}, so we look again", if is_ours { "ours" } else { "KDE's" });
                viewer = s.watch(got.streams[0].1)?;
                viewer.picture()
            }).with_context(|| format!("{got:?}"))?;
            // KDE's only has a sign while somebody looks, and it's a moment behind.
            thread::sleep(SECOND);
            let signs: Vec<_> = s.signs()?.into_iter().map(|(service, mut about)| {
                about.retain(|key, _| !["Menu", "WindowId", "IconPixmap"].contains(&&**key));
                // The panel takes signs in a name for formatting, so in ours they are in other words.
                let text = about.remove("ToolTip").unwrap_or_default();
                about.insert("ToolTip".into(), if is_ours { text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&") } else { text.clone() });
                assert_eq!(is_ours, text.contains("A &amp; &lt;i&gt;B&lt;/i&gt;"), "{text}");
                (service, about)
            }).collect();
            ensure!(signs.len() == 1, "{signs:?}");
            let quiet = s.quiet()?;
            // Whoever looks sees nothing more, as soon as somebody says that it's over.
            let end = s.end(&signs[0].0)?;
            let start = Instant::now();
            while !viewer.next()?.starts_with("over") {}
            let (seen, time) = (start.elapsed(), s.is_quiet()?);
            println!("{} {types}: over for whoever looks after {seen:?}, and for PipeWire after {time:?}", if is_ours { "ours" } else { "KDE's" });
            Ok((picture, signs[0].1.clone(), quiet, end, s.said()))
        })?;
        ensure!(results[0] == results[1], "{types} {choice:?}: {results:#?}");
        println!("{types} {}: {:?}", choice.cards[0], results[1]);
    }
    Ok(())
}

/// Each way for a session to end. After each of them, nobody sees anything any more.
#[test]
#[ignore = "needs KDE's program"]
fn recordings_end() -> Result<()> {
    let mut ours = Studio::new(OURS_THERE, 2)?;
    ours.window("org.example.One", &format!("open {}", TITLES[1]))?;
    thread::sleep(SECOND / 2);
    let mut n = 0;
    for way in ["close", "front", "killed", "ended", "sign", "window", "compositor"] {
        for (types, choice) in &kinds() {
            if matches!(way, "window" | "compositor") && *types != 2 {
                continue;
            }
            n += 1;
            let got = ours.begin(n, *types, choice, true, Options::new())?;
            let viewer = ours.watch(got.streams[0].1)?;
            viewer.next()?;
            ensure!(ours.signs()?.len() == 1 && ours.quiet()?.len() == 1, "{:?}", ours.signs()?);
            ours.said();
            match way {
                "close" => ensure!(ours.close(n).is_empty()),
                "front" => {
                    ours.desk.side.others.release_name("org.freedesktop.portal.Desktop")?;
                    thread::sleep(SECOND / 2);
                    ours.desk.side.others.request_name("org.freedesktop.portal.Desktop")?;
                }
                "killed" | "ended" => {
                    if way == "ended" {
                        let names = DBusProxy::new(&ours.bell)?;
                        let id = names.get_connection_unix_process_id(OURS[1].try_into()?)?;
                        ensure!(Command::new("kill").arg(id.to_string()).status()?.success());
                    }
                    ours.desk.side.bus = ours.desk.side.world.restart(OURS_THERE[0], OURS_THERE[1])?;
                    ours.desk.side.signals = Mutex::new(listen(&ours.desk.side.bus, OURS[1])?);
                }
                "sign" => _ = ours.end(&ours.signs()?[0].0)?,
                "window" => ours.window("org.example.One", "close 0")?,
                _ => drop(ours.helpers.remove(0)),
            }
            viewer.last().with_context(|| way.to_owned())?;
            let time = ours.is_quiet().with_context(|| way.to_owned())?;
            // Whoever is still there hears it, once.
            let said = ours.said();
            let wanted = if matches!(way, "front" | "killed" | "ended") { vec![] } else { vec![format!("{} Closed ", monitor(n).trim_start_matches(PATH))] };
            ensure!(said == wanted, "{way}: {said:?}");
            println!("{way} {}: over after {time:?}", choice.cards[0]);
            if way == "window" {
                ours.window("org.example.One", &format!("open {}", TITLES[1]))?;
                thread::sleep(SECOND / 2);
            }
        }
    }
    ours.desk.no_mistakes()
}

/// Nothing begins without a yes, and a yes that comes too late counts for nothing.
#[test]
#[ignore = "needs KDE's program"]
fn nothing_without_a_yes() -> Result<()> {
    let ours = Studio::new(OURS_THERE, 1)?;
    ours.window("org.example.One", &format!("open {}", TITLES[1]))?;
    ours.window("org.example.Two", &format!("open {}", TITLES[0]))?;
    thread::sleep(SECOND / 2);
    let options = Options::from([("types", value(7u32)), ("multiple", value(true))]);
    // Whatever has never begun is an error.
    let start = |n: u64| ours.desk.send(PART, "Start", &(handle(3), path(n), PROGRAMS[0], "", Options::new()));
    let number = |answer: &Receiver<Option<zbus::Message>>| -> Result<Option<u32>> { Ok(Got::read(&answer.recv_timeout(20 * SECOND)?.context("no answer")?)?.number) };
    ensure!(number(&start(99)?)? == Some(2) && ours.select(99, "", &options) == "uint32 2, {}");
    ensure!(ours.create(1, PROGRAMS[0]) == "uint32 0, {}" && ours.create(1, PROGRAMS[0]) == "uint32 2, {}");
    let mut n = 1;
    let request = |s: &Studio| s.desk.side.call(&handle(3), "org.freedesktop.impl.portal.Request", "Close", &());
    for way in ["escape", "window", "request", "session", "front", "gone"] {
        n += 1;
        ensure!(ours.create(n, PROGRAMS[0]) == "uint32 0, {}" && ours.select(n, PROGRAMS[0], &options) == "uint32 0, {}");
        let answer = start(n)?;
        ours.desk.window(0)?;
        // Something is chosen, but nobody has said yes.
        ours.desk.act(&json!([["card", TITLES[1]], ["card", TITLES[0]], ["look"]]))?;
        thread::sleep(SECOND);
        match way {
            "escape" => ours.desk.act(&json!([["keys", "Escape"]]))?,
            "window" => ours.desk.act(&json!([["close"]]))?,
            "request" => ensure!(request(&ours).is_empty()),
            "session" => ensure!(ours.close(n).is_empty()),
            "front" => {
                ours.desk.side.others.release_name("org.freedesktop.portal.Desktop")?;
                thread::sleep(SECOND / 2);
                ours.desk.side.others.request_name("org.freedesktop.portal.Desktop")?;
            }
            _ => {
                // What has been chosen is gone, and the rest is less than somebody wanted to say yes to. So it has to be said again.
                ours.window("org.example.One", "close 0")?;
                thread::sleep(SECOND / 2);
                ours.desk.act(&json!([["look"], ["card", TITLES[0]], ["look"]]))?;
                ensure!(!list(&ours.desk.window(2)?, "items").contains(&TITLES[1].to_owned()), "the window is still on the list");
                ensure!(list(&ours.desk.window(3)?, "off") == ["Share"], "somebody can say yes to nothing");
                ours.desk.act(&json!([["close"]]))?;
            }
        }
        let said = number(&answer)?;
        ensure!(said.is_some_and(|n| n != 0), "{way}: {said:?}");
        ours.is_quiet()?;
        ensure!(ours.wanted(1).is_empty(), "{way}: {:?}", ours.wanted(1));
    }
    ours.desk.no_mistakes()
}

/// The only window is chosen at once. When another one takes its place, nobody has chosen that.
#[test]
#[ignore = "needs KDE's program"]
fn nothing_else_takes_its_place() -> Result<()> {
    let ours = Studio::new(OURS_THERE, 1)?;
    ours.window("org.example.One", &format!("open {}", TITLES[1]))?;
    // It has to be there before the question, and its program takes a moment to start.
    thread::sleep(3 * SECOND);
    let options = Options::from([("types", value(2u32)), ("multiple", value(true))]);
    ensure!(ours.create(1, PROGRAMS[0]) == "uint32 0, {}" && ours.select(1, PROGRAMS[0], &options) == "uint32 0, {}");
    let answer = ours.desk.send(PART, "Start", &(handle(3), path(1), PROGRAMS[0], "", Options::new()))?;
    ours.desk.window(0)?;
    // Right after it opens, nothing can be agreed to yet.
    ours.desk.act(&json!([["wait", 1000], ["look"]]))?;
    let seen = ours.desk.window(1)?;
    ensure!(list(&seen, "off").is_empty(), "the only one isn't chosen: {seen}");
    ours.window("org.example.Two", &format!("open {}", TITLES[0]))?;
    thread::sleep(SECOND);
    ours.window("org.example.One", "close 0")?;
    thread::sleep(SECOND);
    ours.desk.act(&json!([["look"], ["poke", "Share"], ["look"]]))?;
    for n in 2..4 {
        let now = ours.desk.window(n)?;
        ensure!(list(&now, "items").iter().any(|i| i.contains(TITLES[0])) && list(&now, "off") == ["Share"], "something else is chosen: {now}");
    }
    ensure!(answer.recv_timeout(SECOND).is_err() && ours.wanted(1).is_empty(), "something else is shared");
    // Whoever chooses it gets it.
    ours.desk.act(&json!([["card", TITLES[0]], ["wait", 200], ["click", "Share"]]))?;
    let got = Got::read(&answer.recv_timeout(20 * SECOND)?.context("no answer")?)?;
    ensure!(got.number == Some(0), "{got:?}");
    ensure!(ours.close(1).is_empty());
    ours.is_quiet()?;
    ours.desk.no_mistakes()
}

/// When there is no recording, people get to know why.
#[test]
#[ignore = "needs KDE's program"]
fn same_words_for_failures() -> Result<()> {
    let mut studios = studios(1)?;
    for s in &mut studios {
        s.window("org.example.One", &format!("open {}", TITLES[1]))?;
        thread::sleep(SECOND / 2);
        // Without PipeWire
        s.helpers.truncate(1);
    }
    let results = both_studios(&studios, |s, is_ours| {
        let choice = Choice { cards: vec![TITLES[1].into()], ..Choice::default() };
        ensure!(s.create(1, PROGRAMS[0]) == "uint32 0, {}");
        s.select(1, PROGRAMS[0], &Options::from([("types", value(2u32))]));
        let (_, got) = s.start(1, PROGRAMS[0], &choice.steps(false, is_ours, false))?;
        thread::sleep(SECOND / 2);
        let said = std::mem::take(&mut s.messages()?.get_mut().said);
        Ok((got.number, got.streams.len(), said))
    })?;
    ensure!(results[0] == results[1] && results[1].2.len() == 1, "{results:#?}");
    println!("{results:?}");
    Ok(())
}
