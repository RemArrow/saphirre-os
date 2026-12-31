// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What only ours does: limits, sandboxes, and what happens when it or the panel ends.
use super::notices::{Pair, home};
use super::*;
use saphirre_kde::testing::interface;
use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;
use zbus::zvariant::OwnedObjectPath;

const ON: [&str; 3] = [SERVICE, NOTICES, SERVICE];
const JOBS: [&str; 3] = [SERVICE, "/JobViewServer", "org.kde.JobViewServerV2"];
const NONE: BTreeMap<&str, Value> = BTreeMap::new();

fn error(message: &Message) -> String { message.header().error_name().map(|e| e.rsplit('.').next().unwrap_or_default().to_owned()).unwrap_or_default() }

fn notify(side: &mut Side, title: &str, replaces: u32, buttons: &[&str], timeout: i32) -> Result<u32> {
    let answer = side.programs[0].call(ON, "Notify", &("App", replaces, "", title, "x", buttons, NONE, timeout))?.1;
    answer.body().deserialize().map_err(|_| anyhow::anyhow!("{title}: {}", error(&answer)))
}

#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn same_interfaces() -> Result<()> {
    hurry();
    let mut pair = Pair::new(&|_| Ok(()))?;
    pair.join()?;
    pair.say(0, JOBS, "requestView", &("", 0, NONE))?;
    for path in ["/", "/org", NOTICES, "/JobViewServer", "/org/kde/notificationmanager", "/org/kde/notificationmanager/jobs/JobView_1"] {
        let of = |side: &Side| -> Result<Vec<String>> {
            let path = if side.is_ours { path.replace("_1", "_1000001") } else { path.into() };
            let mut all: Vec<_> = interface(&side.eye.bus, SERVICE, &path)?.into_iter().map(|l| same_numbers(&l)).collect();
            // What only one of them has: our own interface, Qt's, and what other parts of plasmashell need
            all.retain(|l| !l.contains("saphirre") && !l.contains("qtproject") && l != "node org" && l != "node Panel");
            Ok(all)
        };
        let (theirs, mine) = (of(&pair.kde)?, of(&pair.ours)?);
        ensure!(theirs == mine, "{path}\n{}\n\n{}", theirs.join("\n"), mine.join("\n"));
        eprintln!("{path}: {} the same", mine.len());
    }
    // Properties that aren't there, asked for in all ways
    for path in [NOTICES, "/JobViewServer"] {
        let on = [SERVICE, path, "org.freedesktop.DBus.Properties"];
        for interface in ["", SERVICE, "org.none", "org.kde.NotificationManager", "org.kde.JobViewServer"] {
            for name in ["Inhibited", "None"] {
                pair.say(0, on, "Get", &(interface, name))?;
                pair.say(0, on, "Set", &(interface, name, Value::from(true)))?;
            }
            pair.say(0, on, "GetAll", &interface)?;
        }
    }
    Ok(())
}

/// A program in a sandbox: it reads what to call, and writes what it hears.
fn boxed(world: &World, name: &str) -> Result<(Child, std::process::ChildStdin, BufReader<std::process::ChildStdout>)> {
    let root = world.folder.join(name);
    let script = format!(
        "set -e; mkdir -p {root}; mount -t tmpfs tmpfs {root}; for i in /*; do if [ -L \"$i\" ]; then cp -a \"$i\" {root}; elif [ -d \"$i\" ]; then mkdir -p \"{root}$i\"; mount --rbind \"$i\" \"{root}$i\"; fi; done; \
         printf '[Application]\\nname={name}\\n' > {root}/.flatpak-info; exec chroot {root} python3 -I -u -c '{SCRIPT}'",
        root = root.display()
    );
    let mut child = world.command("unshare").args(["--mount", "bash", "-c", &script]).env_remove("LD_PRELOAD").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (to, from) = (child.stdin.take().context("no way in")?, BufReader::new(child.stdout.take().context("no way out")?));
    Ok((child, to, from))
}

