// SPDX-FileCopyrightText: 2007, 2009 John Tapsell <john.tapsell@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Ends, stops and slows down processes of other users, for the system monitor and for the question about a program that
//! doesn't answer. A number of a process can belong to another one a moment later, and people take their time to type a
//! password. So each one is remembered with the time when it started, before anybody is asked.
use crate::host::{Failure, Kind, Request, Work};
use rustix::fd::OwnedFd;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal, setpriority_process};
use saphirre_kde::qt::{Map, Value};
use std::fs;
use std::io;
use std::ops::RangeInclusive;

pub const KIND: Kind = Kind {
    name: "org.kde.ksysguard.processlisthelper",
    actions: &["sendsignal", "renice", "changeioscheduler", "changecpuscheduler", "applyscheduling"],
    prepare,
};

/// More than anybody picks from a list.
const MOST: i32 = 10_000;
/// KDE's numbers for what went wrong
const INVALID_PROCESS: i32 = 1;
const INVALID_ARGUMENT: i32 = 2;
/// What KDE's programs offer
const SIGNALS: [Signal; 8] = [Signal::HUP, Signal::INT, Signal::KILL, Signal::USR1, Signal::USR2, Signal::TERM, Signal::CONT, Signal::STOP];
/// In KDE's order. Whether there are priorities among them: a process with one of those runs before all others.
const SCHEDULERS: [(i32, bool); 5] = [(libc::SCHED_OTHER, false), (libc::SCHED_FIFO, true), (libc::SCHED_RR, true), (libc::SCHED_BATCH, false), (libc::SCHED_IDLE, false)];
const NICE: RangeInclusive<i32> = -20..=19;
const URGENCY: RangeInclusive<i32> = 1..=99;
/// Linux's numbers: none, before all others, like most, and only when nobody else needs the disk
const DISK_CLASSES: RangeInclusive<i32> = 0..=3;
const DISK_LEVELS: RangeInclusive<i32> = 0..=7;
const DISK_CLASS_SHIFT: i32 = 13;
const ONE_PROCESS: libc::c_int = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Signal(Signal),
    Nice(i32),
    /// Linux's number of the scheduler, and the priority there
    Processor(i32, i32),
    /// Class and level in one
    Disk(i32),
}

#[derive(Debug, PartialEq)]
struct Process {
    pid: Pid,
    /// In ticks since the computer has started. Nothing if there is no such process.
    born: Option<u64>,
}

/// When a process has started. Its name comes before that, and can have anything in it.
fn started(stat: &[u8]) -> Option<u64> {
    let after = stat.get(stat.iter().rposition(|b| *b == b')')? + 1..)?;
    str::from_utf8(after).ok()?.split_ascii_whitespace().nth(19)?.parse().ok()
}

fn born(pid: Pid) -> Option<u64> { started(&fs::read(format!("/proc/{pid}/stat")).ok()?) }

impl Process {
    /// The one that was there before the question. While somebody holds it, it stays the same.
    fn hold(&self) -> io::Result<OwnedFd> {
        let held = pidfd_open(self.pid, PidfdFlags::empty())?;
        if self.born.is_some() && born(self.pid) == self.born { Ok(held) } else { Err(io::ErrorKind::NotFound.into()) }
    }

    /// All threads that there are. Linux gives none of their numbers to anybody else before it has used up all others, so
    /// one that ends in this moment isn't mistaken.
    fn threads(&self) -> io::Result<Vec<Pid>> {
        Ok(fs::read_dir(format!("/proc/{}/task", self.pid))?.flatten().filter_map(|t| Pid::from_raw(t.file_name().to_str()?.parse().ok()?)).collect())
    }

    fn each_thread(&self, change: impl Fn(Pid) -> io::Result<()>) -> io::Result<()> {
        for thread in self.threads()? {
            match change(thread) {
                Err(e) if e.raw_os_error() == Some(libc::ESRCH) && thread != self.pid => {}
                result => result?,
            }
        }
        Ok(())
    }

