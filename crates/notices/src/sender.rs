// SPDX-FileCopyrightText: 2011 Nokia Corporation and/or its subsidiary(-ies).
// SPDX-FileCopyrightText: 2019 David Hallas <david@davidhallas.dk>
// SPDX-FileCopyrightText: 2019 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only AND GPL-3.0-or-later

//! Who sends something: which program it is, and whether it is in a sandbox. Programs in one can only touch what is theirs.
use saphirre_kde::service;
use std::fs::{self, File};
use std::io::Read;
use zbus::Connection;

const BUS: service::Place = ["org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus"];
/// Bytes of a file about a process. A process can write anything into it, and as much as it wants.
const LONGEST: u64 = 4 << 20;

pub struct Sender {
    /// On the bus
    pub name: String,
    pub process: u32,
    /// The name of the sandbox, if it is in one. Nothing in it if nobody knows which one.
    pub sandbox: Option<String>,
    /// What all limits are for: the sandbox, or the program that runs. A program can have many connections.
    pub program: String,
}

fn read(process: u32, file: &str) -> Option<String> {
    let mut all = Vec::new();
    File::open(format!("/proc/{process}/{file}")).ok()?.take(LONGEST).read_to_end(&mut all).ok()?;
    Some(String::from_utf8_lossy(&all).into_owned())
}

/// The name in the file that a sandbox of Flatpak has
fn name(info: &str) -> Option<String> {
    let inside = info.lines().skip_while(|l| l.trim() != "[Application]").skip(1).take_while(|l| !l.trim_start().starts_with('['));
    inside.filter_map(|l| l.split_once('=')).find(|(key, _)| key.trim() == "name").map(|(_, name)| name.trim().to_owned())
}

impl Sender {
    pub async fn new(bus: &Connection, name: &str) -> Self {
        let process = service::ask(bus, BUS, "GetConnectionUnixProcessID", &name).await.ok().and_then(|r| r.body().deserialize().ok()).unwrap_or(0);
        Self::of(name, process)
    }

    fn of(name: &str, process: u32) -> Self {
        let file = format!("/proc/{process}/root/.flatpak-info");
        // Also if it can't be read
        let sandbox = fs::symlink_metadata(file).is_ok().then(|| read(process, "root/.flatpak-info").and_then(|info| self::name(&info)).unwrap_or_default());
        let program = match &sandbox {
            Some(inside) if !inside.is_empty() => format!("[{inside}]"),
            Some(_) => name.into(),
            None => fs::read_link(format!("/proc/{process}/exe")).map_or_else(|_| name.into(), |f| f.to_string_lossy().into_owned()),
        };
        Self { name: name.into(), process, sandbox, program }
    }

    /// Whether it may change what the other one has made. Outside of sandboxes, everybody may, as with KDE's: scripts that
    /// change a notification have a new connection every time.
    pub fn may_touch(&self, other: &Self) -> bool { self.sandbox.is_none() || self.name == other.name || self.sandbox == other.sandbox && self.sandbox.as_ref().is_some_and(|s| !s.is_empty()) }

    /// Whether this is the name of its own entry in the menu. A sandbox can have several, and all begin with its name.
    pub fn may_be(&self, entry: &str) -> bool {
        let Some(sandbox) = &self.sandbox else { return true };
        let entry = entry.rsplit('/').next().unwrap_or_default();
        let entry = entry.strip_suffix(".desktop").unwrap_or(entry);
        !sandbox.is_empty() && entry.strip_prefix(&**sandbox).is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '-']))
    }

    /// Its entry in the menu, if it hasn't said which one. Snaps have it in a variable.
    pub fn entry(&self) -> String {
        if let Some(sandbox) = &self.sandbox {
            return sandbox.clone();
        }
        let all = read(self.process, "environ").unwrap_or_default();
        all.split('\0').find_map(|v| v.strip_prefix("BAMF_DESKTOP_FILE_HINT=")).unwrap_or_default().to_owned()
    }

    /// What runs there, for people who read it
    pub fn command(&self) -> String {
        let line = read(self.process, "cmdline").unwrap_or_default();
        if !line.is_empty() {
            let first = line.split('\0').next().unwrap_or_default();
            return first.rsplit('/').next().unwrap_or_default().into();
        }
        let about = read(self.process, "stat").unwrap_or_default();
        let name = about.split(' ').nth(1).unwrap_or_default();
        name.strip_prefix('(').and_then(|n| n.strip_suffix(')')).unwrap_or(name).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(name: &str, sandbox: Option<&str>) -> Sender { Sender { name: name.into(), process: 0, sandbox: sandbox.map(str::to_owned), program: String::new() } }

    #[test]
    fn who_may_do_what() {
        let (free, mail, mail_again, game, nobody) = (inside(":1.1", None), inside(":1.2", Some("org.a.Mail")), inside(":1.3", Some("org.a.Mail")), inside(":1.4", Some("org.b.Game")), inside(":1.5", Some("")));
        assert!(free.may_touch(&mail) && mail.may_touch(&mail_again) && nobody.may_touch(&inside(":1.5", Some(""))));
        assert!(!mail.may_touch(&game) && !mail.may_touch(&free) && !nobody.may_touch(&mail) && !nobody.may_touch(&inside(":1.6", Some(""))));
        assert!(free.may_be("org.b.Game") && mail.may_be("org.a.Mail") && mail.may_be("org.a.Mail.Compose") && mail.may_be("/usr/share/applications/org.a.Mail.desktop"));
        assert!(!mail.may_be("org.b.Game") && !mail.may_be("org.a.Mailer") && !mail.may_be("") && !nobody.may_be("org.a.Mail") && !nobody.may_be(".x"));
    }

    #[test]
    fn ourselves() {
        let us = Sender::of(":1.1", std::process::id());
        assert_eq!((us.sandbox.clone(), us.entry()), (None, String::new()));
        assert!(us.program.contains("notices") && us.command().contains("notices"), "{} {}", us.program, us.command());
        let nobody = Sender::of(":1.1", u32::MAX);
        assert_eq!((&*nobody.program, nobody.command(), nobody.entry()), (":1.1", String::new(), String::new()));
        assert_eq!(name("[Application]\nname=org.a.B\nruntime=x\n\n[Instance]\nname=c\n").as_deref(), Some("org.a.B"));
        assert_eq!(name("[Instance]\nname=c\n"), None);
    }
}
