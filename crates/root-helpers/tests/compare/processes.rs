// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The helper for other users' processes. tests/services/inside.sh has a space of process numbers of its own, so nothing
//! outside of it can be meant.
//!
//! Different on purpose:
//! - Only the signals, priorities and schedulers that KDE's programs offer. KDE's sends any signal.
//! - A list with something wrong in it does nothing. KDE's changes the ones before that.
//! - Whoever has a number when the question comes is meant, not who has it after the password
//!   (`another_with_the_same_number`).
//! - Numbers are not cut to Linux's size. KDE's makes -1 of 4294967295, and the signal goes to everybody (`everybody`).
//! - "It worked" means that. KDE's says the opposite for three of its five actions.
//! - The first process of the computer gets no signals.
use super::*;
use rustix::process::{Pid, Signal, kill_process};

pub const KIND: Kind = Kind("org.kde.ksysguard.processlisthelper", "ksysguardprocesslist_helper", "processes", &[], &[]);
const ACTIONS: [&str; 5] = ["sendsignal", "renice", "changeioscheduler", "changecpuscheduler", "applyscheduling"];
const SIGNALS: [i32; 8] = [1, 2, 9, 10, 12, 15, 18, 19];
const THREADS: &str = "import threading, time\nfor _ in range(3): threading.Thread(target=time.sleep, args=(600,), daemon=True).start()\nprint(flush=True)\ntime.sleep(600)";

struct Victim(Child);

impl Drop for Victim {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Victim {
    fn new(kind: &str) -> Result<Self> {
        let mut command = match kind {
            "threads" => Command::new("python3"),
            "somebody" => Command::new("setpriv"),
            _ => Command::new("sleep"),
        };
        match kind {
            "threads" => command.args(["-ISc", THREADS]).stdout(Stdio::piped()),
            "somebody" => command.args(["--reuid", "1000", "--regid", "1000", "--clear-groups", "sleep", "600"]),
            "zombie" => command.arg("0"),
            _ => command.arg("600"),
        };
        let mut victim = Self(command.stdin(Stdio::null()).spawn()?);
        match kind {
            "threads" => _ = std::io::Read::read(victim.0.stdout.as_mut().context("no output")?, &mut [0])?,
            "somebody" => until("sleep runs", || (fs::read_to_string(format!("/proc/{}/comm", victim.pid())).ok()? == "sleep\n").then_some(()))?,
            "zombie" => until("it has ended", || (victim.stat()?.0 == 'Z').then_some(()))?,
            "stopped" => {
                kill_process(Pid::from_child(&victim.0), Signal::STOP)?;
                until("it has stopped", || (victim.stat()?.0 == 'T').then_some(()))?;
            }
            "gone" => {
                victim.0.kill()?;
                victim.0.wait()?;
            }
            _ => {}
        }
        Ok(victim)
    }

    fn pid(&self) -> i32 { self.0.id().cast_signed() }

    /// Its state, and all that comes after that
    fn stat(&self) -> Option<(char, String)> {
        let text = fs::read_to_string(format!("/proc/{}/stat", self.pid())).ok()?;
        let rest = text.rsplit_once(") ")?.1.trim_end();
        Some((rest.chars().next()?, rest.into()))
    }

    fn threads(&self) -> Vec<String> {
        let mut all: Vec<_> = fs::read_dir(format!("/proc/{}/task", self.pid())).into_iter().flatten().flatten().map(|t| t.path().display().to_string()).collect();
        all.sort_by_key(|t| (t.len(), t.clone()));
        all
    }

