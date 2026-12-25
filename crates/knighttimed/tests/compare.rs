// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our service next to KDE's. Only for tests/services/compare.sh, which sets everything up.
//! Different on purpose: a time that can't be read counts as the usual one, not as midnight, and so does a source that doesn't exist.
use anyhow::{Result, ensure};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use saphirre_kde::testing::{Random, World, interface};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator};
use zbus::interface;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{MatchRule, message};

const NAME: &str = "org.kde.NightTime";
const PATH: &str = "/org/kde/NightTime/Manager";
const PROGRAMS: [&str; 2] = ["/usr/lib/knighttimed", "/work/target/release/saphirre-knighttimed"];
type Data = HashMap<String, OwnedValue>;

fn worlds(zone: &str) -> Result<[World; 2]> { Ok([World::new(zone)?, World::new(zone)?]) }

fn start(worlds: &mut [World; 2]) -> Result<[Connection; 2]> {
    let [a, b] = worlds;
    Ok([a.start(PROGRAMS[0], NAME)?, b.start(PROGRAMS[1], NAME)?])
}

fn subscribe(bus: &Connection) -> Result<Data> {
    let reply = bus.call_method(Some(NAME), PATH, Some("org.kde.NightTime.Manager"), "Subscribe", &HashMap::<&str, Value>::new())?;
    Ok(reply.body().deserialize()?)
}

fn schedule(data: &Data) -> String { data.get("Schedule").map(|s| format!("{s:?}")).unwrap_or_default() }

/// The same signal as KDE's settings send.
fn changed(bus: &Connection) -> Result<()> {
    let changes = HashMap::from([("General", vec![b"Source".to_vec()])]);
    Ok(bus.emit_signal(None::<&str>, "/knighttimerc", "org.kde.kconfig.notify", "ConfigChanged", &(changes,))?)
}

/// All refreshes that a program sends to `bus`.
fn refreshes(bus: &Connection) -> Result<mpsc::Receiver<String>> {
    let rule = MatchRule::builder().msg_type(message::Type::Signal).interface("org.kde.NightTime.Manager")?.member("Refreshed")?.build();
    let messages = MessageIterator::for_match_rule(rule, bus, Some(1000))?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        for data in messages.flatten().filter_map(|m| m.body().deserialize::<Data>().ok()) {
            if send.send(schedule(&data)).is_err() {
                break;
            }
        }
    });
    Ok(receive)
}

