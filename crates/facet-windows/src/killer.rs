// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2023 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2024, 2026 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT AND GPL-3.0-or-later

//! A program doesn't answer any more. Whoever wants to close its window can end it, or wait.
use crate::ask::{Ask, Button, Paragraph};
use crate::words::Words;
use anyhow::Result;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fd::OwnedFd;
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use saphirre_kde::menu;
use saphirre_kde::text::{Texts, fill};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs};

pub const NAME: &str = "kwin_killer_helper";
pub const OPTIONS: [&str; 6] = ["pid", "hostname", "windowname", "applicationname", "wid", "timestamp"];
/// A program that is told to abort can say why it hangs, and systemd keeps a picture of it for whoever mends it.
const PATIENCE: Duration = Duration::from_secs(4);
/// Runs something on another computer. Few people have it.
const XON: &str = "xon";
const ONE: &str = "<para><application>%1</application> is not responding. Do you want to terminate this application?</para>\
    <para><emphasis strong='true'>Terminating this application will close all of its windows. Any unsaved data will be lost.</emphasis></para>";
const WINDOW: &str = "<para>\"%1\" of <application>%2</application> is not responding. Do you want to terminate this application?</para>\
    <para><emphasis strong='true'>Terminating this application will close all of its windows. Any unsaved data will be lost.</emphasis></para>";

pub struct Program {
    pub pid: Pid,
    /// This one, and not another that gets the same number later. Nothing if it's gone already.
    process: Option<OwnedFd>,
    /// If it runs on another computer
    host: Option<String>,
    /// Where KDE's program for reports about crashes looks
    reports: PathBuf,
}

#[derive(Debug, PartialEq)]
pub enum End {
    Done,
    /// It belongs to somebody else.
    NotAllowed,
    /// It's on another computer, and nothing here can tell that one.
    NotReached,
}

/// The name of the file that runs, as KDE's program for reports about crashes knows it
fn file(pid: Pid) -> Option<String> {
    let path = fs::canonicalize(format!("/proc/{pid}/exe")).ok()?;
    let name = path.file_name()?.to_string_lossy().split('.').next()?.to_owned();
    (!name.is_empty()).then_some(name)
}

/// This file says that the program hasn't crashed by itself.
fn report(pid: Pid, folder: &Path) -> Result<()> {
    // Nobody can see what other users' programs are.
    let Some(name) = file(pid) else { return Ok(()) };
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?.trim().replace('-', "");
    fs::create_dir_all(folder)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    fs::File::create_new(folder.join(format!("{name}.{boot}.{pid}.{now}.json")))?;
    Ok(())
}

fn is_gone(process: &OwnedFd, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    loop {
        let rest = Timespec::try_from(end.saturating_duration_since(Instant::now())).ok();
        match poll(&mut [PollFd::new(process, PollFlags::IN)], rest.as_ref()) {
            Err(Errno::INTR) => {}
            result => return result.is_ok_and(|n| n > 0),
        }
    }
}

/// It goes on without us.
fn far(xon: &str, host: &str, pid: Pid) -> End {
    match Command::new(xon).args([host, "kill", &pid.to_string()]).stdin(Stdio::null()).process_group(0).spawn() {
        Ok(_) => End::Done,
        Err(e) => {
            eprintln!("{NAME}: can't reach {host}: {e}");
            End::NotReached
        }
    }
}

/// Why nobody has heard that the program should end
pub fn not_reached() -> String { fill(&Texts::load("kio6").get("", "Could not start process %1."), &[XON]) }