/// Without more than what comes with Python, D-Bus is this short: names of calls come from the test as they are on the bus.
const SCRIPT: &str = r#"
import os, socket, sys
s = socket.socket(socket.AF_UNIX); s.connect(os.environ["DBUS_SESSION_BUS_ADDRESS"].split("path=")[1].split(",")[0])
s.sendall(b"\0AUTH EXTERNAL " + str(os.getuid()).encode().hex().encode() + b"\r\n")
s.recv(1000); s.sendall(b"BEGIN\r\n")
def exactly(n):
    b = b""
    while len(b) < n:
        b += s.recv(n - len(b)) or sys.exit()
    return b
for line in sys.stdin:
    s.sendall(bytes.fromhex(line)); serial = bytes.fromhex(line)[8:12]
    while True:
        head = exactly(16); body = int.from_bytes(head[4:8], "little"); fields = int.from_bytes(head[12:16], "little")
        all = head + exactly((fields + 7) // 8 * 8 + body)
        # The answer to this call
        if head[1] in (2, 3) and b"\x05\x01u\0" + serial in all: break
    print(all.hex())
"#;

struct Boxed {
    child: Child,
    to: std::process::ChildStdin,
    from: BufReader<std::process::ChildStdout>,
}

impl Drop for Boxed {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Boxed {
    fn new(world: &World, name: &str) -> Result<Self> {
        let (child, to, from) = boxed(world, name)?;
        let mut one = Self { child, to, from };
        one.call(["org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus"], "Hello", &())?;
        Ok(one)
    }

    /// The text of the answer, or the name of the error
    fn call(&mut self, to: [&str; 3], method: &str, what: &(impl Serialize + DynamicType)) -> Result<String> {
        let call = Message::method_call(to[1], method)?.destination(to[0])?.interface(to[2])?.build(what)?;
        let hex: String = call.data().iter().map(|b| format!("{b:02x}")).collect();
        writeln!(self.to, "{hex}")?;
        let mut line = String::new();
        self.from.read_line(&mut line)?;
        let bytes: Vec<u8> = (0..line.trim().len() / 2).map(|i| u8::from_str_radix(&line[2 * i..2 * i + 2], 16)).collect::<Result<_, _>>()?;
        ensure!(!bytes.is_empty(), "the program in the box has ended");
        // SAFETY: Only this test reads it.
        let answer = unsafe { Message::from_bytes(zbus::zvariant::serialized::Data::new(bytes, zbus::zvariant::serialized::Context::new_dbus(zbus::zvariant::LE, 0)))? };
        Ok(told(&answer).unwrap_or_default())
    }
}

#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn sandboxes() -> Result<()> {
    hurry();
    let mut ours = Side::new(true, &home)?;
    ours.programs.push(Program::new(&ours.world)?);
    let (mut mail, mut again, mut game) = (Boxed::new(&ours.world, "org.test.Mail")?, Boxed::new(&ours.world, "org.test.Mail")?, Boxed::new(&ours.world, "test-game")?);
    let free = notify(&mut ours, "Free", 0, &["a", "A"], 0)?;
    let say = |of: &mut Boxed, title: &str, replaces: u32, hints: &[(&'static str, &'static str)]| -> Result<String> {
        let hints: BTreeMap<_, _> = hints.iter().map(|(k, v)| (*k, Value::from(*v))).collect();
        of.call(ON, "Notify", &("App", replaces, "", title, "x", vec!["a", "A"], hints, 0))
    };
    ensure!(say(&mut mail, "First", 0, &[("desktop-entry", "test-game")])? == "yes: [2]", "the first one");
    ensure!(say(&mut game, "Second", 0, &[("x-kde-appname", "testmail")])? == "yes: [3]", "the second one");
    let rows = ours.rows()?;
    let row = |id: u32| &rows[&format!("notice {id}")];
    ensure!(row(2)["desktopEntry"] == "org.test.Mail" && row(3)["desktopEntry"] == "test-game" && row(3)["notifyRcName"] == "" && row(2)["applicationIconName"] == "mail", "claims to be somebody else: {rows:#?}");
    // Those of others stay, and what should take their place is new.
    ensure!(say(&mut game, "Third", 2, &[])? == "yes: [4]" && say(&mut game, "Fourth", free, &[])? == "yes: [5]", "takes the place of others");
    ensure!(say(&mut again, "Fifth", 2, &[])? == "yes: [2]", "another connection of the same program");
    for id in [free, 2, 99] {
        let answer = game.call(ON, "CloseNotification", &id)?;
        ensure!(answer.ends_with("AccessDenied"), "closes {id}: {answer}");
        let answer = game.call([SERVICE, NOTICES, "org.kde.NotificationManager"], "InvokeAction", &(id, "a"))?;
        ensure!(answer.ends_with("AccessDenied"), "invokes {id}: {answer}");
    }
    ensure!(game.call([SERVICE, NOTICES, "org.kde.NotificationManager"], "RegisterWatcher", &())?.ends_with("AccessDenied"), "watches");
    ensure!(game.call([SERVICE, OWN[0], OWN[1]], "List", &())?.ends_with("AccessDenied"), "reads all");
    let cookie: u32 = ours.programs[0].call(ON, "Inhibit", &("test-game", "x", NONE))?.1.body().deserialize()?;
    ensure!(game.call(ON, "UnInhibit", &cookie)?.ends_with("AccessDenied"), "ends the wish of others");
    let job: OwnedObjectPath = ours.programs[0].call(JOBS, "requestView", &("", 3, NONE))?.1.body().deserialize()?;
    ensure!(game.call([SERVICE, &job, "org.kde.JobViewV2"], "terminate", &"")?.ends_with("AccessDenied"), "ends the job of others");
    ensure!(game.call(ON, "CloseNotification", &5u32)? == "yes: []" && mail.call(ON, "CloseNotification", &2u32)? == "yes: []", "closes what is its own");
    let titles: Vec<_> = ours.rows()?.values().map(|r| r["summary"].as_str().unwrap_or_default().to_owned()).collect();
    ensure!(titles == ["Free", "Second", "Third"], "{titles:?}");
    // Everybody else may do what KDE's lets them.
    ensure!(ours.programs[0].call(ON, "CloseNotification", &3u32)?.1.message_type() == Type::MethodReturn && ours.rows()?.len() == 2, "somebody outside");
    Ok(())
}

#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn limits_hold() -> Result<()> {
    hurry();
    let mut ours = Side::new(true, &|_| Ok(()))?;
    ours.programs.push(Program::new(&ours.world)?);
    // Too fast
    let mut ids = Vec::new();
    let refused = loop {
        match notify(&mut ours, &format!("{}", ids.len()), 0, &[], 0) {
            Ok(id) => ids.push(id),
            Err(e) => break e.to_string(),
        }
        ensure!(ids.len() < 200, "there is no end");
    };
    ensure!((100..160).contains(&ids.len()) && refused.ends_with("ExcessNotificationGeneration"), "{refused} after {}", ids.len());
    // Too many
    thread::sleep(Duration::from_secs(5));
    let mut gone = Vec::new();
    while ids.len() < 201 {
        match notify(&mut ours, &format!("{}", ids.len()), 0, &[], 0) {
            Ok(id) => ids.push(id),
            Err(_) => thread::sleep(Duration::from_millis(300)),
        }
    }
    gone.extend(ours.heard()?.remove(0));
    let rows = ours.rows()?;
    ensure!(rows.len() == 200 && !rows.contains_key("notice 1") && gone.len() <= 1, "{} are left: {gone:?}", rows.len());
    // Very long and very large
    let long = "a".repeat(100_000);
    thread::sleep(Duration::from_secs(1));
    let large = |side: i32| Value::from(zbus::zvariant::Structure::from((side, side, side * 4, true, 8i32, 4i32, vec![1u8; (side * side * 4) as usize])));
    let (small, big) = (large(16), large(1500));
    for (key, picture) in [("image-data", &small), ("icon_data", &big)] {
        let hints = BTreeMap::from([(key, picture), ("category", &small)]);
        let id: u32 = ours.programs[0].call(ON, "Notify", &(&*long, 0u32, &*long, &*long, &*long, vec![&*long, &*long], hints, 0))?.1.body().deserialize()?;
        let row = ours.rows()?.remove(&format!("notice {id}")).context("no row")?;
        let len = |key: &str| row[key].as_str().map_or(0, str::len);
        ensure!([len("applicationName"), len("summary"), len("body")] == [1024, 4096, 16384], "{} {} {}", len("applicationName"), len("summary"), len("body"));
        ensure!(row["actionLabels"][0].as_str().map_or(0, str::len) == 1024, "a button");
    }
    // Watchers, wishes and jobs
    let mut errors = Vec::new();
    for _ in 0..30 {
        errors.push(error(&ours.programs[0].call(ON, "Inhibit", &("x", "x", NONE))?.1));
    }
    ensure!(errors.iter().filter(|e| e.is_empty()).count() == 20 && errors[20] == "LimitsExceeded", "{errors:?}");
    errors.clear();
    for _ in 0..60 {
        errors.push(error(&ours.programs[0].call(JOBS, "requestView", &("x", 0, NONE))?.1));
    }
    ensure!(errors.iter().filter(|e| e.is_empty()).count() == 50 && errors[50] == "LimitsExceeded", "{errors:?}");
    errors.clear();
    for _ in 0..40 {
        ours.programs.push(Program::new(&ours.world)?);
        let last = ours.programs.len() - 1;
        errors.push(error(&ours.programs[last].call([SERVICE, NOTICES, "org.kde.NotificationManager"], "RegisterWatcher", &())?.1));
    }
    ensure!(errors.iter().filter(|e| e.is_empty()).count() == 32 && errors[32] == "LimitsExceeded", "{errors:?}");
    Ok(())
}

