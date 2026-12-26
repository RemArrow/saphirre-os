// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Day and night come and go, and people change their minds. Afterwards, the settings of the whole look have to be the same.
use super::*;
use crate::stage::{Screen, Stage};

const LOOKS: [&str; 5] = ["org.kde.breeze.desktop", "org.kde.breezedark.desktop", "org.kde.breezetwilight.desktop", "org.saphirre.rice-onyx", "org.saphirre.rice-saphirre-light"];
const START: i64 = 1_800_000_000;
const DAY: i64 = 86_400;
type Cycle = (i64, i64, i64, i64, i64);

fn answer(cycles: &[Cycle]) -> HashMap<&'static str, Value<'static>> {
    HashMap::from([("Cookie", Value::from(7u32)), ("Schedule", Value::from(("dynamic", Value::from(cycles.to_vec()))))])
}

/// The service that knows when it gets dark
struct Night(Arc<Mutex<Vec<Cycle>>>, Log);

#[interface(name = "org.kde.NightTime.Manager")]
impl Night {
    fn subscribe(&self, _options: HashMap<String, OwnedValue>) -> HashMap<&'static str, Value<'static>> {
        self.1.lock().expect("log").push("subscribed".into());
        answer(&self.0.lock().expect("cycles"))
    }

    fn unsubscribe(&self, cookie: u32) { self.1.lock().expect("log").push(format!("unsubscribed {cookie}")); }
}

struct Side {
    world: World,
    bus: Connection,
    stage: Stage,
    night: Connection,
    cycles: Arc<Mutex<Vec<Cycle>>>,
    log: Log,
}

/// Everything that can happen
#[derive(Clone, Debug)]
enum Step {
    Settings(String),
    /// Seconds, as if somebody else had told the time
    Clock(i64),
    Schedule(Vec<Cycle>),
    Away(u32),
    Back,
}

fn cycles(start: i64, dawn: i64, dusk: i64, long: i64) -> Vec<Cycle> {
    (-1..7).map(|day| {
        let noon = (start.div_euclid(DAY) + day) * DAY + DAY / 2;
        let at = |time: i64| (noon + time) * 1000;
        (at(0), at(-dawn), at(long - dawn), at(dusk), at(dusk + long))
    }).collect()
}

fn settings(on: bool, idle: Option<bool>, light: &str, dark: &str, now: &str) -> String {
    let idle = idle.map(|i| format!("AutomaticLookAndFeelOnIdle={i}\n")).unwrap_or_default();
    format!("[KDE]\nAutomaticLookAndFeel={on}\n{idle}DefaultDarkLookAndFeel={dark}\nDefaultLightLookAndFeel={light}\nLookAndFeelPackage={now}\nSingleClick=true\n")
}

impl Side {
    fn new(program: &str, first: &str, cycles: Vec<Cycle>) -> Result<Self> {
        let mut world = world(program)?;
        world.zone = "UTC".into();
        let socket = world.folder.join("wayland");
        let stage = Stage::open(&socket, vec![Screen::new("eDP-1", 1, 5000)])?;
        world.variables.retain(|(k, _)| k != "QT_QPA_PLATFORM" && k != "TZ");
        world.variables.extend([("QT_QPA_PLATFORM", "wayland"), ("WAYLAND_DISPLAY", &*socket.to_string_lossy()), ("TZ", "UTC")].map(|(k, v)| (k.to_owned(), v.to_owned())));
        world.write("config/kdeglobals", first)?;
        let (cycles, log) = (Arc::new(Mutex::new(cycles)), Log::default());
        let night = connection::Builder::address(&*world.session.address)?.serve_at("/org/kde/NightTime/Manager", Night(cycles.clone(), log.clone()))?.name("org.kde.NightTime")?.build()?;
        let bus = begin(&mut world, program)?;
        Ok(Self { world, bus, stage, night, cycles, log })
    }

    fn go(&self, step: &Step) -> Result<()> {
        match step {
            Step::Settings(text) => {
                self.world.write("config/kdeglobals", text)?;
                let news = HashMap::from([("KDE", vec![b"DefaultDarkLookAndFeel".to_vec()])]);
                self.bus.emit_signal(None::<&str>, "/kdeglobals", "org.kde.kconfig.notify", "ConfigChanged", &news)?;
            }
            Step::Clock(time) => self.world.set_clock(*time)?,
            Step::Schedule(all) => {
                all.clone_into(&mut self.cycles.lock().expect("cycles"));
                self.night.emit_signal(None::<&str>, "/org/kde/NightTime/Manager", "org.kde.NightTime.Manager", "Refreshed", &answer(all))?;
            }
            Step::Away(time) => self.stage.away(*time),
            Step::Back => self.stage.back(),
        }
        Ok(())
    }