    /// How it is, once it has done what signals want from it: how it ended, or its state and all its threads
    fn look(&self) -> Result<String> {
        let is_calm = |thread: &String| {
            let status = fs::read_to_string(format!("{thread}/status")).unwrap_or_default();
            let line = |key: &str| status.lines().find_map(|l| Some(l.strip_prefix(key)?.trim())).unwrap_or_default().to_owned();
            // While it ends, it can sleep for a moment. The ninth number says so (PF_EXITING).
            let ends = fs::read_to_string(format!("{thread}/stat")).ok().and_then(|s| s.rsplit_once(") ")?.1.split(' ').nth(6)?.parse::<u32>().ok()).is_none_or(|flags| flags & 4 != 0);
            // One that is stopped does nothing about most signals until it goes on.
            line("State:").starts_with('T') || !ends && line("State:").starts_with('S') && ["SigPnd:", "ShdPnd:"].iter().all(|k| line(k).trim_matches('0').is_empty())
        };
        until("it has heard the signal", || (self.stat().is_none_or(|s| s.0 == 'Z') || self.threads().iter().all(is_calm)).then_some(()))?;
        let Some((state, rest)) = self.stat() else { return Ok("gone".into()) };
        if state == 'Z' {
            // Nobody has asked for it yet, so it says how it has ended.
            return Ok(format!("ended with {}", rest.rsplit(' ').next().unwrap_or_default()));
        }
        let all: Vec<String> = self.threads().iter().filter_map(|t| {
            let text = fs::read_to_string(format!("{t}/stat")).ok()?;
            let fields: Vec<_> = text.rsplit_once(") ")?.1.split(' ').collect();
            // Safety: only numbers.
            let disk = unsafe { libc::syscall(libc::SYS_ioprio_get, 1, t.rsplit('/').next()?.parse::<i32>().ok()?) };
            Some(format!("{} nice {} scheduler {} {} disk {disk:x}", fields[0], fields[16], fields[38], fields[37]))
        }).collect();
        Ok(all.join(", "))
    }
}

const VICTIMS: [&str; 7] = ["plain", "plain", "threads", "somebody", "stopped", "zombie", "gone"];

/// The numbers of the victims come later: each side has its own.
type Task = (String, Arguments, Vec<Option<usize>>);

fn task(r: &mut Random) -> Task {
    let what = r.one(&["sendsignal", "sendsignal", "renice", "changeioscheduler", "changecpuscheduler", "applyscheduling", "applyscheduling"]);
    let mut all: Arguments = Vec::new();
    let mut add = |r: &mut Random, name: &str, of: &[i32]| {
        // Now and then something is missing or has another type.
        match r.below(40) {
            0 => {}
            1 => all.push(with(name, Argument::Text("x".into()))),
            _ => all.push(with(name, Argument::Number(r.one(of)))),
        }
    };
    if what == "sendsignal" {
        let odd = r.below(8) == 0;
        add(r, "signal", if odd { &[0, 3, 11, 13, 17, 34, 64, 65, -1, 1000] } else { &SIGNALS });
    }
    if what == "renice" || (what == "applyscheduling" && r.below(3) != 0) {
        add(r, "nicevalue", &[0, 1, 5, 7, 10, 15, 19, 19, -5, 20, 100, -21]);
    }
    if what == "changecpuscheduler" || (what == "applyscheduling" && r.below(3) != 0) {
        add(r, "cpuScheduler", &[0, 0, 3, 3, 4, 4, 1, 2, 5, -1, 9]);
        add(r, "cpuSchedulerPriority", &[0, 0, 1, 50, 99, 100, -1]);
    }
    if what == "changeioscheduler" || (what == "applyscheduling" && r.below(3) != 0) {
        add(r, "ioScheduler", &[0, 2, 2, 2, 3, 3, 1, 4, 8, -1]);
        add(r, "ioSchedulerPriority", &[0, 0, 1, 4, 7, 7, 8, 9000, -1]);
    }
    let count = r.below(5) as i32;
    let list: Vec<Option<usize>> = (0..count).map(|_| (r.below(25) != 0).then(|| r.below(VICTIMS.len() as u64) as usize)).collect();
    let says = match r.below(30) {
        0 => count + 1,
        1 => -1,
        _ => count,
    };
    if r.below(40) != 0 {
        all.push(with("pidcount", Argument::Number(says)));
    }
    let name = match r.below(30) {
        0 => "setAffinity".into(),
        1 => "nothing".into(),
        2 => "sendsignal.more".into(),
        _ => what.to_owned(),
    };
    (name, all, list)
}

/// Whether ours has to say no, by what KDE's programs offer. Written down here once more, not taken from ours.
fn is_wrong((action, arguments, list): &Task) -> bool {
    let number = |name: &str| arguments.iter().find(|(n, _)| n == name).map(|(_, a)| if let Argument::Number(n) = a { Ok(*n) } else { Err(()) });
    let is_odd = |names: &[&str]| names.iter().any(|n| matches!(number(n), Some(Err(()))));
    let pair = |a: &str, b: &str| number(a).zip(number(b)).and_then(|(a, b)| a.ok().zip(b.ok()));
    let is_missing = |names: &[&str]| names.iter().any(|n| number(n).is_none());
    let nice = number("nicevalue").is_some_and(|n| n.is_ok_and(|n| !(-20..=19).contains(&n)));
    let cpu = pair("cpuScheduler", "cpuSchedulerPriority").is_some_and(|(kind, p)| !(0..=4).contains(&kind) || (matches!(kind, 1 | 2) && !(1..=99).contains(&p)));
    let io = pair("ioScheduler", "ioSchedulerPriority").is_some_and(|(class, p)| !(0..=3).contains(&class) || !(0..=7).contains(&p));
    let what = match &**action {
        "sendsignal" => is_missing(&["signal"]) || number("signal").is_some_and(|n| n.is_ok_and(|n| !SIGNALS.contains(&n))),
        "renice" => is_missing(&["nicevalue"]) || nice,
        "changecpuscheduler" => is_missing(&["cpuScheduler", "cpuSchedulerPriority"]) || cpu,
        "changeioscheduler" => is_missing(&["ioScheduler", "ioSchedulerPriority"]) || io,
        _ => nice || cpu || io,
    };
    let count = number("pidcount").and_then(Result::ok);
    what || is_odd(&["signal", "nicevalue", "cpuScheduler", "cpuSchedulerPriority", "ioScheduler", "ioSchedulerPriority", "pidcount"])
        || count.is_none_or(|c| c != list.len() as i32) || list.contains(&None)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_processes() -> Result<()> {
    let sides = Side::both(KIND)?;
    let mut r = Random(4711);
    let (mut same, mut refused, mut opposite, mut fine) = (0, 0, 0, 0);
    for round in 0..300 {
        let tasks: Vec<Task> = (0..5).map(|_| task(&mut r)).collect();
        let mut stories = Vec::new();
        for side in &sides {
            let _helper = side.start()?;
            let victims = VICTIMS.iter().map(|k| Victim::new(k)).collect::<Result<Vec<_>>>()?;
            let mut now = victims.iter().map(Victim::look).collect::<Result<Vec<_>>>()?;
            let mut ears = ears(&side.bus)?;
            let mut story = Vec::new();
            for (action, arguments, list) in &tasks {
                let numbers = list.iter().enumerate().map(|(i, v)| with(&format!("pid{i}"), Argument::Number(v.map_or(-1, |v| victims[v].pid()))));
                let mut reply = side.call(&KIND.action(action), &arguments.iter().cloned().chain(numbers).collect::<Vec<_>>())?;
                for (i, v) in victims.iter().enumerate() {
                    reply.why = reply.why.replace(&v.pid().to_string(), &format!("<{i}>"));
                }
                let signals: Vec<_> = heard(&side.bus, &mut ears)?.into_iter().map(|(kind, action, _)| (kind, action)).collect();
                let before = std::mem::replace(&mut now, victims.iter().map(Victim::look).collect::<Result<Vec<_>>>()?);
                story.push((reply, signals, side.asked(), before, now.clone()));
            }
            stories.push(story);
        }
        for (i, task) in tasks.iter().enumerate() {
            let (theirs, ours) = (&stories[0][i], &stories[1][i]);
            let say = || format!("round {round}, {task:?} of {tasks:?}:\n{theirs:#?}\ninstead\n{ours:#?}");
            ensure!(theirs.1 == ours.1, "other signals: {}", say());
            if !ACTIONS.contains(&&*task.0) {
                // KDE's could do this one, but polkit doesn't know it, and KDE's own library calls it something else.
                ensure!(ours.0.error == 2 && ours.2.is_empty() && ours.3 == ours.4 && (task.0 == "setAffinity" || theirs.0 == ours.0), "{}", say());
                refused += 1;
                if theirs.4 == ours.4 { continue } else { break }
            }
            if is_wrong(task) {
                ensure!(ours.0.from == 1 && matches!(ours.0.error, 1 | 2) && ours.2.is_empty() && ours.3 == ours.4, "not refused: {}", say());
                refused += 1;
                // KDE's has changed something. From here on, they are different.
                if theirs.4 == ours.4 { continue } else { break }
            }
            ensure!(theirs.2 == ours.2 && theirs.4 == ours.4, "{}", say());
            match &*task.0 {
                "sendsignal" | "applyscheduling" => {
                    ensure!(theirs.0.is_fine() == ours.0.is_fine() && (task.0 == "applyscheduling" || theirs.0.why == ours.0.why), "{}", say());
                    // KDE's library takes 0 for a success.
                    ensure!(ours.0.is_fine() || (theirs.0.error, ours.0.error) == (0, -1), "{}", say());
                }
                // KDE's only says that it worked if nothing did.
                _ => {
                    ensure!(task.2.is_empty() || !(theirs.0.is_fine() && ours.0.is_fine()), "{}", say());
                    ensure!(task.2.len() != 1 || theirs.0.is_fine() != ours.0.is_fine(), "{}", say());
                    opposite += 1;
                }
            }
            same += 1;
            fine += usize::from(ours.0.is_fine());
        }
    }
    println!("{same} actions did the same, {fine} of them worked, 0 differ; ours refused {refused} others; KDE's says the opposite of what happened for {opposite}");
    ensure!(same > 500 && fine > 200 && refused > 100, "that's not enough");
    Ok(())
}

/// Somebody types the password, and meanwhile the program ends and another one gets its number.
#[test]
#[ignore = "needs KDE's program"]
fn another_with_the_same_number() -> Result<()> {
    let mut ends = Vec::new();
    for side in Side::both(KIND)? {
        let _helper = side.start()?;
        let mut old = Victim::new("plain")?;
        let pid = old.pid();
        side.waits.store(true, Ordering::Relaxed);
        let arguments = [with("signal", Argument::Number(9)), with("pidcount", Argument::Number(1)), with("pid0", Argument::Number(pid))];
        let (reply, new) = thread::scope(|s| {
            let call = s.spawn(|| side.call(&KIND.action("sendsignal"), &arguments));
            until("a question", || (!side.log.lock().unwrap().is_empty()).then_some(()))?;
            // A hundredth of a second later at least: Linux doesn't write down more.
            thread::sleep(Duration::from_millis(50));
            old.0.kill()?;
            old.0.wait()?;
            let mut new = None;
            for _ in 0..200 {
                fs::write("/proc/sys/kernel/ns_last_pid", (pid - 1).to_string())?;
                let other = Victim::new("plain")?;
                if other.pid() == pid {
                    new = Some(other);
                    break;
                }
            }
            side.waits.store(false, Ordering::Relaxed);
            Ok::<_, anyhow::Error>((call.join().expect("a call")?, new.context("the number doesn't come back")?))
        })?;
        ends.push((reply.is_fine(), new.look()?.starts_with("ended")));
    }
    ensure!(ends == [(true, true), (false, false)], "{ends:?}");
    println!("KDE's ended the program that got the number of the old one. Ours did not.");
    Ok(())
}

/// In a space of numbers of their own, where the helper is the first process and two others have nothing to do with it.
#[test]
#[ignore = "needs KDE's program"]
fn everybody() -> Result<()> {
    let mut left = Vec::new();
    for side in Side::both(KIND)? {
        let file = side.world.folder.join("left");
        let script = format!("sleep 600 & a=$!; sleep 600 & b=$!; (while [ ! -e {0}.go ]; do sleep 0.05; done; jobs=; for p in $a $b; do kill -0 $p 2>/dev/null && jobs=x$jobs; done; echo $jobs > {0}.new; mv {0}.new {0}; sleep 600) & exec {1}", file.display(), KIND.program(side.who));
        // The one that looks ends with the others if they get the signal.
        let mut command = side.world.command("unshare --pid --fork --kill-child --mount-proc bash -c");
        command.arg(script);
        let _helper = side.run(command)?;
        for all in [Argument::Whole(u32::MAX), Argument::Long(i64::from(u32::MAX))] {
            let reply = side.call(&KIND.action("sendsignal"), &[with("signal", Argument::Number(9)), with("pidcount", Argument::Number(1)), with("pid0", all)])?;
            ensure!(reply.is_fine() == (side.who == 0) || side.who == 0, "{reply:?}");
        }
        fs::write(file.with_extension("go"), "")?;
        let start = Instant::now();
        while !file.exists() && start.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(20));
        }
        left.push(fs::read_to_string(&file).unwrap_or_default().trim().to_owned());
    }
    ensure!(left == ["", "xx"], "{left:?}");
    println!("The process number 4294967295: KDE's ended everybody, ours nobody.");
    Ok(())
}