/// It ends in the middle of a session, and starts again.
#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn starts_again() -> Result<()> {
    hurry();
    let mut ours = Side::new(true, &|_| Ok(()))?;
    ours.programs.push(Program::new(&ours.world)?);
    let before: Vec<_> = (0..5).map(|n| notify(&mut ours, &n.to_string(), 0, &[], 0)).collect::<Result<_>>()?;
    for _ in 0..3 {
        drop(ours.world.restart(OURS, "org.kde.kuiserver")?);
        let id = notify(&mut ours, "after", 0, &[], 0)?;
        ensure!(!before.contains(&id) && id > 0, "{id} was already there: {before:?}");
    }
    // A panel that nobody has told about ours takes everything, and gives it back.
    let names = DBusProxy::new(&ours.eye.bus)?;
    let mut panel = ours.world.command(PANEL).spawn()?;
    eventually("the panel takes the names", || Ok(names.name_has_owner("test.Panel".try_into()?)?.then_some(())))?;
    for name in [SERVICE, "org.kde.JobViewServer", "org.kde.kuiserver"] {
        ensure!(names.get_name_owner(name.try_into()?)? == names.get_name_owner("test.Panel".try_into()?)?, "{name}");
    }
    let id = notify(&mut ours, "KDE's", 0, &[], 0)?;
    ensure!(id == 1, "KDE's begins with 1, not with {id}");
    panel.kill()?;
    panel.wait()?;
    eventually("ours has the names again", || Ok(names.name_has_owner(SERVICE.try_into()?)?.then_some(())))?;
    ensure!(ours.rows()?.len() == 1 && notify(&mut ours, "ours", 0, &[], 0)? > 1, "ours goes on");
    Ok(())
}