    /// Everything that has been written
    fn look(&self) -> Result<BTreeMap<String, String>> {
        let mut all = BTreeMap::new();
        for folder in ["config", "config/kdedefaults", "state"] {
            for file in fs::read_dir(self.world.folder.join(folder)).into_iter().flatten().flatten() {
                let name = format!("{folder}/{}", file.file_name().to_string_lossy());
                // The first three belong to other parts of KDE's program.
                if file.path().is_file() && !["kded5rc", "kconf_updaterc", "ktimezonedrc", ".lock"].iter().any(|n| name.contains(n)) {
                    let mut lines: Vec<_> = fs::read_to_string(file.path())?.lines().map(ToOwned::to_owned).collect();
                    let mut group = String::new();
                    for line in &mut lines {
                        if line.starts_with('[') { group.clone_from(line) } else { *line = format!("{group} {line}") }
                    }
                    lines.sort();
                    all.insert(name, lines.join("\n"));
                }
            }
        }
        Ok(all)
    }

    /// Whether a look is being applied. That can take seconds.
    fn is_busy(&self) -> bool {
        let (tool, mine) = ("plasma-apply-lookandfeel", self.world.folder.to_string_lossy());
        let has = |process: &Path, file: &str, text: &str| fs::read(process.join(file)).is_ok_and(|all| String::from_utf8_lossy(&all).contains(text));
        fs::read_dir("/proc").into_iter().flatten().flatten().any(|p| has(&p.path(), "cmdline", tool) && has(&p.path(), "environ", &mine))
    }

    fn package(&self) -> String { self.world.read("config/kdeglobals").unwrap_or_default().lines().find_map(|l| l.strip_prefix("LookAndFeelPackage=")).unwrap_or_default().into() }
}

/// Until both have the same, or for this long.
fn same(sides: &[Side; 2], wait: Duration) -> Result<Vec<String>> {
    let start = Instant::now();
    loop {
        let is_busy = sides.iter().any(Side::is_busy);
        let [theirs, ours] = [sides[0].look()?, sides[1].look()?];
        if theirs == ours && !is_busy {
            return Ok(Vec::new());
        }
        if start.elapsed() > wait {
            let mut out = Vec::new();
            for name in theirs.keys().chain(ours.keys()).collect::<std::collections::BTreeSet<_>>() {
                let [a, b] = [&theirs, &ours].map(|all| all.get(name).map(|t| t.lines().collect::<Vec<_>>()).unwrap_or_default());
                out.extend(a.iter().filter(|l| !b.contains(l)).map(|l| format!("only KDE's: {name} {l}")));
                out.extend(b.iter().filter(|l| !a.contains(l)).map(|l| format!("only ours: {name} {l}")));
            }
            return Ok(out);
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn story(seed: u64) -> Result<(usize, usize)> {
    let mut r = Random(seed * 77 + 5);
    let mut time = START;
    let some = |r: &mut Random, time: i64| {
        // Near the middle of dawn or dusk as well as anywhere
        let long = r.one(&[0, 60, 1800, 3600, 7201]);
        cycles(time, 1 + r.below(40_000) as i64, r.below(40_000) as i64, long)
    };
    let wish = |r: &mut Random| {
        let on = r.below(5) > 0;
        settings(on, r.one(&[None, Some(true), Some(false), Some(false)]), r.one(&LOOKS), r.one(&LOOKS), r.one(&LOOKS))
    };
    let (first, now) = (wish(&mut r), some(&mut r, time));
    let sides = [Side::new(PROGRAMS[0], &first, now.clone())?, Side::new(PROGRAMS[1], &first, now.clone())?];
    let (mut known, mut log, mut switched) = (now, vec![first], 0);
    let mut before = String::new();
    for _ in 0..9 {
        // Whoever is slower must not miss a step.
        thread::sleep(Duration::from_millis(400));
        let wrong = same(&sides, Duration::from_secs(12))?;
        ensure!(wrong.is_empty(), "story {seed}: after {log:#?}\n{}\nours says {}", wrong.join("\n"), sides[1].world.read("log").unwrap_or_default());
        let package = sides[1].package();
        switched += usize::from(package != before);
        before = package;
        let mut steps = match r.below(6) {
            0 | 1 => vec![Step::Settings(wish(&mut r))],
            2 => {
                known = some(&mut r, time);
                vec![Step::Schedule(known.clone())]
            }
            // Somebody else hears about the new time, and the schedule gets a little different.
            3 | 4 => {
                let cycle = r.one(&known);
                let edge = r.one(&[(cycle.1 + cycle.2) / 2, (cycle.3 + cycle.4) / 2, cycle.1, cycle.4]) / 1000;
                time = edge + r.one(&[-3600, -61, -6, -4, 0, 1, 59, 4000]);
                known[0].0 -= 1;
                vec![Step::Clock(time), Step::Schedule(known.clone())]
            }
            _ => vec![Step::Away(4999)],
        };
        if r.below(2) == 0 {
            steps.push(Step::Away(5000));
        }
        if matches!(&steps[0], Step::Settings(text) if text.contains("AutomaticLookAndFeel=false")) {
            // A change that waits until nobody is there still comes in KDE's, although it's off.
            for step in [Step::Away(5000), Step::Back] {
                sides.iter().try_for_each(|s| s.go(&step))?;
                thread::sleep(Duration::from_millis(400));
            }
            let wrong = same(&sides, Duration::from_secs(12))?;
            ensure!(wrong.is_empty(), "story {seed}: before it's off, after {log:#?}\n{}", wrong.join("\n"));
        }
        for step in steps {
            sides.iter().try_for_each(|s| s.go(&step))?;
            if !matches!(step, Step::Clock(_)) {
                thread::sleep(Duration::from_millis(400));
            }
            log.push(format!("{step:?}"));
        }
        sides.iter().try_for_each(|s| s.go(&Step::Back))?;
    }
    Ok((9, switched))
}

#[test]
#[ignore = "needs KDE's program"]
fn same_looks() -> Result<()> {
    let next = std::sync::atomic::AtomicU64::new(0);
    let results = Mutex::new(Vec::new());
    thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if n >= 36 {
                    break;
                }
                let result = story(n);
                if let Err(e) = &result {
                    println!("{e:#}");
                }
                results.lock().expect("results").push(result);
            });
        }
    });
    let results = results.into_inner()?;
    let good: Vec<_> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
    println!("{} things happened, {} new looks: {} of {} differ", good.iter().map(|g| g.0).sum::<usize>(), good.iter().map(|g| g.1).sum::<usize>(), results.len() - good.len(), results.len());
    ensure!(good.len() == results.len(), "not the same");
    Ok(())
}