/// Whoever has asked goes away before the password is there.
#[test]
#[ignore = "needs KDE's program"]
fn gone_before_the_answer() -> Result<()> {
    let mut ends = Vec::new();
    for side in Side::both(KIND)? {
        let _helper = side.start()?;
        let victim = Victim::new("plain")?;
        side.waits.store(true, Ordering::Relaxed);
        let caller = side.world.system.connect()?;
        let arguments = pack(&[with("signal", Argument::Number(9)), with("pidcount", Argument::Number(1)), with("pid0", Argument::Number(victim.pid()))]);
        let what = (KIND.action("sendsignal"), b"".as_slice(), HashMap::<&str, Value>::new(), arguments, HashMap::<&str, Fd>::new());
        let message = zbus::Message::method_call("/", "performAction")?.destination(KIND.0)?.interface("org.kde.kf6auth")?.build(&what)?;
        caller.send(&message)?;
        until("a question", || (!side.log.lock().unwrap().is_empty()).then_some(()))?;
        caller.close()?;
        thread::sleep(Duration::from_millis(500));
        let is_cancelled = side.asked().contains(&"cancelled".to_owned());
        side.waits.store(false, Ordering::Relaxed);
        thread::sleep(Duration::from_millis(500));
        ends.push((is_cancelled, victim.look()?.starts_with("ended")));
        // It is ready for somebody else.
        ensure!(side.call(&KIND.action("applyscheduling"), &[with("pidcount", Argument::Number(0))])?.is_fine(), "busy");
    }
    ensure!(ends == [(false, true), (true, false)], "{ends:?}");
    Ok(())
}