/// Without a panel, our own interface does what people want.
#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn own_interface() -> Result<()> {
    hurry();
    let mut ours = Side::new(true, &|_| Ok(()))?;
    ours.programs.push(Program::new(&ours.world)?);
    let id = notify(&mut ours, "x", 0, &["settings", "Settings", "a", "A", "inline-reply", ""], 0)?;
    for (what, text, said, is_there) in [("invoke", "b", "", true), ("invoke", "settings", "ActivationToken ActionInvoked", true), ("invoke", "a", "ActivationToken ActionInvoked NotificationClosed", false), ("invoke", "a", "", false)] {
        ours.act(what, id, text)?;
        let heard: Vec<_> = ours.heard()?.concat().iter().filter_map(|l| Some(l.split(' ').nth(3)?.to_owned())).collect();
        ensure!(heard.join(" ") == said && ours.rows()?.len() == usize::from(is_there), "{what} {text}: {heard:?}");
    }
    let id = notify(&mut ours, "y", 0, &["inline-reply", ""], 0)?;
    ours.act("reply", id, "Hello")?;
    let heard = ours.heard()?.concat();
    ensure!(heard.len() == 2 && heard[0].ends_with(&format!("NotificationReplied [{id},\"Hello\"]")) && heard[1].ends_with(&format!("NotificationClosed [{id},3]")), "{heard:?}");
    Ok(())
}