    fn apply(&self, change: Change) -> io::Result<()> {
        let held = self.hold()?;
        match change {
            Change::Signal(signal) => Ok(pidfd_send_signal(held, signal)?),
            Change::Nice(nice) => self.each_thread(|t| Ok(setpriority_process(Some(t), nice)?)),
            Change::Processor(scheduler, priority) => self.each_thread(|t| {
                // Safety: Linux only reads these numbers.
                let result = unsafe { libc::sched_setscheduler(t.as_raw_nonzero().get(), scheduler, &libc::sched_param { sched_priority: priority }) };
                if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
            }),
            // Only the first thread, as with KDE's and with ionice.
            Change::Disk(value) => {
                // Safety: these are only numbers.
                let result = unsafe { libc::syscall(libc::SYS_ioprio_set, ONE_PROCESS, self.pid.as_raw_nonzero().get(), value) };
                if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
            }
        }
    }
}

fn wrong(why: &str) -> Failure { Failure(INVALID_ARGUMENT, Some(why.into())) }

/// Nothing if it isn't there. What isn't a number is wrong.
fn number(arguments: &Map, name: &str) -> Result<Option<i32>, Failure> {
    match arguments.get(name) {
        None => Ok(None),
        Some(Value::Number(n)) => Ok(Some(*n)),
        Some(_) => Err(wrong(&format!("{name} is not a number"))),
    }
}

fn within(what: &str, n: i32, range: RangeInclusive<i32>) -> Result<i32, Failure> {
    if range.contains(&n) { Ok(n) } else { Err(wrong(&format!("There is no {what} {n}"))) }
}

fn processor(kind: i32, priority: i32) -> Result<Change, Failure> {
    let (scheduler, has_priorities) = usize::try_from(kind).ok().and_then(|k| SCHEDULERS.get(k)).ok_or_else(|| wrong(&format!("There is no scheduler {kind}")))?;
    Ok(Change::Processor(*scheduler, if *has_priorities { within("priority", priority, URGENCY)? } else { 0 }))
}

fn disk(class: i32, level: i32) -> Result<Change, Failure> {
    Ok(Change::Disk(within("class", class, DISK_CLASSES)? << DISK_CLASS_SHIFT | within("level", level, DISK_LEVELS)?))
}

/// What to do, all of it checked
fn changes(action: &str, arguments: &Map) -> Result<Vec<Change>, Failure> {
    let pair = |names: [&str; 2]| Ok::<_, Failure>(number(arguments, names[0])?.zip(number(arguments, names[1])?));
    let nice = || number(arguments, "nicevalue")?.map(|n| within("priority", n, NICE).map(Change::Nice)).transpose();
    let cpu = || pair(["cpuScheduler", "cpuSchedulerPriority"])?.map(|(kind, priority)| processor(kind, priority)).transpose();
    let io = || pair(["ioScheduler", "ioSchedulerPriority"])?.map(|(class, level)| disk(class, level)).transpose();
    let only = |change: Option<Change>| Ok(vec![change.ok_or_else(|| wrong("Something is missing"))?]);
    match action {
        "sendsignal" => {
            // KDE's number for this one
            let Some(n) = number(arguments, "signal")? else { return Err(Failure(INVALID_PROCESS, Some("Internal error - no signal parameter was passed to the helper".into()))) };
            only(Some(Change::Signal(SIGNALS.into_iter().find(|s| s.as_raw() == n).ok_or_else(|| wrong(&format!("Nobody may send the signal {n}")))?)))
        }
        "renice" => only(nice()?),
        "changecpuscheduler" => only(cpu()?),
        "changeioscheduler" => only(io()?),
        _ => Ok([nice()?, cpu()?, io()?].into_iter().flatten().collect()),
    }
}

fn processes(arguments: &Map) -> Result<Vec<Process>, Failure> {
    let count = number(arguments, "pidcount")?.ok_or_else(|| wrong("Internal error - no pidcount parameter was passed to the helper"))?;
    (0..within("number of processes such as", count, 0..=MOST)?).map(|i| {
        // KDE's cuts large numbers to the size of Linux's, where a negative one means many processes or all.
        let pid = number(arguments, &format!("pid{i}"))?.filter(|p| *p > 0).and_then(Pid::from_raw);
        let pid = pid.ok_or_else(|| Failure(INVALID_PROCESS, Some(format!("There is no process number {i} in the list"))))?;
        Ok(Process { pid, born: born(pid) })
    }).collect()
}

