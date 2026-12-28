// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keys for programs in a sandbox. Behind both is KDE's own service for shortcuts, which KWin has in the session. See
//! tests/services/shortcuts.cpp.
use super::questions::{Desk, PROGRAMS, compare, handle, list, no};
use super::*;
use saphirre_kde::key_names::{KeyNames, Steps};
use serde_json::{Value as Json, json};
use std::process::Child;

const SERVICE: [&str; 3] = ["org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel"];
const PART: &str = "GlobalShortcuts";
const CTRL_ALT: i32 = 0x0c00_0000;
/// Letters only for this. Ctrl+Alt+T would start a terminal.
const FROM_SETTINGS: &str = "QRSUVW";

type Wanted = Vec<(&'static str, HashMap<&'static str, Value<'static>>)>;

fn build() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let script = "set -e; mkdir -p /tmp/moc; flags=$(pkg-config --cflags --libs Qt6Gui Qt6DBus)
            headers='-I/usr/include/KGlobalAccelD -I/usr/include/KF6/KGlobalAccel -I/usr/include/KF6/KI18n'
            /usr/lib/qt6/moc $headers $(printf '%s\\n' $flags | grep '^-[ID]') /src/tests/services/shortcuts.cpp -o /tmp/moc/shortcuts.moc
            g++ -std=c++20 -O1 -fPIC -o /tmp/shortcuts /src/tests/services/shortcuts.cpp -I/tmp/moc $headers $flags /usr/lib/libKGlobalAccelD.so.0 -lKF6GlobalAccel -lKF6I18n";
        assert!(Command::new("bash").args(["-c", script]).status().is_ok_and(|s| s.success()), "no service for shortcuts");
    });
}

/// KDE's service, for as long as somebody has this
struct Keys(Child);