/// Until both say the same. Ours may answer first and tell the news afterwards.
fn settle(buses: &[Connection; 2]) -> Result<[String; 2]> {
    let start = Instant::now();
    loop {
        let [a, b] = [schedule(&subscribe(&buses[0])?), schedule(&subscribe(&buses[1])?)];
        if a == b || start.elapsed() > Duration::from_secs(1) {
            return Ok([a, b]);
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// Where the clocks go back without summer time ending, Qt doesn't know which of the two same times it means. We do.
fn qt_confused(zone: &TimeZone, theirs: &str, ours: &str) -> bool {
    let times = |text: &str| text.split("I64(").skip(1).filter_map(|t| Timestamp::from_millisecond(t.split(')').next()?.parse().ok()?).ok()).collect::<Vec<_>>();
    let (a, b) = (times(theirs), times(ours));
    let twice = |t| zone.to_ambiguous_timestamp(zone.to_datetime(t)).is_ambiguous();
    !a.is_empty() && a.len() == b.len() && a.iter().zip(&b).all(|(&a, &b)| a == b || (twice(a) && zone.to_datetime(a) == zone.to_datetime(b)))
}

const ZONES: [&str; 32] = [
    "UTC", "Europe/Berlin", "Europe/London", "Europe/Dublin", "America/New_York", "America/St_Johns", "America/Sao_Paulo", "America/Havana",
    "America/Santiago", "America/Asuncion", "America/Nuuk", "America/Scoresbysund", "Africa/Casablanca", "Africa/Cairo", "Asia/Tehran", "Asia/Kolkata",
    "Asia/Kathmandu", "Asia/Tokyo", "Asia/Beirut", "Asia/Gaza", "Australia/Lord_Howe", "Australia/Adelaide", "Australia/Sydney", "Pacific/Apia",
    "Pacific/Auckland", "Pacific/Chatham", "Pacific/Kiritimati", "Pacific/Pago_Pago", "Pacific/Easter", "Antarctica/Troll", "Asia/Pyongyang", "Europe/Moscow",
];

fn settings(r: &mut Random) -> String {
    let mut s = String::from("[General]\n");
    let source = r.one(&["Location", "Times", "times", "LOCATION", "1", "0", ""]);
    if !source.is_empty() {
        s += &format!("Source={source}\n");
    }
    s += "[Location]\n";
    if r.below(8) != 0 {
        s += &format!("Automatic={}\n", r.one(&["false", "no", "0", "off", "False"]));
    }
    let (latitude, longitude) = match r.below(10) {
        0 => (r.one(&[90., -90., 91., 0., 66.56, 65.7, -67.4, f64::NAN]), r.one(&[180., -180., 181., 0., 179.99])),
        1..=3 => (r.range(55., 72.) * r.one(&[1., -1.]), r.range(-180., 180.)),
        _ => (r.range(-60., 60.), r.range(-180., 180.)),
    };
    s += &format!("Latitude={latitude}\nLongitude={longitude}\n[Times]\n");
    for key in ["SunriseStart", "SunsetStart"] {
        if r.below(5) != 0 {
            let (h, m, sec) = (r.below(24), r.below(60), r.below(60));
            s += &match r.below(4) {
                0 => format!("{key}={h:02}:{m:02}\n"),
                1 => format!("{key}={h:02}:00:00\n"),
                2 => format!("{key}={h:02}:{m:02}:{sec:02}.{:03}\n", r.below(1000)),
                _ => format!("{key}={h:02}:{m:02}:{sec:02}\n"),
            };
        }
    }
    if r.below(4) != 0 {
        s += &format!("TransitionDuration={}\n", r.one(&["0", "60", "1800", "3600", "86400", "-5", "abc", "1.5", "90061"]));
    }
    s
}

/// Half of the time around a change of the clocks.
fn moment(r: &mut Random, zone: &TimeZone) -> i64 {
    let any = r.range(946_684_800., 3_000_000_000.) as i64;
    let next = Timestamp::from_second(any).ok().and_then(|t| zone.following(t).next());
    match next {
        Some(t) if r.below(2) == 0 => t.timestamp().saturating_add((r.below(20 * 86400) as i64 - 10 * 86400).seconds()).map_or(any, |t| t.as_second()),
        _ => any,
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn schedules() -> Result<()> {
    let [steps, bad, confused] = [0; 3].map(AtomicU32::new);
    let next = Mutex::new(ZONES.iter().enumerate());
    thread::scope(|scope| {
        let work = || -> Result<()> {
            while let Some((i, zone)) = { next.lock().unwrap().next() } {
                let (mut r, tz) = (Random(i as u64 + 77), TimeZone::get(zone)?);
                let mut worlds = worlds(zone)?;
                let buses = start(&mut worlds)?;
                let news = [refreshes(&buses[0])?, refreshes(&buses[1])?];
                settle(&buses)?;
                for step in 0..250 {
                    let (text, time) = (settings(&mut r), moment(&mut r, &tz));
                    for (w, bus) in worlds.iter().zip(&buses) {
                        w.write("config/knighttimerc", &text)?;
                        w.set_clock(time)?;
                        changed(bus)?;
                    }
                    let start = Instant::now();
                    let [a, b] = settle(&buses).inspect_err(|e| {
                        println!("{e}: {:?}, {zone} at {time}, step {step}\n{text}", worlds.each_mut().map(|w| w.end()));
                    })?;
                    if start.elapsed() > Duration::from_millis(300) {
                        println!("{zone}, step {step}: {:?}", start.elapsed());
                    }
                    steps.fetch_add(1, Ordering::Relaxed);
                    if !text.contains("Automatic") {
                        // There is no location service. Both have to hear that before the clock changes again.
                        thread::sleep(Duration::from_millis(10));
                    }
                    if a != b && qt_confused(&tz, &a, &b) {
                        confused.fetch_add(1, Ordering::Relaxed);
                    } else if a != b && bad.fetch_add(1, Ordering::Relaxed) < 30 {
                        println!("{zone} at {time}, step {step}:\n{text}\n KDE {a}\nours {b}");
                    }
                }
                thread::sleep(Duration::from_millis(50));
                let [a, b] = news.map(|n| n.try_iter().collect::<Vec<_>>());
                if a.len() != b.len() || !a.iter().zip(&b).all(|(a, b)| a == b || qt_confused(&tz, a, b)) {
                    bad.fetch_add(1, Ordering::Relaxed);
                    println!("{zone}: {} refreshes, ours {}", a.len(), b.len());
                }
                if i == 0 {
                    for (w, who) in worlds.iter().zip(["KDE's", "ours"]) {
                        let (own, all, time) = w.cost()?;
                        println!("{who}: {own} kB of its own, {all} kB with libraries, {time} ms for {} answers", 250);
                    }
                }
            }
            Ok(())
        };
        let threads: Vec<_> = (0..6).map(|_| scope.spawn(work)).collect();
        threads.into_iter().try_for_each(|t| t.join().expect("a thread failed"))
    })?;
    let [steps, bad, confused] = [steps, bad, confused].map(AtomicU32::into_inner);
    println!("{steps} settings in {} time zones: {bad} differ, {confused} where Qt confuses two times", ZONES.len());
    ensure!(bad == 0 && confused < 5);
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn interfaces() -> Result<()> {
    let mut worlds = worlds("UTC")?;
    let buses = start(&mut worlds)?;
    for path in [PATH, "/org/kde/NightTime"] {
        let [a, b] = [interface(&buses[0], NAME, path)?, interface(&buses[1], NAME, path)?];
        println!("{path}: {a:#?}");
        assert_eq!(a, b);
    }
    // A second one leaves again, and the first goes on.
    for (w, program) in worlds.iter_mut().zip(PROGRAMS) {
        assert!(w.command(program).status()?.success());
        assert!(w.running());
    }
    for bus in &buses {
        bus.call_method(Some(NAME), "/MainApplication", Some("org.qtproject.Qt.QCoreApplication"), "quit", &()).ok();
    }
    thread::sleep(Duration::from_millis(200));
    let running = worlds.each_mut().map(|w| w.running());
    assert_eq!(running, [false; 2], "still running after quit");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn subscribers() -> Result<()> {
    let mut worlds = worlds("Europe/Berlin")?;
    let buses = start(&mut worlds)?;
    let mut seen = Vec::new();
    for (w, bus) in worlds.iter().zip(&buses) {
        let (second, silent) = (w.session.connect()?, w.session.connect()?);
        let news = [refreshes(bus)?, refreshes(&second)?, refreshes(&silent)?];
        let mut numbers = Vec::new();
        let unsubscribe = |bus: &Connection, cookie: u32| bus.call_method(Some(NAME), PATH, Some("org.kde.NightTime.Manager"), "Unsubscribe", &cookie).is_ok();
        for bus in [bus, &second, bus] {
            numbers.push(format!("{:?}", subscribe(bus)?["Cookie"]));
        }
        let mut time = 1_800_000_000;
        let mut counts = Vec::new();
        let mut next = || -> Result<()> {
            time += 86400;
            w.set_clock(time)?;
            changed(&silent)?;
            thread::sleep(Duration::from_millis(100));
            counts.push(news.iter().map(|n| n.try_iter().count()).collect::<Vec<_>>());
            Ok(())
        };
        next()?; // the first two
        numbers.push(unsubscribe(bus, 0).to_string());
        next()?; // still both
        numbers.push(unsubscribe(&second, 2).to_string()); // not its own
        next()?;
        numbers.push(unsubscribe(bus, 2).to_string());
        next()?; // only the second
        numbers.push(unsubscribe(bus, 2).to_string());
        second.close()?;
        next()?;
        let reply = bus.call_method(Some(NAME), PATH, Some("org.freedesktop.DBus.Properties"), "Get", &("org.kde.NightTime.Manager", "Version"))?;
        numbers.push(format!("{:?}", reply.body().deserialize::<OwnedValue>()?));
        seen.push((numbers, counts));
    }
    println!("{:?}", seen[0]);
    assert_eq!(seen[0], seen[1]);
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn migration() -> Result<()> {
    let mut r = Random(5);
    let mut both = Vec::new();
    for i in 0..60 {
        let mut kwin = String::from("[Compositing]\nBackend=OpenGL\n\n[NightColor]\nActive=true\n");
        for (key, values) in [
            ("Mode", &["Times", "Automatic", "Location", "Constant", "DarkLight", ""][..]), ("MorningBeginFixed", &["0600", "0730", "2359", ""]), ("EveningBeginFixed", &["1800", "1915", "0000", ""]),
            ("TransitionTime", &["30", "1", "120", ""]), ("LatitudeFixed", &["52.52", "0", "-0.00001", "90", ""]), ("LongitudeFixed", &["13.405", "0", "-179.123456789", ""]), ("LatitudeAuto", &["1", ""]),
        ] {
            let value = r.one(values);
            if !value.is_empty() {
                kwin += &format!("{key}={value}\n");
            }
        }
        let system = if r.below(3) == 0 { "[NightColor]\nTransitionTime=45\nMode=Times\n" } else { "" };
        let defaults = if r.below(3) == 0 { "[Times]\nTransitionDuration=600\n[General]\nSource=Times\n" } else { "" };
        let old = if r.below(4) == 0 { "[Location]\nAutomatic=false\nLatitude=5\n\n[Times]\nSunsetStart=20:00:00\n" } else { "" };
        let mut worlds = worlds("UTC")?;
        for w in &worlds {
            for (file, text) in [("config/kwinrc", &*kwin), ("system/kwinrc", system), ("system/knighttimerc", defaults), ("config/knighttimerc", old)] {
                if !text.is_empty() {
                    w.write(file, text)?;
                }
            }
        }
        let buses = start(&mut worlds)?;
        let [a, b] = settle(&buses)?;
        let files = worlds.each_ref().map(|w| ["config/kwinrc", "config/knighttimerc", "config/kwinrc.lock"].map(|f| w.read(f)));
        if files[0] != files[1] || a != b {
            println!("{i}: {kwin}\nsystem {system}{defaults}\n KDE {:#?}\nours {:#?}", files[0], files[1]);
        }
        both.push(files[0] == files[1] && a == b);
    }
    println!("{} old settings moved, {} differ", both.len(), both.iter().filter(|b| !**b).count());
    assert!(both.iter().all(|b| *b));
    Ok(())
}

type Log = Arc<Mutex<Vec<String>>>;
struct Geo;
struct GeoClient(Log);
struct GeoPlace(f64, f64);

#[interface(name = "org.freedesktop.GeoClue2.Manager")]
impl Geo {
    fn get_client(&self) -> OwnedObjectPath { ObjectPath::from_static_str_unchecked("/client").into() }
}

#[interface(name = "org.freedesktop.GeoClue2.Client")]
impl GeoClient {
    fn start(&self) { self.0.lock().unwrap().push("start".into()); }
    fn stop(&self) {}
    #[zbus(property)]
    fn desktop_id(&self) -> String { String::new() }
    #[zbus(property)]
    fn set_desktop_id(&mut self, id: String) { self.0.lock().unwrap().push(id); }
    #[zbus(property)]
    fn requested_accuracy_level(&self) -> u32 { 0 }
    #[zbus(property)]
    fn set_requested_accuracy_level(&mut self, _level: u32) {}
    #[zbus(property)]
    fn time_threshold(&self) -> u32 { 0 }
    #[zbus(property)]
    fn set_time_threshold(&mut self, _seconds: u32) {}
}

#[interface(name = "org.freedesktop.GeoClue2.Location")]
impl GeoPlace {
    #[zbus(property)]
    fn latitude(&self) -> f64 { self.0 }
    #[zbus(property)]
    fn longitude(&self) -> f64 { self.1 }
    #[zbus(property)]
    fn accuracy(&self) -> f64 { 1000. }
    #[zbus(property)]
    fn altitude(&self) -> f64 { -f64::MAX }
    #[zbus(property)]
    fn speed(&self) -> f64 { -1. }
    #[zbus(property)]
    fn heading(&self) -> f64 { -1. }
    #[zbus(property)]
    fn description(&self) -> String { String::new() }
    #[zbus(property)]
    fn timestamp(&self) -> (u64, u64) { (1_800_000_000, 0) }
}

#[test]
#[ignore = "needs KDE's program"]
fn places() -> Result<()> {
    let mut worlds = worlds("Europe/Berlin")?;
    let mut services = Vec::new();
    let logs: [Log; 2] = Default::default();
    for (w, log) in worlds.iter().zip(&logs) {
        w.write("state/knighttimestaterc", "[AutomaticLocation]\nAvailable=true\nLatitude=52.5\nLongitude=13.4\n")?;
        let bus = w.system.connect()?;
        bus.object_server().at("/org/freedesktop/GeoClue2/Manager", Geo)?;
        bus.object_server().at("/client", GeoClient(log.clone()))?;
        bus.request_name("org.freedesktop.GeoClue2")?;
        services.push(bus);
    }
    let buses = start(&mut worlds)?;
    let mut seen = vec![settle(&buses)?];
    let deadline = Instant::now();
    while logs.iter().any(|l| !l.lock().unwrap().iter().any(|x| x == "start")) && deadline.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(5));
    }
    // A little to the side, far away, to a place without sunset, and back.
    for (i, (latitude, longitude)) in [(52.6, 13.5), (52.9, 13.5), (48.1, 11.6), (-33.9, 151.2), (89., 0.), (52.5, 13.4)].into_iter().enumerate() {
        for bus in &services {
            let path = format!("/place/{i}");
            bus.object_server().at(&*path, GeoPlace(latitude, longitude))?;
            bus.emit_signal(None::<&str>, "/client", "org.freedesktop.GeoClue2.Client", "LocationUpdated", &(ObjectPath::try_from("/")?, ObjectPath::try_from(&*path)?))?;
        }
        thread::sleep(Duration::from_millis(100));
        seen.push(settle(&buses)?);
        let files = worlds.each_ref().map(|w| w.read("state/knighttimestaterc").unwrap_or_default());
        println!("{latitude} {longitude}: {files:?}");
        seen.push(files);
    }
    println!("{logs:?}");
    for [a, b] in &seen {
        assert_eq!(a, b);
    }
    ensure!(seen.windows(2).any(|w| w[0] != w[1]), "nothing happened");
    assert_eq!(logs[0].lock().unwrap().first(), logs[1].lock().unwrap().first());
    Ok(())
}
