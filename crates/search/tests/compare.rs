// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our index next to that of KDE's baloo_file. Both watch the same folder and write down what they know about it, and it
//! has to be the same in each of the tables. Only for tests/services/compare.sh, which sets everything up.
use anyhow::{Context, Result, ensure};
use happen::happen;
use saphirre_kde::testing::{Random, World, interface};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use store::{Store, TABLES};
use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{OwnedValue, Value};

#[path = "compare/cells.rs"]
mod cells;
#[path = "../src/codec.rs"]
mod codec;
#[path = "compare/contents.rs"]
mod contents;
#[path = "../src/disk.rs"]
#[allow(dead_code, reason = "only a part of it is needed here")]
mod disk;
#[path = "compare/extractor.rs"]
mod extractor;
#[path = "../src/filters.rs"]
mod filters;
#[path = "../src/folders.rs"]
#[allow(dead_code, reason = "only a part of it is needed here")]
mod folders;
#[path = "compare/happen.rs"]
mod happen;
#[path = "../src/index.rs"]
#[allow(dead_code, reason = "only a part of it is needed here")]
mod index;
#[path = "../src/letters.rs"]
mod letters;
#[path = "../src/store.rs"]
#[allow(dead_code, reason = "only a part of it is needed here")]
mod store;
#[path = "../src/thai.rs"]
mod thai;
#[path = "compare/tools.rs"]
mod tools;
#[path = "compare/control.rs"]
mod control;
#[path = "../src/words.rs"]
mod words;

const PROGRAMS: [&str; 2] = ["/usr/lib/kf6/baloo_file", "/work/target/release/saphirre-search"];
const NAME: &str = "org.kde.baloo";
const SCHEDULER: [&str; 3] = [NAME, "/scheduler", "org.kde.baloo.scheduler"];
const INDEXER: [&str; 3] = [NAME, "/fileindexer", "org.kde.baloo.fileindexer"];
const MAIN: [&str; 3] = [NAME, "/", "org.kde.baloo.main"];
const IDLE: i32 = 0;