impl Keys {
    fn start(world: &World) -> Result<Self> {
        build();
        let bus = world.session.connect()?;
        let names = DBusProxy::new(&bus)?;
        while names.name_has_owner(SERVICE[0].try_into()?)? {
            thread::sleep(Duration::from_millis(5));
        }
        // Several keys of an action are in the order of Qt's hashes, which is another one each time.
        let keys = Self(world.command("/tmp/shortcuts").env("QT_HASH_SEED", "0").env("QT_QPA_PLATFORM", "offscreen").env("LD_PRELOAD", "").stderr(File::create(world.folder.join("keys.log"))?).spawn()?);
        let start = Instant::now();
        while !names.name_has_owner(SERVICE[0].try_into()?)? || bus.call_method(Some(SERVICE[0]), "/test", Some("org.example.Keys"), "names", &(Vec::<i32>::new(),)).is_err() {
            ensure!(start.elapsed() < Duration::from_secs(20), "no service: {:?}", world.read("keys.log"));
            thread::sleep(Duration::from_millis(10));
        }
        Ok(keys)
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Room {
    desk: Desk,
    keys: Mutex<Option<Keys>>,
}

fn wanted(all: &[(&'static str, &'static str, &'static str)]) -> Wanted {
    all.iter().map(|(id, text, trigger)| {
        let options = [("description", *text), ("preferred_trigger", *trigger)].into_iter().filter(|(_, v)| !v.is_empty());
        (*id, options.map(|(k, v)| (k, v.into())).collect())
    }).collect()
}

impl Room {
    /// Each of these programs had something once. KDE's portal never says that somebody presses keys of a new one.
    fn new(which: [&'static str; 2], known: &[&str]) -> Result<Self> {
        let mut keys = None;
        let place = Mutex::new(&mut keys);
        let desk = Desk::new(which, |w| {
            fs::create_dir_all(w.folder.join("home/bin"))?;
            let program = w.folder.join("home/bin/plasma-open-settings");
            fs::write(&program, "#!/bin/sh\necho \"$XDG_ACTIVATION_TOKEN $@\" >> \"$HOME/opened\"\n")?;
            fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
            w.write("home/.local/share/applications/open.desktop", &format!("[Desktop Entry]\nType=Application\nName=Settings\nExec={} %u\nMimeType=x-scheme-handler/systemsettings;\n", program.display()))?;
            w.write("config/mimeapps.list", "[Default Applications]\nx-scheme-handler/systemsettings=open.desktop\n")?;
            let started = Keys::start(w)?;
            let bus = w.session.connect()?;
            for program in known {
                bus.call_method(Some(SERVICE[0]), SERVICE[1], Some(SERVICE[2]), "doRegister", &(&[*program, "old", program, "Something old"][..],))?;
            }
            **place.lock().expect("place") = Some(started);
            Ok(())
        })?;
        Ok(Self { desk, keys: Mutex::new(keys) })
    }

    fn service<B: serde::Serialize + zbus::zvariant::DynamicType>(&self, member: &str, body: &B) -> Result<zbus::Message> { Ok(self.desk.side.bus.call_method(Some(SERVICE[0]), SERVICE[1], Some(SERVICE[2]), member, body)?) }

    /// Whether these keys do anything
    fn press(&self, key: i32) -> Result<bool> {
        let press = |how: i32| -> Result<bool> {
            let answer = self.desk.side.bus.call_method(Some(SERVICE[0]), "/test", Some("org.example.Keys"), "press", &(key, how));
            Ok(answer.with_context(|| format!("key {key:x} {how}: {:?} {}", self.keys.lock().map(|mut k| k.as_mut().map(|k| k.0.try_wait())), self.desk.side.world.read("keys.log").unwrap_or_default()))?.body().deserialize()?)
        };
        let does = press(0)?;
        press(2)?;
        Ok(does)
    }

    /// Somebody changes the keys in the settings.
    fn change(&self, program: &str, id: &str, keys: &[i32]) -> Result<()> {
        let keys: Vec<(Vec<i32>,)> = keys.iter().map(|k| (vec![*k, 0, 0, 0],)).collect();
        self.service("setForeignShortcutKeys", &(&[program, id, "", ""][..], keys)).map(drop)
    }

    fn call<B: serde::Serialize + zbus::zvariant::DynamicType>(&self, member: &str, body: &B) -> String { self.desk.side.call(PATH, &format!("{PORTAL}.{PART}"), member, body) }

    fn create(&self, session: u64, program: &str) -> String { self.call("CreateSession", &(handle(1), path(session), program, HashMap::<&str, Value>::new())) }

    fn list(&self, session: u64) -> String { self.call("ListShortcuts", &(handle(1), path(session))) }

    fn close(&self, session: u64) -> String { self.desk.side.call(&monitor(session), &format!("{PORTAL}.Session"), "Close", &()) }

    /// Without a window
    fn bind(&self, session: u64, all: &[(&'static str, &'static str, &'static str)]) -> String { self.call("BindShortcuts", &(handle(2), path(session), wanted(all), "", HashMap::<&str, Value>::new())) }

    fn ask(&self, session: u64, all: &[(&'static str, &'static str, &'static str)], steps: &Json) -> Result<(Json, String)> {
        self.desk.ask(PART, "BindShortcuts", &(handle(2), path(session), wanted(all), "", HashMap::<&str, Value>::new()), steps)
    }

    /// What the settings show, without the program itself, and the usual keys of the desktop
    fn settings(&self) -> String {
        thread::sleep(Duration::from_millis(900));
        self.desk.side.world.read("config/kglobalshortcutsrc").unwrap_or_default()
    }

    fn restart_service(&self) -> Result<()> {
        // It writes what it knows after a while.
        self.settings();
        let mut keys = self.keys.lock().expect("keys");
        drop(keys.take());
        *keys = Some(Keys::start(&self.desk.side.world)?);
        // Now the portals hear about it.
        thread::sleep(Duration::from_millis(300));
        Ok(())
    }
}

fn path(session: u64) -> OwnedObjectPath { OwnedObjectPath::try_from(monitor(session)).expect("path") }

fn both_rooms<T: Send>(rooms: &[Room; 2], what: impl Fn(&Room) -> Result<T> + Sync) -> Result<[T; 2]> {
    thread::scope(|s| {
        let [a, b] = rooms.each_ref().map(|room| s.spawn({ let what = &what; move || what(room) }));
        let both = [a.join().expect("KDE's").context("KDE's")?, b.join().expect("ours").context("ours")?];
        rooms[1].desk.no_mistakes()?;
        Ok(both)
    })
}

/// The buttons for keys, one for each shortcut, with the question about keys that something has already, and how many of them
/// have a problem
fn keys(window: &Json) -> (Vec<String>, i64) {
    let question = window["question"].as_str().filter(|q| !q.is_empty()).map(|q| format!("question {q}"));
    (list(window, "buttons").into_iter().filter(|b| b.starts_with(' ')).chain(question).collect(), window["warnings"].as_i64().unwrap_or(-1))
}

const TEXTS: [&str; 6] = ["Mute", "Start or stop the recording", "A <b>bold</b> one", "Größe 日本", "Push to talk, for as long as the key is down, although this text doesn't fit into one line of the window that shows it", "Mute"];
/// Meta+L is taken by nothing here, Meta+V by KRunner, and Ctrl+C is the usual one for copying.
const TRIGGERS: [&str; 14] = ["", "CTRL+ALT+a", "CTRL+ALT+b", "CTRL+ALT+a", "LOGO+SHIFT+F5", "F9", "XF86AudioMicMute", "LOGO+v", "CTRL+c", "CTRL+ALT+adiaeresis", "CTRL+ALT+KP_Enter", "ALT+nothing", "CTRL+ALT+Page_Up;later", "LOGO+Page_Down"];
/// In the order of their bytes, and of KDE's
const IDS: [&str; 16] = ["1", "2", "A", "B", "a/b c", "b", "c", "d", "e,f", "last", "m", "mute", "n", "record", "talk", "ü=[1]"];
/// All that programs can have got from the window: Ctrl+Alt with a letter, and the others that are proposed
const OTHER_KEYS: [i32; 7] = [0x1300_0034, 0x100_0038, 0x100_0113, 0x1000_0056, 0x400_0043, 0x0c00_00c4, 0x1100_0017];

#[test]
#[ignore = "needs KDE's program"]
fn same_shortcuts() -> Result<()> {
    let programs = [PROGRAMS[0], PROGRAMS[1], PROGRAMS[3]];
    let rooms = both(|p| Room::new(p, &programs))?;
    let mut random = Random(41);
    let (mut windows, mut without, mut pressed, mut changed, mut conflicts, mut blocked, mut questions) = (0, 0, 0, 0, 0, 0, 0);
    let (mut open, mut texts) = (BTreeMap::<&str, u64>::new(), BTreeMap::new());
    for n in 1..=250 {
        let program = random.one(&programs);
        let same = |what: &str, [a, b]: [String; 2]| -> Result<String> {
            ensure!(a == b, "round {n}, {program}, {what}:\nKDE  {a}\nours {b}");
            Ok(b)
        };
        let Some(&session) = open.get(program) else {
            same("a new session", both_rooms(&rooms, |r| Ok(r.create(n, program)))?)?;
            same("what is there", both_rooms(&rooms, |r| Ok(r.list(n)))?)?;
            open.insert(program, n);
            continue;
        };
        match random.below(8) {
            0..=2 => {
                // KDE's asks in the order of the identifiers.
                let some: Vec<_> = IDS.iter().filter(|_| random.below(5) == 0).collect();
                // In KDE's, the settings only hear about another text in the next session.
                let mut all: Vec<_> = some.into_iter().map(|id| (*id, *texts.entry((session, *id)).or_insert_with(|| random.one(&TEXTS)), random.one(&TRIGGERS))).collect();
                let known = rooms[1].service("allActionsForComponent", &(&[program, "", "", ""][..],))?.body().deserialize::<Vec<Vec<String>>>()?;
                let is_known = |id: &str| known.iter().any(|k| k[1] == id);
                // What a session has left out once, KDE's asks about again. Then it doesn't care what somebody chooses.
                let there = rooms[1].list(session);
                all.retain(|(id, ..)| !is_known(id) || there.contains(&format!("(\"{id}\" {{")));
                if random.below(5) == 0 && !all.is_empty() {
                    all.push((all[0].0, "Again", "F1"));
                }
                let new = all.iter().map(|(id, ..)| *id).collect::<BTreeSet<_>>().into_iter().filter(|id| !is_known(id)).count();
                if new == 0 {
                    same("nothing new", both_rooms(&rooms, |r| Ok(r.bind(session, &all)))?)?;
                    without += 1;
                    continue;
                }
                // Those further down can't be seen at first.
                let place = random.below(new.min(3) as u64);
                let letter = random.one(&["J", "K"]);
                let kind = random.below(6);
                let mut steps = match kind {
                    0 => no(&mut random, "Cancel"),
                    1 => json!([["clear", place], ["wait", 800], ["look"]]),
                    2 | 3 => json!([["press", "configure", place], ["wait", 50], ["keys", format!("Ctrl+Alt+{letter}")], ["wait", 900], ["look"], ["question", random.one(&["enter", "escape"])], ["wait", 800], ["look"]]),
                    _ => json!([]),
                };
                let is_no = kind == 0;
                let clears = random.below(3) == 0;
                if !is_no {
                    // Our button only works after a while.
                    steps.as_array_mut().context("steps")?.extend([json!(["wait", 800]), json!(["look"])]);
                }
                let looks = steps.as_array().into_iter().flatten().filter(|step| step[0] == "look").count();
                let clear = || (0..new).flat_map(|i| [json!(["leave"]), json!(["wait", 300]), json!(["clear", i])]).chain([json!(["wait", 200]), json!(["look"]), json!(["click", "OK"])]).collect::<Json>();
                let body = || (handle(2), path(session), wanted(&all), "", HashMap::<&str, Value>::new());
                let answers = both_rooms(&rooms, |r| {
                    let answer = r.desk.begin(PART, "BindShortcuts", &body())?;
                    r.desk.window(0)?;
                    r.desk.act(&steps)?;
                    Ok(answer)
                })?;
                // Whoever has a conflict takes all keys away. Ours needs that, and KDE's says yes to it.
                let last = rooms[1].desk.window(looks)?;
                let is_blocked = !is_no && list(&last, "off").contains(&"OK".to_owned());
                blocked += usize::from(is_blocked);
                let [a, b] = answers;
                let answers = [Mutex::new(a), Mutex::new(b)];
                let results = both_rooms(&rooms, |r| {
                    if !is_no {
                        r.desk.window(looks)?;
                        r.desk.act(&if is_blocked || clears { clear() } else { json!([["click", "OK"]]) })?;
                    }
                    let answer = answers[usize::from(r.desk.side.name == OURS[1])].lock().expect("answer").recv_timeout(Duration::from_secs(20)).with_context(|| format!("round {n}, no answer to {all:?} after {steps}, blocked {is_blocked}: {}", fs::read_to_string(r.desk.file("asked")).unwrap_or_default()))?;
                    let asked = fs::read_to_string(r.desk.file("asked"))?;
                    ensure!(!asked.contains("impossible"), "{asked}");
                    let all: Vec<Json> = asked.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
                    Ok((all[0].clone(), answer, all.iter().map(keys).collect::<Vec<_>>()))
                })?;
                let [(kde, a, a_seen), (ours, b, b_seen)] = &results;
                let context = || format!("round {n}, {program}, {all:?}, {steps}");
                // Only keys that something has, or that are there twice, block it. Those of copying and others don't.
                let has = |which: &str| list(&last, "texts").iter().any(|t| t.starts_with(which));
                ensure!(is_no || is_blocked == (has("The shortcut is already assigned to the action") || has("The shortcut is assigned to multiple")), "{}: {last}", context());
                ensure!(a == b, "{}:\nKDE  {a} {a_seen:?}\nours {b} {b_seen:?}\n{ours}", context());
                // After two had the same keys, KDE's sign stays even if somebody has changed one of them.
                let twice = |keys: &[String]| { let real: Vec<_> = keys.iter().filter(|k| *k != " None ").collect(); real.iter().collect::<BTreeSet<_>>().len() < real.len() };
                let was_twice = b_seen.iter().position(|(keys, _)| twice(keys)).unwrap_or(b_seen.len());
                let same_signs = a_seen.iter().zip(b_seen).take(was_twice + 1).all(|(a, b)| a.1 == b.1);
                let same_keys = a_seen.iter().map(|s| &s.0).eq(b_seen.iter().map(|s| &s.0));
                ensure!(same_signs && same_keys, "{}:\nKDE  {a_seen:?}\nours {b_seen:?}", context());
                let problems: Vec<_> = list(ours, "texts").into_iter().filter(|t| t.starts_with("The shortcut is ")).collect();
                ensure!(problems.len() as i64 == ours["warnings"], "{}: {problems:?} {ours}", context());
                conflicts += problems.len();
                questions += b_seen.iter().filter(|(keys, _)| keys.last().is_some_and(|k| k.starts_with("question"))).count();
                compare([kde, ours], program, &problems.iter().map(|p| &**p).collect::<Vec<_>>()).with_context(context)?;
                windows += 1;
            }
            3 | 4 => {
                for key in "ABJKMN".bytes().chain(FROM_SETTINGS.bytes()).map(|l| CTRL_ALT | i32::from(l)).chain(OTHER_KEYS) {
                    let does = same("a key", both_rooms(&rooms, |r| Ok(format!("{}", r.press(key)?)))?)?;
                    pressed += u32::from(does == "true");
                }
                same("news about keys", both_rooms(&rooms, |r| Ok({ let mut all = r.desk.side.said(); all.sort(); all.join("\n") }))?)?;
            }
            5 => {
                let (id, letter) = (random.one(&IDS), i32::from(random.one(FROM_SETTINGS.as_bytes())));
                let keys = random.one(&[vec![], vec![CTRL_ALT | letter], vec![CTRL_ALT | letter, 0x1000_0000 | letter]]);
                let news = same("news from the settings", both_rooms(&rooms, |r| { r.change(program, id, &keys)?; Ok(r.desk.side.said().join("\n")) })?)?;
                changed += u32::from(!news.is_empty());
                same("the list after a change", both_rooms(&rooms, |r| Ok(r.list(session)))?)?;
            }
            6 => {
                same("the end of a session", both_rooms(&rooms, |r| Ok(format!("{} {:?}", r.close(session), r.desk.side.said())))?)?;
                open.remove(program);
            }
            _ if n % 5 == 0 => {
                both_rooms(&rooms, Room::restart_service)?;
                same("the list after a crash", both_rooms(&rooms, |r| Ok(r.list(session)))?)?;
            }
            _ => { same("the settings", both_rooms(&rooms, |r| Ok(r.settings()))?)?; }
        }
    }
    let [a, b] = both_rooms(&rooms, |r| Ok(r.settings()))?;
    ensure!(a == b && a.contains("[org.example.Known]"), "KDE {a}, ours {b}");
    println!("{windows} windows with {conflicts} conflicts ({blocked} of them block ours) and {questions} questions about keys that something has, {without} times without one, {pressed} keys that do something and {changed} changes in the settings are the same");
    ensure!(windows > 40 && conflicts > 15 && blocked > 8 && questions > 3 && without > 5 && pressed > 40 && changed > 3);
    Ok(())
}

/// Somebody chooses keys that another program has, and says yes or no to taking them away.
#[test]
#[ignore = "needs KDE's program"]
fn same_takeover() -> Result<()> {
    let program = PROGRAMS[1];
    let rooms = both(|p| Room::new(p, &[program]))?;
    let other = &["other", "x", "Other", "Something else"][..];
    let taken: Vec<(Vec<i32>,)> = [0x4a, 0x4b].map(|l| (vec![CTRL_ALT | l, 0, 0, 0],)).into();
    both_rooms(&rooms, |r| {
        r.service("doRegister", &(other,))?;
        r.service("setShortcutKeys", &(other, &taken, 2u32)).map(drop)
    })?;
    ensure!(both_rooms(&rooms, |r| Ok(r.create(1, program)))? == ["uint32 0, {}"; 2]);
    for (id, how, letter) in [("yes", "enter", "J"), ("no", "escape", "K")] {
        let steps = json!([["press", "configure", 0], ["wait", 50], ["keys", format!("Ctrl+Alt+{letter}")], ["wait", 900], ["look"], ["question", how], ["wait", 900], ["look"], ["click", "OK"]]);
        let [kde, ours] = both_rooms(&rooms, |r| {
            let (_, answer) = r.ask(1, &[(id, "Mute", "F9")], &steps)?;
            let seen = fs::read_to_string(r.desk.file("asked"))?.lines().map(|l| Ok(keys(&serde_json::from_str(l)?))).collect::<Result<Vec<_>>>()?;
            let left: Vec<(Vec<i32>,)> = r.service("shortcutKeys", &(other,))?.body().deserialize()?;
            Ok((answer, seen, left, r.press(CTRL_ALT | i32::from(letter.as_bytes()[0]))?, r.settings()))
        })?;
        ensure!(kde == ours, "{id}:\nKDE  {kde:?}\nours {ours:?}");
        ensure!(ours.1.len() == 3 && ours.1[1].0.last().is_some_and(|k| k.starts_with("question")) && ours.2.len() == 1 && ours.0.contains(if id == "yes" { "Ctrl+Alt+J" } else { "F9" }), "{id}: {ours:?}");
    }
    Ok(())
}

/// Only for `same_names`, which starts this with other languages
#[test]
#[ignore = "a part of same_names"]
fn say_names() -> Result<()> {
    let Ok(file) = std::env::var("NAMES") else { return Ok(()) };
    let names = KeyNames::load();
    Ok(fs::write(file, all_keys().iter().map(|k| names.say(k) + "\n").collect::<String>())?)
}

/// Keys without a letter, and numbers between them that no key has
fn others() -> impl Iterator<Item = i32> { (0x100_0000..0x100_0200).chain(0x100_1100..0x100_1300).chain(0x101_0000..0x101_0010).chain(0x102_0000..0x102_0010).chain(0x110_0000..0x110_0030) }

fn all_keys() -> Vec<Steps> {
    let (names, mut random) = (KeyNames::load(), Random(5));
    let letters = (0x20..0xd800).chain(0xe000..0xfffe).chain(0x1_f400..0x1_f500);
    let mut all: Vec<Steps> = letters.chain(others()).map(|k| [k, 0, 0, 0]).filter(|k| !names.say(k).is_empty()).collect();
    for _ in 0..500 {
        let mut one = || random.one(&all)[0] | (random.below(32) as i32) << 25;
        let steps = [one(), one(), one(), one()];
        all.push(random.one(&[[steps[0], 0, 0, 0], [steps[0], steps[1], 0, 0], steps]));
    }
    all
}

fn their_names(world: &World, all: &[Steps]) -> Result<Vec<String>> {
    let numbers: Vec<i32> = all.iter().flatten().copied().collect();
    Ok(world.session.connect()?.call_method(Some(SERVICE[0]), "/test", Some("org.example.Keys"), "names", &(numbers,))?.body().deserialize()?)
}

#[test]
#[ignore = "needs KDE's service"]
fn same_names() -> Result<()> {
    let all = all_keys();
    let mut different = BTreeSet::new();
    let languages = ["C.UTF-8", "de_DE.UTF-8", "fr_FR.UTF-8", "ja_JP.UTF-8", "ru_RU.UTF-8", "ar_EG.UTF-8", "pt_BR.UTF-8", "zh_CN.UTF-8", "uk_UA.UTF-8"];
    for language in languages {
        let mut world = World::new("UTC")?;
        for (key, value) in [("LANG", language), ("LANGUAGE", "")] {
            world.variables.push((key.into(), value.into()));
        }
        let _keys = Keys::start(&world)?;
        let theirs = their_names(&world, &all)?;
        let file = world.folder.join("names");
        let own = Command::new(std::env::current_exe()?).args(["--ignored", "--exact", "shortcuts::say_names"]).env("LANG", language).env("NAMES", &file).stdout(Stdio::null()).status()?;
        ensure!(own.success(), "no names");
        let ours = fs::read_to_string(&file)?;
        let ours: Vec<_> = ours.split_terminator('\n').collect();
        ensure!(theirs.len() == all.len() && ours.len() == all.len(), "{} {} {}", theirs.len(), ours.len(), all.len());
        // Some letters have got a capital one since Qt's list was made.
        let is_new = |k: &Steps, theirs: &str| k[1] == 0 && k[0] > 0x7f && char::from_u32(k[0].cast_unsigned()).is_some_and(|c| theirs == c.to_string());
        let (newer, wrong): (Vec<_>, Vec<_>) = all.iter().zip(theirs.iter().zip(&ours)).filter(|(_, (a, b))| a != *b).partition(|(k, (a, _))| is_new(k, a));
        ensure!(newer.len() < 20, "{language}: {newer:x?}");
        ensure!(wrong.is_empty(), "{language}, {} of {}: {:x?}", wrong.len(), all.len(), &wrong[..wrong.len().min(20)]);
        different.insert(ours.concat());
    }
    // None is missing in our table: for a number without a key, Qt says something odd.
    let world = World::new("UTC")?;
    let _keys = Keys::start(&world)?;
    let left: Vec<Steps> = others().map(|k| [k, 0, 0, 0]).filter(|k| !all.contains(k)).collect();
    let odd = their_names(&world, &left)?;
    ensure!(odd.len() == left.len() && odd.iter().all(|name| name.is_empty() || !name.is_ascii()), "{:?}", left.iter().zip(&odd).filter(|(_, n)| n.is_ascii()).collect::<Vec<_>>());
    println!("{} names of keys are the same in {} languages", all.len(), languages.len());
    ensure!(different.len() == languages.len(), "only {} of these languages are there", different.len());
    Ok(())
}

/// Where ours is different on purpose
#[test]
#[ignore = "needs KDE's service"]
fn better_shortcuts() -> Result<()> {
    let program = PROGRAMS[1];
    let room = Room::new(OURS, &[])?;
    let said = || room.desk.side.said();
    let (one, two) = (("one", "R&D &File", "CTRL+ALT+a"), ("two", "Two", "CTRL+ALT+b"));
    let (a, b) = (CTRL_ALT | 0x41, CTRL_ALT | 0x42);
    let ok = json!([["click", "OK"]]);
    // A new program hears about its keys at once, and its text stays as it is.
    ensure!(room.create(1, program) == "uint32 0, {}" && room.list(1) == "uint32 0, {\"shortcuts\"=[]}", "{}", room.list(1));
    let (window, answer) = room.ask(1, &[one], &ok)?;
    ensure!(answer == "uint32 0, {\"shortcuts\"=[(\"one\" {\"description\"=\"R&D &File\" \"trigger_description\"=\"Ctrl+Alt+A\"})]}", "{answer} {window}");
    ensure!(room.press(a)? && said().iter().map(|s| s.split(' ').nth(1).unwrap_or_default()).eq(["Activated", "Deactivated"]), "a new program hears nothing");
    ensure!(room.settings().contains("one=Ctrl+Alt+A,Ctrl+Alt+A,R&D &File"), "{}", room.settings());
    // Another session of the same program ends, and the keys still work. After the last one, they don't.
    ensure!(room.create(2, program).starts_with("uint32 0") && room.create(2, program) == "uint32 2, {}" && room.bind(2, &[one]).contains("Ctrl+Alt+A"));
    ensure!(room.bind(2, &[("one", "Other words", "")]).contains("Ctrl+Alt+A") && room.settings().contains("one=Ctrl+Alt+A,Ctrl+Alt+A,Other words"), "{}", room.settings());
    ensure!(room.close(1).is_empty() && said() == ["/session/1_5/s1 Closed "] && room.press(a)?, "the other session has them");
    ensure!(said().len() == 2 && room.list(1) == "uint32 2, {}" && room.close(1).contains("Error"));
    // Nobody has said no when the request, the session or the front half goes away.
    let part = |member: &str, session: u64, all: &[(&'static str, &'static str, &'static str)]| room.desk.begin(PART, member, &(handle(2), path(session), wanted(all), "", HashMap::<&str, Value>::new()));
    let own = |answer: Receiver<String>| answer.recv_timeout(Duration::from_secs(5)).context("no answer");
    let answer = part("BindShortcuts", 2, &[one, two])?;
    room.desk.window(0)?;
    ensure!(room.desk.side.call(&request(2), &format!("{PORTAL}.Request"), "Close", &()).is_empty() && own(answer)? == "uint32 1, {}");
    let answer = part("BindShortcuts", 2, &[one, two])?;
    room.desk.window(0)?;
    ensure!(room.close(2).is_empty() && own(answer)? == "uint32 1, {}" && !room.press(a)?, "the session is over");
    ensure!(room.create(3, program).starts_with("uint32 0") && !room.list(3).contains("two") && !room.settings().contains("two"), "nobody was asked: {}", room.settings());
    let answer = part("BindShortcuts", 3, &[one, two])?;
    room.desk.window(0)?;
    room.desk.side.others.release_name("org.freedesktop.portal.Desktop")?;
    ensure!(own(answer)? == "uint32 1, {}" && room.list(3) == "uint32 2, {}" && !room.settings().contains("two"));
    room.desk.side.others.request_name("org.freedesktop.portal.Desktop")?;
    // A person says no, and this is kept.
    ensure!(room.create(4, program).starts_with("uint32 0"));
    let (_, answer) = room.ask(4, &[two], &json!([["key", "escape"]]))?;
    ensure!(answer == "uint32 1, {}" && !room.press(b)? && room.settings().contains("two=none,Ctrl+Alt+B,Two"), "{answer}");
    ensure!(room.bind(4, &[two]).ends_with("\"trigger_description\"=\"\"})]}"));
    // In the settings, people can still change their mind. Several steps stay, too.
    said();
    let steps: Vec<(Vec<i32>,)> = vec![(vec![b, a, 0, 0],)];
    room.service("setForeignShortcutKeys", &(&[program, "two", "", ""][..], steps))?;
    ensure!(said().concat().contains("\"trigger_description\"=\"Ctrl+Alt+B, Ctrl+Alt+A\"") && room.close(4).is_empty() && room.create(5, program).starts_with("uint32 0"));
    ensure!(room.list(5).contains("Ctrl+Alt+B, Ctrl+Alt+A") && room.bind(5, &[two]).contains("Ctrl+Alt+B, Ctrl+Alt+A"), "{}", room.list(5));
    // Nobody is asked twice about what the program has left out for a while.
    ensure!(room.bind(5, &[one, two]).contains("(\"one\" {\"description\"=\"R&D &File\" \"trigger_description\"=\"Ctrl+Alt+A\"})"), "{}", room.list(5));
    // What somebody has deleted in the settings needs a question again.
    room.service("unregister", &(program, "two"))?;
    let (window, answer) = room.ask(5, &[two], &ok)?;
    ensure!(answer.contains("\"Ctrl+Alt+B\"") && keys(&window).0 == [" Ctrl+Alt+B "], "{answer} {window}");
    // The compositor crashes and comes back. The keys work again without a word from the program, and only those of open sessions.
    ensure!(room.press(b)? && !room.press(a)?);
    room.restart_service()?;
    ensure!(room.press(b)? && !room.press(a)?, "after a crash: {}", room.settings());
    // Keys that everybody needs, or that would never work, are no proposals. People can still choose others.
    let odd = [("a", "A", "a"), ("b", "B", "SHIFT+b"), ("c", "C", "space"), ("d", "D", "CAPS+CTRL+d"), ("e", "E", "CTRL+"), ("f", "F", "Left"), ("g", "G", "F8")];
    let (window, answer) = room.ask(5, &odd, &ok)?;
    ensure!(keys(&window).0 == [" None ", " None ", " None ", " None ", " None ", " None ", " F8 "] && !room.press(0x41)? && room.press(0x100_0037)?, "{answer} {window}");
    // Without a word about what it's for, it isn't there.
    ensure!(room.bind(5, &[("x", "", "F7"), ("y", " \u{202e}\n", "F7"), ("", "No name", "F7")]) == "uint32 0, {\"shortcuts\"=[]}");
    // Somebody else takes the keys while the window is open.
    let answer = part("BindShortcuts", 5, &[("late", "Late", "F6")])?;
    room.desk.window(0)?;
    room.service("doRegister", &(&["other", "x", "Other", "X"][..],))?;
    let taken: Vec<(Vec<i32>,)> = vec![(vec![0x100_0035, 0, 0, 0],)];
    room.service("setShortcutKeys", &(&["other", "x", "Other", "X"][..], &taken, 2u32))?;
    room.desk.act(&ok)?;
    let answer = own(answer)?;
    ensure!(answer.ends_with("\"trigger_description\"=\"\"})]}"), "{answer} {}", room.settings());
    // Without the service, nobody gets anything.
    drop(room.keys.lock().expect("keys").take());
    ensure!(room.bind(5, &[one]) == "uint32 2, {}");
    ensure!(room.call("ConfigureShortcuts", &(path(5), "", HashMap::from([("activation_token", Value::from("abc"))]))).is_empty() && room.call("ConfigureShortcuts", &(path(9), "", HashMap::<&str, Value>::new())).is_empty());
    thread::sleep(Duration::from_millis(500));
    ensure!(fs::read_to_string(room.desk.file("opened"))? == format!("abc systemsettings://kcm_keys/{program}\n"));
    room.desk.no_mistakes()
}