impl Program {
    pub fn new(words: &Words) -> Option<Self> {
        let pid = words.get("pid")?.parse().ok().filter(|p| *p > 0).and_then(Pid::from_raw)?;
        // Without a name we don't know whose number it is, and it could be one of ours.
        let host = Some(words.get("hostname")?).filter(|h| *h != "localhost").map(ToOwned::to_owned);
        let cache = env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| env::home_dir().unwrap_or_default().join(".cache"));
        Some(Self { pid, process: pidfd_open(pid, PidfdFlags::empty()).ok().filter(|_| host.is_none()), host, reports: cache.join("drkonqi/application-not-responding") })
    }

    /// Whether there is still something to end
    pub fn is_there(&self) -> bool { self.process.as_ref().is_some_and(|p| !is_gone(p, Duration::ZERO)) }

    /// This can take a few seconds.
    pub fn end(&self) -> End {
        if let Some(host) = &self.host {
            return far(XON, host, self.pid);
        }
        let Some(process) = &self.process else { return End::Done };
        if let Err(e) = report(self.pid, &self.reports) {
            eprintln!("{NAME}: there will be no report: {e:#}");
        }
        if pidfd_send_signal(process, Signal::ABORT).is_ok() && is_gone(process, PATIENCE) {
            return End::Done;
        }
        match pidfd_send_signal(process, Signal::KILL) {
            Err(Errno::PERM) => End::NotAllowed,
            _ => End::Done,
        }
    }
}

/// KDE's texts have tags in them. What isn't a paragraph of its own only says what kind of word it is.
fn paragraphs(text: &str, with: &[&str]) -> Vec<Paragraph> {
    let plain = |part: &str| {
        let words: String = part.split('<').enumerate().map(|(i, p)| if i == 0 { p } else { p.split_once('>').map_or("", |(_, rest)| rest) }).collect();
        words.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&").trim().to_owned()
    };
    let all = text.split("</para>").map(|part| Paragraph { text: fill(&plain(part), with), is_strong: part.contains("<emphasis") });
    all.filter(|p| !p.text.is_empty()).collect()
}

/// What the window is called, without the name of the program that many have in there, too
fn title(caption: &str, name: &str) -> String { ["—", "–", "-"].iter().fold(caption.to_owned(), |t, dash| t.replace(&format!(" {dash} {name}"), "")) }