fn prepare(Request { action, arguments, .. }: Request) -> Result<Work, Failure> {
    let changes = changes(action, &arguments)?;
    let processes = processes(&arguments)?;
    // Every signal means something else to the first process: one of them restarts the computer.
    if matches!(changes[..], [Change::Signal(_)]) && processes.iter().any(|p| p.pid == Pid::INIT) {
        return Err(Failure(INVALID_PROCESS, Some("Nobody may send signals to the first process".into())));
    }
    let what = if action == "sendsignal" { "Could not send signal to: " } else { "Could not change: " };
    Ok(Box::new(move || {
        let mut left = Vec::new();
        for process in processes {
            // All of them, also if one doesn't work.
            let failed = changes.iter().filter_map(|c| process.apply(*c).err()).inspect(|e| eprintln!("process {}: {e}", process.pid)).count();
            if failed != 0 {
                left.push(process.pid.to_string());
            }
        }
        if left.is_empty() { Ok(()) } else { Err(Failure(-1, Some(format!("{what}{}", left.join(", "))))) }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::process::{Child, Command};

    fn map(all: &[(&str, i32)]) -> Map { all.iter().map(|(name, n)| ((*name).into(), Value::Number(*n))).collect() }

    /// Ends with the test.
    struct Sleeper(Child);

    impl Sleeper {
        fn new() -> Self { Self(Command::new("sleep").arg("60").spawn().unwrap()) }
        fn pid(&self) -> Pid { Pid::from_child(&self.0) }
    }

    impl Drop for Sleeper {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn names_with_anything_in_them() {
        let rest = "S 1 1 1 0 -1 4194560 1 0 0 0 0 0 0 0 20 0 1 0 4711 0 0";
        for name in ["sleep", "a) S 1 (b", "\n) ", ""] {
            assert_eq!(started(format!("12 ({name}) {rest}").as_bytes()), Some(4711), "{name}");
        }
        assert_eq!(started(b"12 (\xff\xfe) S 1 1 1 0 -1 4194560 1 0 0 0 0 0 0 0 20 0 1 0 4711"), Some(4711));
        for broken in ["", ")", "12 (a", "12 (a) S 1 2", "12 (a) S 1 1 1 0 -1 4194560 1 0 0 0 0 0 0 0 20 0 1 0 -1"] {
            assert_eq!(started(broken.as_bytes()), None, "{broken}");
        }
    }

    #[test]
    fn only_what_is_offered() {
        let signal = |n| changes("sendsignal", &map(&[("signal", n)]));
        let fine: Vec<i32> = (-1000..1000).filter(|n| signal(*n).is_ok()).collect();
        assert_eq!(fine, [1, 2, 9, 10, 12, 15, 18, 19]);
        let nice: Vec<i32> = (-1000..1000).filter(|n| changes("renice", &map(&[("nicevalue", *n)])).is_ok()).collect();
        assert_eq!((nice[0], nice[nice.len() - 1], nice.len()), (-20, 19, 40));
        let cpu = |kind, priority| changes("changecpuscheduler", &map(&[("cpuScheduler", kind), ("cpuSchedulerPriority", priority)])).ok().map(|c| c[0]);
        assert_eq!([cpu(0, 5), cpu(3, 0), cpu(4, -1)], [libc::SCHED_OTHER, libc::SCHED_BATCH, libc::SCHED_IDLE].map(|s| Some(Change::Processor(s, 0))));
        assert_eq!([cpu(1, 99), cpu(2, 1)], [Some(Change::Processor(libc::SCHED_FIFO, 99)), Some(Change::Processor(libc::SCHED_RR, 1))]);
        assert_eq!([cpu(1, 0), cpu(1, 100), cpu(5, 0), cpu(-1, 0), cpu(i32::MAX, 0)], [None; 5]);
        let io = |class, level| changes("changeioscheduler", &map(&[("ioScheduler", class), ("ioSchedulerPriority", level)])).ok().map(|c| c[0]);
        assert_eq!([io(1, 0), io(2, 7), io(3, 0)], [0x2000, 0x4007, 0x6000].map(|v| Some(Change::Disk(v))));
        assert_eq!([io(4, 0), io(2, 8), io(-1, 0), io(2, -1), io(1 << 20, 0)], [None; 5]);
    }

    #[test]
    fn what_is_missing() {
        for action in ["sendsignal", "renice", "changecpuscheduler", "changeioscheduler"] {
            assert!(changes(action, &Map::new()).is_err(), "{action}");
        }
        assert_eq!(changes("applyscheduling", &Map::new()), Ok(Vec::new()));
        assert_eq!(changes("applyscheduling", &map(&[("cpuScheduler", 1), ("nicevalue", 3)])), Ok(vec![Change::Nice(3)]));
        assert!(changes("applyscheduling", &map(&[("nicevalue", 20)])).is_err());
        let text = Map::from([("signal".into(), Value::Text("9".into()))]);
        assert!(changes("sendsignal", &text).is_err());
    }

    #[test]
    fn lists_of_any_length() {
        let list = |all: &[(&str, i32)]| processes(&map(all)).map(|l| l.len()).map_err(|f| f.0);
        assert_eq!(list(&[("pidcount", 0)]), Ok(0));
        assert_eq!(list(&[("pidcount", 2), ("pid0", 1), ("pid1", 1), ("pid2", -1)]), Ok(2));
        assert_eq!(list(&[]), Err(INVALID_ARGUMENT));
        for count in [-1, i32::MIN, MOST + 1, i32::MAX] {
            assert_eq!(list(&[("pidcount", count), ("pid0", 1)]), Err(INVALID_ARGUMENT), "{count}");
        }
        for pid in [0, -1, i32::MIN] {
            assert_eq!(list(&[("pidcount", 1), ("pid0", pid)]), Err(INVALID_PROCESS), "{pid}");
        }
        assert_eq!(list(&[("pidcount", 2), ("pid0", 1)]), Err(INVALID_PROCESS));
    }

    #[test]
    fn nobody_signals_the_first_process() {
        let try_it = |action, all: &[(&str, i32)]| prepare(Request { who: 0, action, arguments: map(all), files: HashMap::new() });
        assert!(try_it("sendsignal", &[("signal", 2), ("pidcount", 2), ("pid0", i32::MAX), ("pid1", 1)]).is_err());
        assert!(try_it("applyscheduling", &[("pidcount", 1), ("pid0", 1)]).is_ok());
    }

    /// Somebody types a password while the process ends and another one gets its number.
    #[test]
    fn another_with_the_same_number() {
        let mut one = Sleeper::new();
        let pid = one.pid();
        let now = born(pid);
        assert!(now.is_some());
        let before = Process { pid, born: now.map(|b| b - 1) };
        assert_eq!(before.apply(Change::Signal(Signal::KILL)).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(before.apply(Change::Nice(5)).is_err());
        // There was none when the question came.
        assert!(Process { pid, born: None }.apply(Change::Signal(Signal::KILL)).is_err());
        assert!(one.0.try_wait().unwrap().is_none());
        assert!(Process { pid, born: now }.apply(Change::Signal(Signal::KILL)).is_ok());
        assert!(!one.0.wait().unwrap().success());
        assert!(Process { pid, born: now }.apply(Change::Signal(Signal::KILL)).is_err());
    }

    #[test]
    fn all_of_the_list() {
        let (mut gone, one, two) = (Sleeper::new(), Sleeper::new(), Sleeper::new());
        let raw = |s: &Sleeper| s.pid().as_raw_nonzero().get();
        // Without rights nobody may make a process more urgent, so the test asks for less than the tests themselves have,
        // which matters when they run under nice.
        let calm = (rustix::process::getpriority_process(None).unwrap() + 2).clamp(7, 19);
        let arguments = map(&[("nicevalue", calm), ("pidcount", 3), ("pid0", raw(&one)), ("pid1", raw(&gone)), ("pid2", raw(&two))]);
        let work = prepare(Request { who: 0, action: "applyscheduling", arguments, files: HashMap::new() }).unwrap();
        let _ = gone.0.kill();
        let _ = gone.0.wait();
        assert_eq!(work(), Err(Failure(-1, Some(format!("Could not change: {}", raw(&gone))))));
        for s in [&one, &two] {
            assert_eq!(rustix::process::getpriority_process(Some(s.pid())).unwrap(), calm);
        }
    }
}
