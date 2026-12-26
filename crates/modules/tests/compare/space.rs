// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Disks that fill up and get emptied. A minute takes a second here.
use super::*;
use saphirre_kde::testing::pretend::{Objects, Pretend, properties};

const DISKS: &str = "/org/freedesktop/UDisks2";
const SPEED: u32 = 60;
const MINUTE: Duration = Duration::from_secs(1);
/// How big a disk is, and what is too little then, in MiB
const SIZE: u64 = 40;
const LIMIT: u64 = 12;
const MIB: u64 = 1 << 20;

/// Writes down every message, also when it changes and when the program closes it.
#[derive(Default)]
struct Board {
    log: Log,
    next: u32,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Board {
    fn get_capabilities(&self) -> Vec<String> { vec!["body".into(), "actions".into()] }

    #[expect(clippy::too_many_arguments, reason = "that is how it is")]
    fn notify(&mut self, name: String, id: u32, icon: String, title: String, text: String, actions: Vec<String>, hints: HashMap<String, OwnedValue>, time: i32) -> u32 {
        let hints: BTreeMap<_, _> = hints.into_iter().filter(|(k, _)| k != "desktop-entry").collect();
        let what = if id == 0 { "shows".into() } else { format!("changes {id}") };
        self.log.lock().expect("log").push(format!("{what} {name:?} {icon:?} {title:?} {text:?} {actions:?} {hints:?} {time}"));
        if id == 0 {
            self.next += 1;
            return self.next;
        }
        id
    }

    async fn close_notification(&self, id: u32, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) -> fdo::Result<()> {
        self.log.lock().expect("log").push(format!("closes {id}"));
        Ok(Self::notification_closed(&emitter, id, 3).await?)
    }

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, key: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn notification_closed(emitter: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;
}

struct Side {
    world: World,
    panel: Connection,
    log: Log,
    disks: Pretend,
    bus: Connection,
}

fn udisks(name: &str) -> String { format!("org.freedesktop.UDisks2.{name}") }

fn block(name: &str) -> String { format!("{DISKS}/block_devices/{name}") }

fn text(t: &str) -> Value<'static> { [t.as_bytes(), b"\0"].concat().into() }

impl Side {
    fn new(program: &str) -> Result<Self> {
        let mut world = world(program)?;
        world.variables.push(("SPEED".into(), SPEED.to_string()));
        world.write("config/freespacenotifierrc", "[General]\nminimumSpace=1000\nminimumSpacePercentage=30\n")?;
        let entry = |command: &str, types: &str| format!("[Desktop Entry]\nType=Application\nName=X\nExec={} {command} %u\n{types}", world.folder.join("start").display());
        world.write("home/.local/share/applications/files.desktop", &entry("files", "MimeType=inode/directory;\n"))?;
        world.write("config/mimeapps.list", "[Default Applications]\ninode/directory=files.desktop\n")?;
        world.write("start", &format!("#!/bin/sh\necho \"$* $XDG_ACTIVATION_TOKEN\" >> {}\n", world.folder.join("started").display()))?;
        fs::set_permissions(world.folder.join("start"), fs::Permissions::from_mode(0o755))?;
        let log = Log::default();
        let panel = connection::Builder::address(&*world.session.address)?.name("org.freedesktop.Notifications")?.serve_at("/org/freedesktop/Notifications", Board { log: log.clone(), next: 0 })?.build()?;
        let drive = BTreeMap::from([(udisks("Drive"), properties([("ConnectionBus", "".into()), ("Removable", false.into()), ("MediaRemovable", false.into()), ("MediaCompatibility", Vec::<String>::new().into())]))]);
        let disks = Pretend::new(&world.system, "org.freedesktop.UDisks2", DISKS, &[], Objects::from([(DISKS.into(), BTreeMap::new()), (format!("{DISKS}/drives/one"), drive)]))?;
        let bus = world.session.connect()?;
        Ok(Self { world, panel, log, disks, bus })
    }

    fn start(&mut self, program: &str) -> Result<()> { begin(&mut self.world, program).map(drop).with_context(|| format!("it doesn't start: {}", self.world.read("log").unwrap_or_default())) }

    /// The file system of a disk, in memory
    fn mount(&self, name: &str) -> Result<String> {
        let place = self.world.folder.join(name).to_string_lossy().into_owned();
        fs::create_dir_all(&place)?;
        let done = std::process::Command::new("mount").args(["-t", "tmpfs", "-o", &format!("size={SIZE}M"), "none", &place]).status()?;
        ensure!(done.success(), "can't mount {place}");
        Ok(place)
    }

    /// Leaves so many MiB.
    fn leave(&self, name: &str, free: u64) -> Result<()> {
        let file = fs::File::options().create(true).truncate(false).write(true).open(self.world.folder.join(name).join("fill"))?;
        let size = (SIZE - free) * MIB;
        file.set_len(size)?;
        if size > 0 {
            rustix::fs::fallocate(&file, rustix::fs::FallocateFlags::empty(), 0, size)?;
        }
        Ok(())
    }

    /// UDisks finds a disk.
    fn add(&self, name: &str, label: &str, read_only: bool, places: &[&str]) -> Result<()> {
        let places: Vec<Vec<u8>> = places.iter().map(|p| [p.as_bytes(), b"\0"].concat()).collect();
        self.disks.add(&block(name), BTreeMap::from([
            (udisks("Block"), properties([
                ("Device", text(&format!("/dev/{name}"))), ("Drive", Value::from(zbus::zvariant::ObjectPath::try_from(format!("{DISKS}/drives/one"))?)), ("IdLabel", label.to_owned().into()), ("IdUsage", "filesystem".into()),
                ("ReadOnly", read_only.into()), ("Size", (500u64 << 30).into()), ("HintSystem", true.into()), ("HintIgnore", false.into()), ("HintName", "".into()),
            ])),
            (udisks("Filesystem"), properties([("MountPoints", places.into())])),
        ]))
    }

    fn wait(&self, time: Duration) -> Result<()> {
        let end = Instant::now() + time;
        while Instant::now() < end {
            // Only a message lets ours see how late it is.
            self.bus.call_method(Some(NAME), "/", Some("org.freedesktop.DBus.Peer"), "Ping", &()).with_context(|| format!("no answer: {}", self.world.read("log").unwrap_or_default()))?;
            thread::sleep(Duration::from_millis(15).min(end.saturating_duration_since(Instant::now())));
        }
        Ok(())
    }

    /// The user closes a message or presses a button.
    fn answer(&self, id: u32, button: &str) -> Result<()> {
        let signal = |member: &str, body: &dyn Fn(&str) -> zbus::Result<()>| body(member);
        let place = ("/org/freedesktop/Notifications", "org.freedesktop.Notifications");
        if !button.is_empty() {
            signal("ActivationToken", &|m| self.panel.emit_signal(None::<&str>, place.0, place.1, m, &(id, "token")))?;
            signal("ActionInvoked", &|m| self.panel.emit_signal(None::<&str>, place.0, place.1, m, &(id, button)))?;
        }
        Ok(signal("NotificationClosed", &|m| self.panel.emit_signal(None::<&str>, place.0, place.1, m, &(id, 2u32)))?)
    }

    /// What has happened, without the folder of this world
    fn news(&self) -> Vec<String> {
        let folder = self.world.folder.to_string_lossy().into_owned();
        let mut all: Vec<_> = self.log.lock().expect("log").drain(..).map(|l| l.replace(&folder, "")).collect();
        // Which one of two programs is faster doesn't matter.
        all.extend(self.world.read("started").into_iter().flat_map(|s| s.lines().map(|l| format!("started {}", l.replace(&folder, ""))).collect::<Vec<_>>()));
        all
    }
}

fn both<T: Send>(work: impl Fn(&str) -> Result<T> + Sync) -> Result<[T; 2]> {
    let [theirs, ours] = thread::scope(|s| PROGRAMS.map(|p| { let work = &work; s.spawn(move || work(p)) }).map(|t| t.join().expect("a program")));
    Ok([theirs.context("KDE's")?, ours.context("ours")?])
}

/// What the user does with one disk, minute by minute
#[derive(Clone, Copy, Debug)]
enum Act {
    Nothing,
    Leave(u64),
    Close,
}

fn life(program: &str, acts: &[Act]) -> Result<Vec<Vec<String>>> {
    let mut side = Side::new(program)?;
    let place = side.mount("disk")?;
    side.start(program)?;
    side.add("sdb1", "Daten", false, &[&place])?;
    side.wait(MINUTE / 2)?;
    let mut shown = 0;
    acts.iter().map(|act| {
        match act {
            Act::Nothing => {}
            Act::Leave(free) => side.leave("disk", *free)?,
            Act::Close if shown > 0 => side.answer(shown, "")?,
            Act::Close => {}
        }
        side.wait(MINUTE)?;
        let news = side.news();
        shown += news.iter().filter(|n| n.starts_with("shows")).count() as u32;
        Ok(news)
    }).collect()
}

/// What takes longer than an hour, which is too rare in a life by chance
fn long_waits() -> [Vec<Act>; 2] {
    let wait = |minutes| std::iter::repeat_n(Act::Nothing, minutes);
    // Closed while the disk stays full: it comes back after an hour.
    let full = [Act::Leave(5), Act::Close].into_iter().chain(wait(75)).chain([Act::Close]).chain(wait(12)).collect();
    // Also an hour after there was room again, the next warning counts from what is left then.
    let again = [Act::Leave(5), Act::Leave(20), Act::Leave(10), Act::Leave(7)].into_iter().chain(wait(63)).chain([Act::Close, Act::Leave(4)]).chain(wait(21)).collect();
    [full, again]
}

fn by_chance(seed: u64) -> Vec<Act> {
    let mut r = Random(seed);
    let mut free = SIZE;
    (0..90).map(|i| match r.below(10) {
        // Some just wait.
        _ if seed.is_multiple_of(3) && i > 15 => Act::Nothing,
        0..4 => {
            let (any, few) = (r.below(SIZE), r.below(LIMIT));
            free = r.one(&[LIMIT - 1, LIMIT, LIMIT + 1, 1 + free / 2, free / 2, (free / 2).saturating_sub(1), (free + 1).min(SIZE), any, few]);
            Act::Leave(free)
        }
        4..6 => Act::Close,
        _ => Act::Nothing,
    }).collect()
}

#[test]
#[ignore = "needs KDE's program"]
fn same_warnings() -> Result<()> {
    let first = std::env::var("FIRST").ok().and_then(|n| n.parse().ok()).unwrap_or(1u64);
    let lives = (first..first + 6).map(by_chance).chain(long_waits()).enumerate();
    let results = thread::scope(|s| lives.map(|(number, acts)| s.spawn(move || -> Result<(usize, usize)> {
        let [theirs, ours] = both(|p| life(p, &acts))?;
        for (i, (a, b)) in theirs.iter().zip(&ours).enumerate() {
            ensure!(a == b, "life {number}, minute {i}, after {:?}:\nKDE's: {a:#?}\nours: {b:#?}", &acts[..=i]);
        }
        Ok((acts.len(), theirs.iter().flatten().filter(|n| n.starts_with("shows")).count()))
    })).collect::<Vec<_>>().into_iter().map(|t| t.join().expect("a life")).collect::<Vec<_>>());
    let (mut minutes, mut warnings) = (0, 0);
    for result in results {
        let (m, w) = result?;
        (minutes, warnings) = (minutes + m, warnings + w);
    }
    println!("{minutes} minutes, {warnings} warnings, 0 differ");
    ensure!(warnings > 20, "only {warnings} warnings");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_disks() -> Result<()> {
    let look = |program: &str, map: bool| -> Result<Vec<Vec<String>>> {
        let mut side = Side::new(program)?;
        if map {
            side.world.write("home/.local/share/applications/org.kde.filelight.desktop", &format!("[Desktop Entry]\nType=Application\nName=Filelight\nExec={} map %u\n", side.world.folder.join("start").display()))?;
        }
        let place = |name: &str| side.mount(name);
        let [named, plain, fixed, cache, twice, later] = ["named", "plain", "fixed", "cache", "twice", "later"].map(place);
        let (named, plain, fixed, cache, twice, later) = (named?, plain?, fixed?, cache?, twice?, later?);
        side.world.write("cache/CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55\n")?;
        // Two are there from the start.
        side.add("sda1", "Eins %2 %", false, &[&named])?;
        side.add("sda2", "", true, &[&fixed])?;
        side.start(program)?;
        side.add("sda3", "", false, &[&plain])?;
        side.add("sda4", "Cache", false, &[&cache])?;
        side.add("sda5", "Zwei", false, &[&twice, "/nowhere"])?;
        side.add("sda6", "Neu", false, &[])?;
        side.wait(MINUTE / 2)?;
        let all = ["named", "plain", "fixed", "cache", "twice"];
        all.iter().try_for_each(|n| side.leave(n, 3))?;
        side.wait(MINUTE)?;
        let mut out = vec![side.news()];
        // Which number a message has depends on which disk came first.
        let numbers = ["Eins", "sda3", "Zwei"].map(|name| out[0].iter().position(|n| n.contains(name)).map_or(0, |at| at as u32 + 1));
        out[0].sort();
        let mut step = |side: &Side, wait| -> Result<()> {
            side.wait(wait)?;
            let mut news = side.news();
            news.sort();
            out.push(news);
            Ok(())
        };
        for (id, button) in numbers.into_iter().zip(["1", "", "1"]) {
            side.answer(id, button)?;
        }
        step(&side, MINUTE)?;
        // Now somebody mounts the last one, fills it, and takes it out.
        let places = |p: &[&str]| p.iter().map(|p| [p.as_bytes(), b"\0"].concat()).collect::<Vec<Vec<u8>>>();
        side.disks.set(&block("sda6"), &udisks("Filesystem"), "MountPoints", places(&[&later]))?;
        side.wait(MINUTE / 2)?;
        side.leave("later", 2)?;
        step(&side, MINUTE)?;
        side.disks.set(&block("sda6"), &udisks("Filesystem"), "MountPoints", places(&[]))?;
        step(&side, MINUTE)?;
        side.leave("later", SIZE)?;
        side.disks.set(&block("sda6"), &udisks("Filesystem"), "MountPoints", places(&[&later]))?;
        side.wait(MINUTE / 2)?;
        side.leave("later", 2)?;
        step(&side, MINUTE)?;
        side.disks.remove(&block("sda6"))?;
        step(&side, MINUTE)?;
        Ok(out)
    };
    for map in [false, true] {
        let [mut theirs, mut ours] = both(|p| look(p, map))?;
        // After a button, KDE's closes the message, too. The panel has done that already.
        let closes = |all: &[String]| all.iter().filter(|n| n.starts_with("closes")).count();
        ensure!((closes(&theirs[1]), closes(&ours[1])) == (2, 0), "{theirs:#?} {ours:#?}");
        theirs[1].retain(|n| !n.starts_with("closes"));
        // KDE's only passes on the token if there is a compositor.
        for line in ours.iter_mut().flatten().filter(|n| n.starts_with("started")) {
            ensure!(line.ends_with(" token"), "no token: {line}");
            line.truncate(line.len() - "token".len());
        }
        ensure!(theirs == ours, "with a map: {map}\nKDE's: {theirs:#?}\nours: {ours:#?}");
        println!("{theirs:#?}");
    }
    Ok(())
}

/// KDE's says nothing if there was too little from the start.
#[test]
#[ignore = "needs KDE's program"]
fn full_at_the_start() -> Result<()> {
    let [theirs, ours] = both(|program| {
        let mut side = Side::new(program)?;
        let place = side.mount("disk")?;
        side.leave("disk", 1)?;
        side.add("sdb1", "Daten", false, &[&place])?;
        side.start(program)?;
        side.wait(5 * MINUTE)?;
        Ok(side.news())
    })?;
    ensure!(theirs.is_empty(), "KDE's is better now: {theirs:#?}");
    ensure!(ours.iter().filter(|n| n.starts_with("shows")).count() == 1 && ours[0].contains("Daten"), "{ours:#?}");
    Ok(())
}

/// For a while nobody shows messages. Then UDisks2 starts again, and finds a disk while nobody listens. Only ours.
#[test]
#[ignore = "needs the finished system"]
fn others_start_again() -> Result<()> {
    let mut side = Side::new(PROGRAMS[1])?;
    let [first, second] = [side.mount("first")?, side.mount("second")?];
    side.start(PROGRAMS[1])?;
    side.add("sdb1", "Eins", false, &[&first])?;
    side.wait(MINUTE / 2)?;
    side.panel.release_name("org.freedesktop.Notifications")?;
    side.leave("first", 5)?;
    side.wait(3 * MINUTE)?;
    ensure!(side.news().is_empty());
    side.panel.request_name("org.freedesktop.Notifications")?;
    side.wait(2 * MINUTE)?;
    let news = side.news();
    ensure!(news.len() == 1 && news[0].contains("Eins"), "{news:#?}\n{:?}", side.world.read("log"));

    side.disks.bus.release_name("org.freedesktop.UDisks2")?;
    side.add("sdb2", "Zwei", false, &[&second])?;
    side.wait(MINUTE / 2)?;
    side.disks.bus.request_name("org.freedesktop.UDisks2")?;
    side.wait(MINUTE / 2)?;
    side.leave("second", 5)?;
    side.wait(2 * MINUTE)?;
    let news = side.news();
    ensure!(news.len() == 1 && news[0].contains("Zwei"), "{news:#?}\n{:?}", side.world.read("log"));
    Ok(())
}

#[test]
#[ignore = "needs the finished system"]
fn again_after_muting() -> Result<()> {
    let mut side = Side::new(PROGRAMS[1])?;
    let place = side.mount("first")?;
    let file = "config/freespacenotifier.notifyrc";
    side.world.write(file, "[Event/freespacenotif]\nAction=None\n")?;
    side.start(PROGRAMS[1])?;
    side.add("sdb1", "Eins", false, &[&place])?;
    side.leave("first", 5)?;
    side.wait(2 * MINUTE)?;
    ensure!(side.news().is_empty(), "nobody wanted to see it");
    side.world.write(file, "[Event/freespacenotif]\nAction=Popup\n")?;
    side.wait(2 * MINUTE)?;
    let news = side.news();
    ensure!(news.len() == 1, "heard {news:#?}");
    Ok(())
}