pub fn ask(words: &Words, program: &Program, texts: &Texts) -> Ask {
    let id = words.get("applicationname").unwrap_or_default();
    let entry = menu::entry(id);
    let own = entry.as_ref().map(|e| e.text("Name")).filter(|n| !n.is_empty());
    let caption = words.get("windowname").unwrap_or_default();
    // Some windows say nothing about whose they are. One can still want to get rid of them.
    let known = own.clone().or_else(|| Some(id.to_owned()).filter(|n| !n.is_empty())).or_else(|| file(program.pid));
    let name = known.unwrap_or_else(|| if caption.is_empty() { program.pid.to_string() } else { caption.to_owned() });
    let title = title(caption, &name);
    let question = if title.is_empty() || title == name { paragraphs(&texts.get("@info", ONE), &[&name]) } else { paragraphs(&texts.get("@info \"window title\" of application name is not responding.", WINDOW), &[&title, &name]) };
    let host = program.host.as_ref().map(|h| fill(&texts.get("@info", "Host name: %1"), &[h]));
    let icon = entry.map(|e| e.text("Icon")).filter(|i| !i.is_empty());
    Ask {
        name: own.unwrap_or_else(|| texts.get("", "Window Manager")),
        title: texts.get("@title:window", "Not Responding"),
        has_warning: icon.is_some(),
        icon: icon.unwrap_or_else(|| "dialog-warning".into()),
        text: question,
        details: texts.get("", "&Details"),
        facts: [fill(&texts.get("@info", "Process ID: %1"), &[&program.pid.to_string()])].into_iter().chain(host).collect(),
        remember: String::new(),
        buttons: [
            // With two of them, it isn't the key for the button.
            Button { text: fill(&texts.get("@action:button Terminate app", "&Terminate %1"), &[&name.replace('&', "&&")]), icon: "application-exit".into(), is_usual: false },
            Button { text: texts.get("@action:button Wait for frozen app to maybe respond again", "&Wait Longer"), icon: "chronometer".into(), is_usual: true },
        ],
        busy: fill(&texts.get("", "Terminating %1…"), &[&name]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Child;
    use std::thread;

    fn words(all: &[(&str, &str)]) -> Words { Words::read(&all.iter().flat_map(|(k, v)| [format!("--{k}"), (*v).to_owned()]).collect::<Vec<_>>(), &OPTIONS).unwrap() }

    fn folder(name: &str) -> PathBuf { env::temp_dir().join(format!("facet-windows-{name}-{}", std::process::id())) }

    fn program(child: &Child) -> Program {
        let program = Program::new(&words(&[("pid", &child.id().to_string()), ("hostname", "localhost")])).unwrap();
        Program { reports: folder("reports"), ..program }
    }

    fn shell(script: &str) -> Child {
        saphirre_kde::testing::limit(Duration::from_mins(2));
        // With this limit, nobody keeps a picture of it.
        let child = Command::new("prlimit").args(["--core=1:1", "sh", "-c", script]).stdin(Stdio::null()).spawn().unwrap();
        thread::sleep(Duration::from_millis(100));
        child
    }

    #[test]
    fn it_ends_programs() {
        use std::os::unix::process::ExitStatusExt;
        let start = Instant::now();
        let mut child = shell("exec sleep 60");
        let sleeper = program(&child);
        assert!(sleeper.is_there());
        assert_eq!(sleeper.end(), End::Done);
        assert_eq!(child.wait().unwrap().signal(), Some(6));
        assert!(start.elapsed() < Duration::from_secs(2) && !sleeper.is_there());
        // The number can belong to somebody else by now.
        assert_eq!(sleeper.end(), End::Done);
        let mut child = shell("trap '' ABRT; while :; do sleep 0.1; done");
        assert_eq!(program(&child).end(), End::Done);
        assert_eq!(child.wait().unwrap().signal(), Some(9));
        assert!(start.elapsed() > PATIENCE);
        let reports = folder("reports");
        assert_eq!(fs::read_dir(&reports).unwrap().count(), 2);
        fs::remove_dir_all(reports).unwrap();
    }

    #[test]
    fn what_was_said() {
        for wrong in [&[("pid", "0"), ("hostname", "x")][..], &[("pid", "-5"), ("hostname", "x")], &[("hostname", "x")], &[("pid", "5")], &[("pid", "5"), ("hostname", "")]] {
            assert!(Program::new(&words(wrong)).is_none(), "{wrong:?}");
        }
        let far = Program::new(&words(&[("pid", "1"), ("hostname", "far")])).unwrap();
        assert!(!far.is_there() && far.host.as_deref() == Some("far"));
        assert_eq!([super::far("true", "far", far.pid), super::far("/no/such/xon", "far", far.pid)], [End::Done, End::NotReached]);
        assert_eq!(not_reached(), "Could not start process xon.");
    }

    #[test]
    fn titles() {
        assert_eq!(title("a.txt — Kate", "Kate"), "a.txt");
        assert_eq!(title("News – Firefox", "Firefox"), "News");
        assert_eq!(title("x - y - y", "y"), "x");
        assert_eq!(title("Kate", "Kate"), "Kate");
        assert_eq!(title("", "Kate"), "");
    }

    #[test]
    fn questions() {
        let all = paragraphs(ONE, &["<b>&amp; %2"]);
        assert_eq!(all[0].text, "<b>&amp; %2 is not responding. Do you want to terminate this application?");
        assert!(all.len() == 2 && !all[0].is_strong && all[1].is_strong && all[1].text.starts_with("Terminating"));
        let all = paragraphs("<para>« %1 » &amp; <application>%2</application> </para><para><emphasis strong='true'> A &lt; B</emphasis></para>", &["1", "2"]);
        assert_eq!([&*all[0].text, &*all[1].text], ["« 1 » & 2", "A < B"]);
        assert_eq!(paragraphs("no tags", &[])[0].text, "no tags");
    }

    #[test]
    fn reports_for_kde() {
        let folder = folder("names").join("a/b");
        let me = Pid::from_raw(std::process::id() as i32).unwrap();
        report(me, &folder).unwrap();
        let name = fs::read_dir(&folder).unwrap().next().unwrap().unwrap().file_name().into_string().unwrap();
        let parts: Vec<_> = name.split('.').collect();
        assert!(parts.len() == 5 && Some(parts[0]) == file(me).as_deref() && parts[1].len() == 32 && parts[2] == me.to_string() && parts[4] == "json", "{name}");
        fs::remove_dir_all(folder.parent().unwrap().parent().unwrap()).unwrap();
        assert!(file(Pid::from_raw(99_999_999).unwrap()).is_none());
    }
}