/// Hostile and broken messages. It must stay there and answer.
#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn nonsense() -> Result<()> {
    hurry();
    let mut ours = Side::new(true, &|_| Ok(()))?;
    ours.programs.push(Program::new(&ours.world)?);
    let mut random = random(300);
    let deep = (0..20).fold(Value::from(1u8), |inside, _| Value::from(vec![Value::Value(Box::new(inside))]));
    for round in 0..3000 {
        if round % 90 == 89 {
            thread::sleep(Duration::from_millis(200));
        }
        let number = |random: &mut Random| random.one(&[0, 1, -1, i32::MAX, i32::MIN, 8, 4, 1 << 16]);
        let picture = Value::from(zbus::zvariant::Structure::from((number(&mut random), number(&mut random), number(&mut random), random.below(2) == 0, number(&mut random), number(&mut random), vec![0u8; random.below(100) as usize])));
        let key = random.one(&["image-data", "urgency", "desktop-entry", "x-kde-appname", "x-kde-urls", "transient", "image-path", "category"]);
        let text = random.one(&["../../../../etc/passwd", "/", ".", "\u{1}\u{1d}", "[Application]", "a\nb=c", "%n%s", "/dev/zero", "/run", "file:///dev/zero"]);
        let hints = BTreeMap::from([(key, random.one(&[picture.try_clone()?, deep.try_clone()?, text.into(), Value::U64(u64::MAX), Value::F64(f64::NAN), vec![1u8; 5000].into()]))]);
        let program = &mut ours.programs[0];
        program.call(ON, "Notify", &(text, random.below(5) as u32, text, text, text, vec![text; random.below(5) as usize], hints, number(&mut random)))?;
        program.call(JOBS, "requestView", &(text, number(&mut random), BTreeMap::from([(random.one(&["destUrl", "percent", "title", "immediate", "totalFiles", "elapsedTime"]), random.one(&[&deep, &picture, &Value::from(text), &Value::I64(i64::MIN), &Value::F64(f64::INFINITY)]))])))?;
        let job = format!("/org/kde/notificationmanager/jobs/JobView_{}", 1_000_001 + random.below(60));
        program.call([SERVICE, &job, "org.kde.JobViewV3"], "update", &BTreeMap::from([(random.one(&["destUrl", "percent", "descriptionValue2", "totalFiles"]), random.one(&[&Value::from("a:b:/%%%"), &Value::from(text), &Value::U32(1), &deep]))]))?;
        program.call([SERVICE, &job, "org.kde.JobViewV2"], "setDescriptionField", &(random.one(&[0, 1, 2, u32::MAX]), text, text))?;
        if random.below(10) == 0 {
            program.call([SERVICE, &job, "org.kde.JobViewV2"], "terminate", &text)?;
        }
    }
    ensure!(ours.rows().is_ok() && ours.world.running(), "it has ended: {}", ours.world.end());
    let (own, ..) = ours.world.cost()?;
    ensure!(own < 60_000, "it needs {own} kB");
    Ok(())
}

#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn cost() -> Result<()> {
    hurry();
    let mut pair = Pair::new(&home)?;
    pair.join()?;
    for side in [&mut pair.kde, &mut pair.ours] {
        thread::sleep(Duration::from_secs(1));
        let who = if side.is_ours { "ours" } else { "KDE's" };
        let (own, all, time) = side.world.cost()?;
        eprintln!("{who} at first: {own} kB of its own, {all} kB in all, {time} ms");
        let start = Instant::now();
        for n in 0..90 {
            notify(side, &format!("{n}"), 0, &["a", "A"], 5000)?;
        }
        let one = start.elapsed() / 90;
        let job: OwnedObjectPath = side.programs[0].call(JOBS, "requestView", &("x", 3, NONE))?.1.body().deserialize()?;
        let start = Instant::now();
        for n in 0..2000u64 {
            side.programs[0].call([SERVICE, &job, "org.kde.JobViewV3"], "update", &BTreeMap::from([("processedBytes", Value::U64(n)), ("percent", Value::U32(n as u32 / 20))]))?;
        }
        let update = start.elapsed() / 2000;
        let (own, all, after) = side.world.cost()?;
        eprintln!("{who} for a notification {one:?}, for a job's news {update:?}; then {own} kB of its own, {all} kB in all, {} ms more", after - time);
    }
    Ok(())
}