/// KDE's own library calls both, as a user who may not do that.
#[test]
#[ignore = "needs KDE's program"]
fn the_real_caller() -> Result<()> {
    let mut stories = Vec::new();
    for side in Side::both(KIND)? {
        let _helper = side.start()?;
        let (mut story, mut asked) = (Vec::new(), 0);
        for call in ["sendSignal([PID], 15)", "setPriority([PID], 7)", "setCpuScheduler([PID], 3, 0)", "setIoScheduler([PID], 3, 0)", "applyScheduling([PID], 9, 4, 0, 2, 6)", "sendSignal([PID, 1], 1)"] {
            // Ours doesn't even ask about the last one.
            asked = side.log.lock().unwrap().len();
            let victim = Victim::new("threads")?;
            let file = side.world.folder.join("home/call.qml");
            let call = call.replace("PID", &victim.pid().to_string());
            fs::write(&file, format!("import QtQml\nimport org.kde.ksysguard.process\nQtObject {{\n property var c: ProcessController {{}}\n Component.onCompleted: {{ console.log(\"result\", c.{call}); Qt.exit(0) }}\n}}\n"))?;
            let mut command = side.world.command("setpriv --reuid 1000 --regid 1000 --clear-groups timeout 20 qml6 -platform offscreen");
            let out = command.arg(&file).env_remove("LD_PRELOAD").env("HOME", "/tmp").env("XDG_CONFIG_HOME", "/tmp/client").env("QT_LOGGING_RULES", "kf.auth*=true").output()?;
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            if !said.contains("result 1") {
                println!("{} {call}: {said}{}", WHO[side.who], side.world.read("log").unwrap_or_default());
            }
            let result = said.lines().find_map(|l| l.split_once("result ")).with_context(|| said.clone())?.1.trim().to_owned();
            story.push(format!("{result}: {}", victim.look()?));
        }
        story.extend(side.asked().into_iter().take(asked).map(|a| a.replace(|c: char| c.is_ascii_digit(), "")));
        stories.push(story);
    }
    // That one wants a signal for the first process as well.
    let last = [stories[0].remove(5), stories[1].remove(5)];
    println!("{:#?}\nand with the first process among them {last:?}", stories[1]);
    ensure!(stories[0] == stories[1] && last[0].contains("ended") && !last[1].contains("ended"), "{stories:#?}");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> { cost_of(KIND, "sendsignal", &[with("signal", Argument::Number(15)), with("pidcount", Argument::Number(0))]) }
