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

#[path = "compare/happen.rs"]
mod happen;
#[path = "../src/letters.rs"]
mod letters;
#[path = "../src/store.rs"]
#[allow(dead_code, reason = "only a part of it is needed here")]
mod store;
#[path = "../src/thai.rs"]
mod thai;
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

/// What is different: KDE's, and then ours
fn differences(all: &[Dump; 2]) -> Vec<String> {
    let show = |d: &Dump, key| d.get(key).map(|v| v.iter().map(|v| v.escape_ascii().to_string()).collect::<Vec<_>>());
    let keys: BTreeSet<_> = all[0].keys().chain(all[1].keys()).filter(|k| all[0].get(*k) != all[1].get(*k)).collect();
    keys.into_iter().map(|k| format!("{} {}: {:?} and {:?}", k.0, k.1.escape_ascii(), show(&all[0], k), show(&all[1], k))).collect()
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
fn place(name: &str) -> Result<PathBuf> {
    let place = PathBuf::from(format!("/run/place-{name}"));
    _ = fs::remove_dir_all(&place);
    fs::create_dir_all(place.join("home"))?;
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
                    fs::write(&file, "some text\n")?;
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