fn call(bus: &Connection, [name, path, interface]: [&str; 3], method: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> zbus::Result<zbus::Message> { bus.call_method(Some(name), path, Some(interface), method, body) }

fn property(bus: &Connection, [name, path, interface]: [&str; 3], what: &str) -> Result<OwnedValue> { Ok(call(bus, [name, path, "org.freedesktop.DBus.Properties"], "Get", &(interface, what))?.body().deserialize()?) }

fn state(bus: &Connection) -> Result<i32> { Ok(property(bus, SCHEDULER, "state")?.try_into()?) }

type Dump = BTreeMap<(&'static str, Vec<u8>), Vec<Vec<u8>>>;

/// Everything in an index
fn dump(folder: &Path) -> Result<Dump> {
    let (store, mut all) = (Store::open(folder)?, Dump::new());
    let look = store.look()?;
    for (table, name, ..) in TABLES {
        look.each(table, |key, value| {
            all.entry((name.to_str().unwrap_or_default(), key.to_vec())).or_default().push(value.to_vec());
            true
        })?;
    }
    Ok(all)
}

/// KDE's takes about every fifth short text for UTF-16, and then finds Chinese in it. Ours doesn't (`wrong_guesses`).
/// With a whole sentence, both are right.
const END: &str = ". And this is all that somebody has written into the file.";

/// What is different: KDE's, and then ours
fn differences(all: &[Dump; 2]) -> Vec<String> { different([&all[0], &all[1]]) }

fn different(all: [&Dump; 2]) -> Vec<String> {
    let show = |d: &Dump, key| d.get(key).map(|v| v.iter().map(|v| v.escape_ascii().to_string()).collect::<Vec<_>>());
    let keys: BTreeSet<_> = all[0].keys().chain(all[1].keys()).filter(|k| all[0].get(*k) != all[1].get(*k)).collect();
    keys.into_iter().map(|k| format!("{} {}: {:?} and {:?}", k.0, k.1.escape_ascii(), show(all[0], k), show(all[1], k))).collect()
}

/// Takes out when the folder of this name has changed.
fn forget_time(all: &mut Dump, name: &[u8]) {
    // In front of the name is the number of the folder that it's in.
    let id = all.iter().find(|((table, _), values)| *table == "idfilename" && values[0].get(8..) == Some(name)).map(|((_, id), _)| id.clone());
    let Some(id) = id else { return };
    all.remove(&("documenttimedb", id.clone()));
    all.retain(|(table, _), values| {
        values.retain(|v| *table != "mtimedb" || *v != id);
        !values.is_empty()
    });
}

/// One of the two, with a folder that both look at
struct Side {
    world: World,
    bus: Option<Connection>,
    data: PathBuf,
}

impl Side {
    fn new(home: &Path, settings: &str) -> Result<Self> {
        let mut world = World::new("Europe/Berlin")?;
        let data = world.folder.join("data");
        world.variables = vec![("HOME".into(), home.to_string_lossy().into()), ("XDG_DATA_HOME".into(), data.to_string_lossy().into())];
        if !settings.is_empty() {
            world.write("config/baloofilerc", settings)?;
        }
        Ok(Self { world, bus: None, data })
    }

    fn start(&mut self, which: usize) -> Result<()> {
        self.bus = Some(self.world.start(PROGRAMS[which], NAME)?);
        Ok(())
    }

    fn bus(&self) -> &Connection { self.bus.as_ref().expect("started") }

    /// Until it has had nothing to do for this long
    fn rest(&mut self, quiet: Duration) -> Result<()> {
        let (start, mut since) = (Instant::now(), None);
        loop {
            ensure!(self.world.running(), "it's gone: {}", self.world.end());
            ensure!(start.elapsed() < Duration::from_secs(120), "still busy with {}: {}", state(self.bus())?, self.world.read("log").unwrap_or_default());
            if state(self.bus())? == IDLE {
                if since.get_or_insert_with(Instant::now).elapsed() > quiet {
                    return Ok(());
                }
            } else {
                since = None;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn dump(&self) -> Result<Dump> { dump(&self.data.join("baloo")) }

    fn stop(&mut self) -> Result<()> {
        ensure!(self.world.quit()?, "doesn't end");
        self.bus = None;
        Ok(())
    }
}

fn both<T: Send>(sides: &mut [Side; 2], work: impl Fn(usize, &mut Side) -> Result<T> + Sync) -> Result<[T; 2]> {
    let [kde, ours] = sides;
    let (a, b) = thread::scope(|scope| {
        let other = scope.spawn(|| work(0, kde));
        (work(1, ours), other.join().expect("thread"))
    });
    Ok([b.context("KDE's")?, a.context("ours")?])
}

/// A folder of a user. Not in /tmp, which nobody searches.
/// A folder for one test. All tests run at the same time, so two with the same name would take each other's files away.
fn place(name: &str) -> Result<PathBuf> {
    let place = PathBuf::from(format!("/run/place-{name}"));
    fs::create_dir(&place).with_context(|| format!("{} is for one test only", place.display()))?;
    fs::create_dir(place.join("home"))?;
    Ok(place)
}

/// Asks KDE's library for the words in texts.
fn kde_words(texts: &[String]) -> Result<Vec<Vec<Vec<u8>>>> {
    const SOURCE: &str = r#"
#include <QByteArrayList>
#include <QDataStream>
#include <QFile>
namespace Baloo { class TermGenerator { public: static QByteArrayList termList(const QString &text); }; }
int main() {
    QFile in, out;
    if (!in.open(stdin, QIODevice::ReadOnly) || !out.open(stdout, QIODevice::WriteOnly)) return 1;
    QDataStream from(in.readAll()), to(&out);
    while (!from.atEnd()) { QByteArray text; from >> text; to << Baloo::TermGenerator::termList(QString::fromUtf8(text)); }
}
"#;
    fs::write("/tmp/words.cpp", SOURCE)?;
    let flags = String::from_utf8(Command::new("pkg-config").args(["--cflags", "Qt6Core"]).output()?.stdout)?;
    let built = Command::new("g++").args(["-O1", "-fPIC", "-o", "/tmp/words", "/tmp/words.cpp"]).args(flags.split_whitespace()).args(["-l:libKF6BalooEngine.so.6", "-lQt6Core"]).status()?;
    ensure!(built.success(), "g++");
    let mut child = Command::new("/tmp/words").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let mut input = child.stdin.take().context("input")?;
    let bytes: Vec<u8> = texts.iter().flat_map(|t| [&(t.len() as u32).to_be_bytes()[..], t.as_bytes()].concat()).collect();
    let writer = thread::spawn(move || input.write_all(&bytes));
    let mut all = Vec::new();
    child.stdout.take().context("output")?.read_to_end(&mut all)?;
    writer.join().expect("thread")?;
    ensure!(child.wait()?.success(), "words");
    let mut rest = &all[..];
    let number = |rest: &mut &[u8]| {
        let (size, after) = rest.split_first_chunk::<4>().expect("number");
        *rest = after;
        u32::from_be_bytes(*size)
    };
    Ok(texts.iter().map(|_| {
        (0..number(&mut rest)).map(|_| {
            let size = number(&mut rest) as usize;
            let (word, after) = rest.split_at(size);
            rest = after;
            word.to_vec()
        }).collect()
    }).collect())
}

fn compare_words(texts: &[String]) -> Result<()> {
    let kde = kde_words(texts)?;
    let mut wrong = 0;
    let (mut count, mut most) = (0, 0);
    for (text, kde) in texts.iter().zip(&kde) {
        let ours = words::words(text);
        (count, most) = (count + kde.len(), most.max(kde.len()));
        if ours != *kde {
            wrong += 1;
            if wrong < 20 {
                let show = |w: &[Vec<u8>]| w.iter().map(|w| String::from_utf8_lossy(w).into_owned()).collect::<Vec<_>>();
                eprintln!("{text:?} ({}): {:?} and {:?}", text.escape_unicode(), show(kde), show(&ours));
            }
        }
    }
    eprintln!("{} texts, {count} words, up to {most} in one, {wrong} differ", texts.len());
    ensure!(wrong == 0, "{wrong} differ");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_words() -> Result<()> {
    let letters: Vec<char> = (1..=0x10_ffff).filter_map(char::from_u32).filter(|c| !matches!(*c as u32, 0x30000.. if !(*c as u32).is_multiple_of(97)))
        // These are new in Unicode 17, and Qt doesn't know yet what they stand for.
        .filter(|c| !matches!(*c as u32, 0x209d..=0x209f | 0x107bb..=0x107bf | 0x1b123..=0x1b12f | 0x1d6a6 | 0x1d6a7 | 0x1df80..=0x1dfff)).collect();
    // Each letter between others
    let mut texts: Vec<String> = letters.chunks(1).map(|c| format!("a{0}b 1{0}2 {0} {0}{0}c", c[0])).collect();
    let mut random = Random(7);
    let scripts: Vec<Vec<char>> = [0x20..0x7f, 0xa0..0x250, 0x300..0x370, 0x370..0x530, 0x590..0x700, 0x900..0xe00, 0xe00..0xe80, 0x1100..0x1200, 0x11080..0x11150, 0x2000..0x2070, 0x3000..0x3100, 0x4e00..0x4f00, 0xac00..0xad00, 0xfb00..0xfb50, 0xff00..0xfff0, 0x1f1e6..0x1f200, 0x1f600..0x1f650]
        .into_iter().map(|r: std::ops::Range<u32>| r.filter_map(char::from_u32).collect()).collect();
    let often: Vec<char> = "  .,'_-:\u{200d}\u{ad}\u{301}aA1\n".chars().collect();
    for _ in 0..200_000 {
        let (first, second) = (random.one(&scripts), random.one(&scripts));
        let size = random.below(60);
        texts.push((0..size).map(|_| match random.below(5) {
            0 => random.one(&often),
            1 => random.one(&second),
            2 if size.is_multiple_of(7) => random.one(&letters),
            _ => random.one(&first),
        }).collect());
    }
    compare_words(&texts)
}

/// Whatever people do, after a while both have the same in their index.
#[test]
#[ignore = "needs KDE's program"]
fn same_index() -> Result<()> {
    let seeds: Vec<u64> = std::env::var("SEED").ok().and_then(|s| Some(vec![s.parse().ok()?])).unwrap_or_else(|| (1..=6).collect());
    let failed = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for seed in seeds {
            let failed = &failed;
            scope.spawn(move || if let Err(e) = one_index(seed) { failed.lock().expect("list").push(format!("seed {seed}: {e:#}")) });
        }
    });
    let failed = failed.into_inner()?;
    ensure!(failed.is_empty(), "{}", failed.join("\n"));
    Ok(())
}

fn one_index(seed: u64) -> Result<()> {
    let place = place(&format!("index-{seed}"))?;
    let home = place.join("home");
    fs::create_dir_all(home.join("without"))?;
    let settings = format!("[General]\nexclude folders={}/without\nonly basic indexing={}\n", home.display(), seed.is_multiple_of(3));
    let mut random = Random(seed);
    for _ in 0..60 {
        happen(&place, &mut random);
    }
    let mut sides = [Side::new(&home, &settings)?, Side::new(&home, &settings)?];
    both(&mut sides, |which, side| {
        side.start(which)?;
        side.rest(Duration::from_millis(500))
    })?;
    let mut problems = Vec::new();
    let mut was_new = false;
    let mut check = |sides: &mut [Side; 2], what: &str| -> Result<()> {
        let compare = |sides: &mut [Side; 2], is_new: bool| -> Result<_> {
            let start = Instant::now();
            loop {
                let mut dumps = both(sides, |_, side| side.dump())?;
                if is_new {
                    // Both look at the time of the top folder only when they start.
                    for dump in &mut dumps {
                        forget_time(dump, b"home");
                    }
                }
                let all = differences(&dumps);
                if all.is_empty() || start.elapsed() > Duration::from_secs(15) {
                    return Ok((dumps[0].len(), all));
                }
                thread::sleep(Duration::from_secs(1));
            }
        };
        let (mut count, mut all) = compare(sides, was_new)?;
        let missed = all.len();
        if missed > 0 {
            // KDE's misses some of what happens, until it starts the next time and looks at everything.
            sides[0].stop()?;
            sides[0].start(0)?;
            thread::sleep(Duration::from_secs(6));
            sides[0].rest(Duration::from_millis(500))?;
            was_new = true;
            (count, all) = compare(sides, true)?;
        }
        eprintln!("seed {seed}, {what}: {count} entries, {} differ, {missed} did before KDE's has started again", all.len());
        if !all.is_empty() {
            problems.push(format!("{what}: {} differ\n{}", all.len(), all.iter().take(12).cloned().collect::<Vec<_>>().join("\n")));
        }
        Ok(())
    };
    check(&mut sides, "at first")?;
    for round in 0..4 {
        let log: Vec<String> = (0..random.below(12)).map(|_| {
            thread::sleep(Duration::from_millis(random.below(60)));
            happen(&place, &mut random)
        }).collect();
        // Whoever has written into a file several times has to wait.
        both(&mut sides, |_, side| {
            thread::sleep(Duration::from_secs(12));
            side.rest(Duration::from_millis(500))
        })?;
        check(&mut sides, &format!("round {round}, after\n  {}\n", log.join("\n  ")))?;
    }
    both(&mut sides, |which, side| {
        side.stop()?;
        side.start(which)?;
        thread::sleep(Duration::from_secs(6));
        side.rest(Duration::from_millis(500))
    })?;
    check(&mut sides, "after a new start")?;
    ensure!(problems.is_empty(), "{}", problems.join("\n"));
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_objects() -> Result<()> {
    let place = place("objects")?;
    let mut sides = [Side::new(&place.join("home"), "")?, Side::new(&place.join("home"), "")?];
    let all = both(&mut sides, |which, side| {
        side.start(which)?;
        let all = [MAIN, SCHEDULER, INDEXER].iter().map(|o| interface(side.bus(), o[0], o[1])).collect::<Result<Vec<_>>>()?;
        // Of KDE's frameworks, and nobody needs them here.
        Ok(all.into_iter().map(|o| o.into_iter().filter(|l| !["node MainApplication", "node org"].contains(&&**l)).collect::<Vec<_>>()).collect::<Vec<_>>())
    })?;
    assert_eq!(all[0], all[1]);
    let configs = both(&mut sides, |_, side| Ok(side.world.read("config/baloofilerc")))?;
    assert_eq!(configs[0], configs[1]);
    Ok(())
}

/// What everybody hears while something happens
fn listen(bus: &Connection, home: &Path) -> Result<Arc<Mutex<Vec<String>>>> {
    let all = Arc::new(Mutex::new(Vec::new()));
    let (heard, home) = (all.clone(), home.to_string_lossy().into_owned());
    let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).build();
    let messages = MessageIterator::for_match_rule(rule, bus, Some(10_000))?;
    thread::spawn(move || {
        for message in messages.flatten() {
            let (header, body) = (message.header(), message.body());
            let path = header.path().map(ToString::to_string).unwrap_or_default();
            if !["/scheduler", "/fileindexer", "/files"].contains(&&*path) {
                continue;
            }
            let member = header.member().map(ToString::to_string).unwrap_or_default();
            // How long it takes is different each time.
            let text = if member == "committedBatch" { body.deserialize::<(u32, u32)>().map(|(_, count)| count.to_string()).unwrap_or_default() } else { body.deserialize::<zbus::zvariant::Structure>().map(|s| format!("{:?}", s.fields().iter().map(Value::to_string).collect::<Vec<_>>())).unwrap_or_default() };
            heard.lock().expect("list").push(format!("{path} {member} {}", text.replace(&home, "~")));
        }
    });
    Ok(all)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_signals() -> Result<()> {
    let place = place("signals")?;
    let home = place.join("home");
    fs::create_dir_all(home.join("folder"))?;
    fs::write(home.join("folder/first.txt"), "one two")?;
    let mut sides = [Side::new(&home, "")?, Side::new(&home, "")?];
    let start = Instant::now();
    let heard = both(&mut sides, |which, side| {
        // Nothing gets lost, not even what comes at the start.
        let bus = side.world.session.connect()?;
        let heard = listen(&bus, &home)?;
        side.start(which)?;
        call(side.bus(), INDEXER, "registerMonitor", &())?;
        side.rest(Duration::from_millis(500))?;
        Ok((heard, bus))
    })?;
    let mut wrong = Vec::new();
    let mut step = |sides: &mut [Side; 2], what: &str, work: &(dyn Fn(&Connection) -> Result<()> + Sync), files: &dyn Fn() -> Result<()>| -> Result<()> {
        both(sides, |_, side| work(side.bus()))?;
        files()?;
        thread::sleep(Duration::from_millis(1500));
        both(sides, |_, side| if state(side.bus())? == 1 { Ok(()) } else { side.rest(Duration::from_millis(500)) })?;
        let [kde, ours] = [0, 1].map(|i| std::mem::take(&mut *heard[i].0.lock().expect("list")));
        eprintln!("{:>5} ms {what}: {kde:?}", start.elapsed().as_millis());
        if kde != ours {
            wrong.push(format!("{what}: {kde:?} and\nours: {ours:?}"));
        }
        Ok(())
    };
    let nothing = |_: &Connection| Ok(());
    let write = |name: &'static str, text: &'static str| { let file = home.join(name); move || Ok(fs::write(&file, text)?) };
    step(&mut sides, "start", &nothing, &|| Ok(()))?;
    step(&mut sides, "a new file", &nothing, &write("second.txt", "three"))?;
    step(&mut sides, "an empty file", &nothing, &write("empty", ""))?;
    step(&mut sides, "a file that nobody can read", &nothing, &write("broken.pdf", "this isn't one"))?;
    step(&mut sides, "suspend", &|bus| Ok(call(bus, SCHEDULER, "suspend", &()).map(drop)?), &write("third.txt", "four"))?;
    step(&mut sides, "resume", &|bus| Ok(call(bus, SCHEDULER, "resume", &()).map(drop)?), &|| Ok(()))?;
    step(&mut sides, "check", &|bus| Ok(call(bus, SCHEDULER, "checkUnindexedFiles", &()).map(drop)?), &|| Ok(()))?;
    step(&mut sides, "clean", &|bus| Ok(call(bus, SCHEDULER, "checkStaleIndexEntries", &()).map(drop)?), &|| Ok(()))?;
    step(&mut sides, "settings", &|bus| Ok(call(bus, MAIN, "updateConfig", &()).map(drop)?), &|| Ok(()))?;
    step(&mut sides, "gone", &nothing, &|| Ok(fs::remove_file(home.join("second.txt"))?))?;
    step(&mut sides, "nobody listens", &|bus| Ok(call(bus, INDEXER, "unregisterMonitor", &()).map(drop)?), &write("fourth.txt", "five"))?;
    let answers = both(&mut sides, |_, side| Ok((call(side.bus(), SCHEDULER, "getBatchSize", &())?.body().deserialize::<u32>()?, call(side.bus(), SCHEDULER, "getRemainingTime", &())?.body().deserialize::<u32>()?, property(side.bus(), INDEXER, "currentFile")?, property(side.bus(), INDEXER, "indexFast")?)))?;
    assert_eq!(answers[0], answers[1]);
    // The end that System Settings asks for
    both(&mut sides, |_, side| {
        call(side.bus(), MAIN, "quit", &())?;
        let start = Instant::now();
        while side.world.running() {
            ensure!(start.elapsed() < Duration::from_secs(5), "doesn't end");
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    })?;
    ensure!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}

/// With these settings, the same files are in the index.
#[test]
#[ignore = "needs KDE's program"]
fn same_settings() -> Result<()> {
    const TREE: [&str; 22] = ["a.txt", ".hidden/x.txt", ".hidden/deep/y.txt", "docs/one.md", "docs/two.o", "docs/old/three.txt", "docs/old/keep/four.txt", "docs/old/keep/not/five.txt", "node_modules/m.js", "src/.git/config", "src/main.c", "src/main.c~", "src/po/de.po", "weird [x]/y?z.txt", "Ünïcode/ß.txt", "lost+found/x", "src/build/CMakeFiles/z.txt", "x.vmdk", "photo.PNG", "a.tar.gz", "empty/.keep", "..odd/x"];
    let settings = [
        "", "[General]\nindex hidden folders=true\n", "[General]\nexclude folders[$e]=$HOME/docs/old,$HOME/src/\nfolders[$e]=$HOME,$HOME/docs/old/keep\n", "[General]\nfolders[$e]=$HOME/docs,$HOME/src/.git\nexclude filters=*.md,ma?n.c\nexclude filters version=9\n",
        "[General]\nexclude filters=*.txt\nexclude filters version=9\nonly basic indexing=true\n", "[General]\nexclude filters=[xy]*,*[z].txt,a.*\nexclude filters version=99\nindex hidden folders=true\n", "[General]\nfolders[$e]=$HOME/gone,$HOME/docs/\nexclude folders[$e]=$HOME,$HOME/docs/old,$HOME/docs/old/keep/not\n",
        "[General]\nexclude mimetypes=text/plain,image/png\nfolders=\n", "[General]\nfolders[$e]=$HOME/docs/old/,$HOME/src//po/../po\nexclude filters=\nexclude filters version=9\n", "[General]\nexclude filters=docs/old,*/keep,D*\nexclude filters version=9\nfolders[$e]=$HOME\n",
    ];
    let failed = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for (number, settings) in settings.iter().enumerate() {
            let failed = &failed;
            let test = move || -> Result<usize> {
                let home = place(&format!("settings-{number}"))?.join("home");
                for file in TREE {
                    let file = home.join(file);
                    fs::create_dir_all(file.parent().context("folder")?)?;
                    fs::write(&file, format!("some text{END}\n"))?;
                }
                let mut sides = [Side::new(&home, settings)?, Side::new(&home, settings)?];
                both(&mut sides, |which, side| {
                    side.start(which)?;
                    thread::sleep(Duration::from_secs(5));
                    side.rest(Duration::from_millis(1000))
                })?;
                let dumps = both(&mut sides, |_, side| side.dump())?;
                let all = differences(&dumps);
                let names = dumps.each_ref().map(|d| d.iter().filter(|(k, _)| k.0 == "idfilename").map(|(_, v)| v[0][8..].escape_ascii().to_string()).collect::<Vec<_>>());
                ensure!(all.is_empty(), "{settings:?}: {} differ\n{}\n{names:?}", all.len(), all.iter().take(15).cloned().collect::<Vec<_>>().join("\n"));
                Ok(names[0].len())
            };
            scope.spawn(move || match test() {
                Ok(names) => eprintln!("{settings:?}: {names} files"),
                Err(e) => failed.lock().expect("list").push(format!("{e:#}")),
            });
        }
    });
    let failed = failed.into_inner()?;
    ensure!(failed.is_empty(), "{}", failed.join("\n"));
    Ok(())
}

/// Many files, as in a real folder
#[test]
#[ignore = "needs KDE's program"]
fn same_cost() -> Result<()> {
    let home = place("cost")?.join("home");
    let mut random = Random(5);
    for folder in 0..200 {
        let folder = home.join(format!("folder {}/{folder}", folder % 13));
        fs::create_dir_all(&folder)?;
        for file in 0..50 {
            let text: String = (0..random.below(300)).map(|_| format!("word{} ", random.below(20_000))).collect();
            fs::write(folder.join(format!("file {file}.{}", random.one(&["txt", "md", "jpg", "c", "html"]))), text)?;
        }
    }
    let settings = "[General]\nonly basic indexing=true\n";
    let mut sides = [Side::new(&home, settings)?, Side::new(&home, settings)?];
    // One after the other, so that they don't slow each other down.
    for (which, side) in sides.iter_mut().enumerate() {
        side.start(which)?;
        thread::sleep(Duration::from_secs(5));
        side.rest(Duration::from_millis(500))?;
        let first = side.world.cost()?;
        let size = fs::metadata(side.data.join("baloo/index"))?.len() / 1024;
        side.stop()?;
        side.start(which)?;
        thread::sleep(Duration::from_secs(5));
        side.rest(Duration::from_millis(500))?;
        eprintln!("{}: (private kB, all kB, ms) {first:?} for 10000 new files with {size} kB on the disk, {:?} for the next start", PROGRAMS[which], side.world.cost()?);
    }
    let all = differences(&both(&mut sides, |_, side| side.dump())?);
    ensure!(all.is_empty(), "{} differ\n{}", all.len(), all.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
    Ok(())
}

const LAUNCHER: [&str; 3] = ["org.kde.runners.baloo", "/runner", "org.kde.krunner1"];

/// A song with a title and an artist, as far as anybody looks at it
fn song(title: &str, artist: &str) -> Vec<u8> {
    let frame = |name: &str, text: &str| [name.as_bytes(), &(text.len() as u32 + 1).to_be_bytes(), &[0, 0, 0], text.as_bytes()].concat();
    let tags = [frame("TIT2", title), frame("TPE1", artist)].concat();
    let sound = [&[0xff, 0xfb, 0x90, 0x00][..], &[0; 413]].concat().repeat(20);
    [b"ID3\x03\0\0\0\0", &[(tags.len() >> 7) as u8, (tags.len() & 0x7f) as u8][..], &tags, &sound].concat()
}

fn picture(width: u32, height: u32) -> Vec<u8> {
    let head = [&width.to_be_bytes()[..], &height.to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
    [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", &head[..], &[0; 4]].concat()
}

/// Files whose names, texts, tags and descriptions have words in common. No two of them are from the same second.
fn library(home: &Path, random: &mut Random) -> Result<()> {
    let words = ["cat", "Cats", "dog", "holiday", "Größe", "one", "two", "three", "old", "café", "2024", "report", "x"];
    let endings = ["txt", "txt", "md", "mp3", "png", "html", "tar.gz", "odt", "jpg", "conf", "mp4", "ods", "odp"];
    let text = |random: &mut Random, most: u64| (0..=random.below(most)).map(|_| random.one(&words)).collect::<Vec<_>>().join(random.one(&[" ", " ", "-", "_"]));
    let mut folders = vec![home.to_path_buf()];
    let mut all = Vec::new();
    for _ in 0..260 {
        let place = random.one(&folders);
        if folders.len() < 25 && random.below(8) == 0 {
            let folder = place.join(text(random, 2));
            fs::create_dir_all(&folder)?;
            folders.push(folder.clone());
            all.push(folder);
            continue;
        }
        let ending = random.one(&endings);
        let file = place.join(format!("{}.{ending}", text(random, 3)));
        fs::write(&file, match ending {
            "mp3" => song(&text(random, 3), &text(random, 2)),
            "png" => picture(random.below(3000) as u32 + 1, random.below(3000) as u32 + 1),
            _ => (text(random, 12) + END).into_bytes(),
        })?;
        let mut mark = |name: &str, value: String| if random.below(3) == 0 { rustix::fs::setxattr(&file, name, value.as_bytes(), rustix::fs::XattrFlags::empty()) } else { Ok(()) };
        mark("user.xdg.tags", (*["pets", "pets,old things", "Work"].get(all.len() % 3).context("tag")?).into())?;
        mark("user.xdg.comment", "a nice cat".into())?;
        mark("user.baloo.rating", (all.len() % 11).to_string())?;
        all.push(file);
    }
    all.sort();
    all.dedup();
    let start = std::time::UNIX_EPOCH + Duration::from_secs(1_790_000_000);
    let mut order: Vec<u64> = (0..all.len() as u64).collect();
    order.sort_by_key(|n| n * 7919 % 263);
    for (file, n) in all.iter().zip(order) {
        fs::File::open(file)?.set_modified(start + Duration::from_secs(n * 40_000))?;
    }
    Ok(())
}

fn question(random: &mut Random, home: &str) -> String {
    let words = ["cat", "ca", "CATS", "dog", "hol", "größe", "gro", "one", "two three", "one two", "\"one two\"", "\"two\"", "old", "cafe", "café", "2024", "rep", "x", "xx", "nothing", "one-two", "a.b", "*", "%", "AND", "OR", "(", ")", "\"", "\"\"", ".txt", "cat.txt", "txt"];
    let names = ["type", "kind", "Type", "filename", "content", "mimetype", "modified", "mtime", "tag", "tags", "rating", "usercomment", "artist", "Title", "width", "height", "linecount", "wordcount", "metadata", "includefolder", "duration", "creationdate", "samplerate", "unknown", "http"];
    let values = ["Audio", "image", "Text", "folder", "archive", "document", "cat", "ca", "\"old things\"", "pets", "PETS", "work", "4", "5", "0", "10", "-3", "44100", "1500", "text/plain", "audio", "plain", "image/png", "nice", "\"nice cat\"", "2026-11-05", "2027-02-01T12:00", "2026-13-05", "2027-01-15T08:00:00Z", "2027-01-15 08:00:00+02:00", "2026", "//kde.org", "HOME", "HOME/cat", "\"\"", "1.5", "two"];
    let mut text = String::new();
    for i in 0..=random.below(3) {
        if i > 0 {
            text += random.one(&[" ", " ", " ", " AND ", " OR ", " (", ") ", ""]);
        }
        text += &match random.below(5) {
            0..=2 => random.one(&words).to_owned(),
            _ => format!("{}{}{}", random.one(&names), random.one(&[":", ":", "=", "<", ">", "<=", ">=", " : ", "::"]), random.one(&values).replace("HOME", home)),
        };
    }
    text
}

/// One of the two, and how it's asked
fn answer(bus: &Connection, question: &str) -> Result<Vec<String>> {
    match call(bus, LAUNCHER, "Match", &question) {
        Ok(reply) => {
            let all = reply.body().deserialize::<Vec<(String, String, String, i32, f64, BTreeMap<String, OwnedValue>)>>()?;
            Ok(all.into_iter().map(|m| format!("{m:?}")).collect())
        }
        Err(zbus::Error::MethodError(name, ..)) => Ok(vec![name.to_string()]),
        Err(e) => Err(e.into()),
    }
}

/// In place of a file manager
struct Shows(Arc<Mutex<Vec<String>>>);

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl Shows {
    fn show_items(&self, files: Vec<String>, token: &str) { self.0.lock().expect("list").push(format!("{files:?} {token}")) }
}

/// The launcher finds the same files.
#[test]
#[ignore = "needs KDE's program"]
fn same_finds() -> Result<()> {
    const OURS: &str = "/tmp/launcher";
    fs::write(OURS, format!("#!/bin/sh\nexec {} launcher\n", PROGRAMS[1]))?;
    fs::set_permissions(OURS, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    let home = place("finds")?.join("home");
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut random = Random(seed);
    library(&home, &mut random)?;
    let mut index = Side::new(&home, "")?;
    index.start(0)?;
    thread::sleep(Duration::from_secs(5));
    index.rest(Duration::from_secs(1))?;
    let programs = index.data.join("applications");
    fs::create_dir_all(&programs)?;
    fs::write(programs.join("reader.desktop"), "[Desktop Entry]\nType=Application\nName=Reader\nExec=/tmp/reader %f\nMimeType=text/plain;\n")?;
    fs::write(programs.join("mimeapps.list"), "[Default Applications]\ntext/plain=reader.desktop;\n")?;
    fs::write("/tmp/reader", "#!/bin/sh\necho \"$XDG_ACTIVATION_TOKEN $1\" > $XDG_CONFIG_HOME/new; mv $XDG_CONFIG_HOME/new $XDG_CONFIG_HOME/opened\n")?;
    fs::set_permissions("/tmp/reader", std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    // Both only read it.
    let mut sides = [Side::new(&home, "")?, Side::new(&home, "")?];
    let run = |which: usize| ["/usr/lib/baloorunner", OURS][which];
    both(&mut sides, |which, side| {
        side.world.variables = [&index.world.variables[..], &[("QT_QPA_PLATFORM".into(), "offscreen".into())]].concat();
        side.bus = Some(side.world.start(run(which), LAUNCHER[0])?);
        Ok(())
    })?;

    let objects = both(&mut sides, |_, side| Ok((interface(side.bus(), LAUNCHER[0], LAUNCHER[1])?, call(side.bus(), LAUNCHER, "Actions", &())?.body().deserialize::<Vec<(String, String, String)>>()?, call(side.bus(), LAUNCHER, "Config", &())?.body().deserialize::<BTreeMap<String, OwnedValue>>()?)))?;
    ensure!(objects[0] == objects[1], "{objects:#?}");

    // The launcher asks from two letters on.
    let fixed = [" ", "c", "cat", "Größe", "type:audio", "=1+1", "rating>=5", "rating=5", "modified>2026-11-05", "tag=pets", "tag:pets OR artist:dog", "cat (dog OR one) two", "a:b:c", "::", "filename:cat.txt"];
    let mut questions: Vec<String> = fixed.map(Into::into).to_vec();
    let mut folders = vec![home.clone()];
    while let Some(folder) = folders.pop() {
        questions.extend(["", " type:folder", " cat"].map(|more| format!("includefolder:\"{}\"{more}", folder.display())));
        folders.extend(fs::read_dir(&folder)?.flatten().map(|f| f.path()).filter(|p| p.is_dir()));
    }
    questions.extend((0..3000).map(|_| question(&mut random, &home.to_string_lossy())));
    // With two open brackets, KDE's takes the OR in the inner one for the outer one, too.
    questions.retain(|q| q.matches('(').count() < q.matches(')').count() + 2);
    let (mut wrong, mut found, mut some) = (Vec::new(), 0, 0);
    let mut times = [Vec::new(), Vec::new()];
    for text in &questions {
        let answers = both(&mut sides, |_, side| {
            let start = Instant::now();
            Ok((answer(side.bus(), text)?, start.elapsed()))
        })?;
        found += answers[0].0.len();
        some += usize::from(!answers[0].0.is_empty());
        for (all, answer) in times.iter_mut().zip(&answers) {
            all.push(answer.1);
        }
        let [(kde, _), (ours, _)] = answers;
        if kde != ours {
            wrong.push(format!("{text:?}: {} and {}\n  only KDE's: {:?}\n  only ours: {:?}", kde.len(), ours.len(), kde.iter().find(|m| !ours.contains(m)), ours.iter().find(|m| !kde.contains(m))));
        }
    }
    let speed = times.map(|mut t| { t.sort(); (t[t.len() / 2], t[t.len() * 99 / 100]) });
    eprintln!("{} questions, {some} with an answer, {found} files, {} differ; half of them and nearly all took {speed:?}", questions.len(), wrong.len());
    for (side, name) in sides.iter().zip(["KDE's", "ours"]) {
        eprintln!("{name}: (private kB, all kB, ms) {:?}", side.world.cost()?);
    }
    ensure!(wrong.is_empty(), "{}", wrong[..wrong.len().min(25)].join("\n"));

    // Opens a file, and shows the folder that it's in.
    let file = home.join("open me ü%.txt");
    fs::write(&file, "text")?;
    let done = both(&mut sides, |which, side| {
        let shown = Arc::new(Mutex::new(Vec::new()));
        let _manager = zbus::blocking::connection::Builder::address(&*side.world.session.address)?.name("org.freedesktop.FileManager1")?.serve_at("/org/freedesktop/FileManager1", Shows(shown.clone()))?.build()?;
        let address = format!("file://{}/open me ü%25.txt", home.display());
        let mut all = Vec::new();
        for (action, token) in [("openParentDir", "token-1"), ("", "token-2")] {
            thread::sleep(Duration::from_millis(300));
            if !side.world.running() {
                // KDE's ends when it has done something, and the bus starts it again.
                ensure!(which == 0, "it's gone");
                side.bus = Some(side.world.start(run(which), LAUNCHER[0])?);
            }
            call(side.bus(), LAUNCHER, "SetActivationToken", &token)?;
            call(side.bus(), LAUNCHER, "Run", &(&*address, action))?;
            let start = Instant::now();
            loop {
                let opened = fs::read_to_string(side.world.folder.join("config/opened")).unwrap_or_default();
                let shown = std::mem::take(&mut *shown.lock().expect("list"));
                if !shown.is_empty() || !opened.is_empty() {
                    all.push((shown, opened));
                    break;
                }
                ensure!(start.elapsed() < Duration::from_mins(1), "{which}: nothing happens after {action:?}: {}", side.world.read("log").unwrap_or_default());
                thread::sleep(Duration::from_millis(20));
            }
        }
        Ok(all)
    })?;
    // KDE's can only pass the token on when it has a screen.
    ensure!(format!("{:?}", done[0]) == format!("{:?}", done[1]).replace("token-1", "").replace("token-2", ""), "{done:?}");
    ensure!(done[1][0].0[0].ends_with("token-1") && done[1][1].1.starts_with("token-2 "), "{done:?}");
    Ok(())
}