/// The change comes by itself, and nobody asks when it's off.
#[test]
#[ignore = "needs KDE's program"]
fn dusk() -> Result<()> {
    let first = settings(true, Some(false), LOOKS[2], LOOKS[1], LOOKS[0]);
    // It gets dark in eight seconds.
    let sides = [0, 1].map(|n| {
        let noon = (START - 20_000) * 1000;
        Side::new(PROGRAMS[n], &first, vec![(noon, noon - 1000, noon - 1000, (START - 52) * 1000, (START + 68) * 1000), (noon + DAY * 1000, noon + DAY * 1000 - 1000, noon + DAY * 1000 - 1000, noon + DAY * 1000 + 1000, noon + DAY * 1000 + 1000)])
    });
    let [a, b] = sides;
    let sides = [a?, b?];
    let start = Instant::now();
    let wait = |look: &str| -> Result<[Duration; 2]> {
        let mut times = [None; 2];
        while times.contains(&None) {
            for (side, time) in sides.iter().zip(&mut times) {
                if time.is_none() && side.package() == look {
                    *time = Some(start.elapsed());
                }
            }
            ensure!(start.elapsed() < Duration::from_secs(25), "{look} after {times:?}: {}", sides[1].world.read("log").unwrap_or_default());
            thread::sleep(Duration::from_millis(5));
        }
        Ok(times.map(Option::unwrap_or_default))
    };
    let day = wait(LOOKS[2])?;
    // Whoever gets the schedule after the clock has moved doesn't wait any more.
    for side in &sides {
        while side.log.lock().expect("log").is_empty() {
            ensure!(start.elapsed() < Duration::from_secs(20), "nobody asked when it gets dark");
            thread::sleep(Duration::from_millis(5));
        }
    }
    thread::sleep(Duration::from_millis(500));
    sides.iter().try_for_each(|s| s.go(&Step::Clock(START + 8)))?;
    let night = wait(LOOKS[1])?;
    println!("day after {day:?}, night after {night:?}");
    ensure!(night.iter().all(|t| (4..11).contains(&t.as_secs())), "too early or too late");
    ensure!(same(&sides, Duration::from_secs(5))?.is_empty(), "not the same look");
    let off = settings(false, None, LOOKS[2], LOOKS[1], LOOKS[1]);
    sides[1].go(&Step::Settings(off))?;
    let log = settled(|| Ok(sides[1].log.lock().expect("log").clone()), Some(&vec!["subscribed".into(), "unsubscribed 7".into()]))?;
    ensure!(log == ["subscribed", "unsubscribed 7"], "{log:?}");
    Ok(())
}
