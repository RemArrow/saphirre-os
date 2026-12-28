// SPDX-FileCopyrightText: 2020 Henri Chain <henri.chain@enioka.com>
// SPDX-FileCopyrightText: 2020 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Starts a program as KDE does it: as a service of systemd named after its entry in the menu, so that everything it
//! starts belongs to it. Or asks it over the bus to show itself, if its entry says that it can do that.
use crate::line::{Command, is_plain};
use anyhow::{Context, Result};
use rustix::fs::{Access, access};
use rustix::rand::{GetRandomFlags, getrandom};
use saphirre_kde::openers::{Program, short};
use saphirre_kde::options::Given;
use saphirre_kde::text::Texts;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;
use std::{env, process, thread};
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::MatchRule;

const SYSTEMD: &str = "org.freedesktop.systemd1";
const PLACE: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// Since this one, a service lasts until all of its programs have ended.
const VERSION: u32 = 250;
const PATIENCE: Duration = Duration::from_secs(25);

/// What to start, and what systemd is to say about it
pub struct Start {
    pub command: Command,
    /// Of the service
    pub name: String,
    pub about: String,
    pub source: String,
    pub folder: String,
}

pub enum Outcome {
    Runs,
    /// Somebody has begun to start it, and that went wrong.
    Failed(String),
    /// Nothing has happened, and only KDE's program knows another way.
    Refused,
}

/// Only on Wayland, or without any screen as in our tests, everything is as we know it.
pub fn is_wayland(given: &Given) -> Option<bool> {
    let set = |name| env::var(name).ok().filter(|v| !v.is_empty());
    let name = given.platform.clone().or_else(|| set("QT_QPA_PLATFORM")).or_else(|| set("WAYLAND_DISPLAY").map(|_| "wayland".into()))?;
    match name.split([';', ':']).next()? {
        "wayland" => Some(true),
        "offscreen" | "minimal" => Some(false),
        _ => None,
    }
}

impl Start {
    /// An entry of the menu, or a file like that
    pub fn program(program: &Program, command: Command, folder: String) -> Self {
        let general = program.text("GenericName");
        let about = if general.is_empty() { program.name() } else { format!("{} - {general}", program.name()) };
        let own = program.id.strip_suffix(".desktop").unwrap_or(&program.id);
        let own = if !own.is_empty() { own.to_owned() } else if command.name == "systemsettings" { command.name.clone() } else { program.short() };
        let name = Some(short(&program.text("X-KDE-AliasFor"))).filter(|n| !n.is_empty()).unwrap_or(own);
        Self { command, name, about, source: program.file.to_string_lossy().into_owned(), folder }
    }

    /// A program without an entry. Only the first part of its name is used, as if it were a line with more words.
    pub fn file(file: String, called: &str, arguments: &[String], folder: String) -> Option<Self> {
        let name = called.split(' ').find(|w| !w.is_empty())?;
        let is_fine = called.chars().all(|c| c == ' ' || is_plain(c)) && !name.contains('=');
        let words = std::iter::once(file).chain(arguments.iter().cloned()).collect();
        is_fine.then(|| Self { command: Command { name: name.into(), words }, name: name.into(), about: called.into(), source: String::new(), folder })
    }

    pub fn run(&self) -> Outcome {
        if !is_program(&self.command.words[0]) {
            return Outcome::Refused;
        }
        let Some(bus) = Connection::session().ok().filter(knows_services) else { return Outcome::Refused };
        match self.ask(&bus) {
            Ok(Some((service, job, news))) => wait(&bus, &service, &job, news).unwrap_or_else(|e| Outcome::Failed(format!("{e:#}"))),
            Ok(None) | Err(_) => Outcome::Refused,
        }
    }

    /// The service, the work on it, and what systemd has said since then. Nothing if systemd doesn't want to.
    fn ask(&self, bus: &Connection) -> Result<Option<(String, OwnedObjectPath, MessageIterator)>> {
        bus.call_method(Some(SYSTEMD), PLACE, Some(MANAGER), "Subscribe", &())?;
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(SYSTEMD)?.interface(MANAGER)?.member("JobRemoved")?.build();
        let news = MessageIterator::for_match_rule(rule, bus, None)?;
        let mut number = [0; 16];
        getrandom(&mut number, GetRandomFlags::empty())?;
        // The kind of number that is made by chance says so.
        number[6] = number[6] & 0x0f | 0x40;
        number[8] = number[8] & 0x3f | 0x80;
        let number: String = number.iter().map(|b| format!("{b:02x}")).collect();
        let service = format!("app-{}@{number}.service", escaped(&self.name));
        // systemd would put variables in the place of a dollar sign and a name.
        let words: Vec<String> = self.command.words.iter().map(|w| w.replace('$', "$$")).collect();
        let properties: Vec<(&str, Value)> = vec![
            ("Type", "simple".into()),
            ("ExitType", "cgroup".into()),
            ("Slice", "app.slice".into()),
            ("Description", (&*self.about).into()),
            ("SourcePath", (&*self.source).into()),
            // Without it nobody could ask about a service that has ended at once.
            ("AddRef", true.into()),
            ("Environment", environment().into()),
            ("WorkingDirectory", (&*self.folder).into()),
            ("ExecStart", vec![(&*self.command.words[0], words, false)].into()),
        ];
        let more: Vec<(&str, Vec<(&str, Value)>)> = Vec::new();
        let reply = bus.call_method(Some(SYSTEMD), PLACE, Some(MANAGER), "StartTransientUnit", &(&service, "fail", properties, more));
        match reply {
            Ok(reply) => Ok(Some((service, reply.body().deserialize()?, news))),
            Err(zbus::Error::MethodError(..)) => Ok(None),
            // It may have got there, and then it must not start twice.
            Err(e) => {
                eprintln!("systemd doesn't answer: {e}");
                process::exit(1)
            }
        }
    }
}

/// Whatever somebody says that it is, nothing but a file is a program. The right to execute a folder means something else.
fn is_program(file: &str) -> bool { Path::new(file).is_file() && access(file, Access::EXEC_OK).is_ok() }

fn knows_services(bus: &Connection) -> bool {
    // Somebody may want one of the other ways.
    let is_set = |name: &str| env::var(name).is_ok_and(|v| v.trim().parse::<i32>().is_ok_and(|n| n != 0));
    let version = || -> Result<u32> {
        let reply = bus.call_method(Some(SYSTEMD), PLACE, Some(PROPERTIES), "Get", &(MANAGER, "Version"))?;
        let value: OwnedValue = reply.body().deserialize()?;
        let text: String = value.try_into()?;
        Ok(text.split(|c: char| !c.is_ascii_digit()).next().unwrap_or_default().parse()?)
    };
    !is_set("_KDE_APPLICATIONS_AS_SCOPE") && !is_set("_KDE_APPLICATIONS_AS_FORKING") && version().is_ok_and(|v| v >= VERSION)
}

/// Until systemd has started it, or has given up
fn wait(bus: &Connection, service: &str, job: &OwnedObjectPath, news: MessageIterator) -> Result<Outcome> {
    let name = service.to_owned();
    thread::spawn(move || {
        thread::sleep(PATIENCE);
        eprintln!("systemd doesn't say whether {name} runs");
        process::exit(1);
    });
    for message in news {
        let Ok((_, path, _, result)) = message?.body().deserialize::<(u32, OwnedObjectPath, String, String)>() else { continue };
        if path != *job {
            continue;
        } else if result != "done" && result != "failed" {
            return Ok(Outcome::Failed(result));
        }
        break;
    }
    let reply = bus.call_method(Some(SYSTEMD), PLACE, Some(MANAGER), "GetUnit", &service)?;
    let unit: OwnedObjectPath = reply.body().deserialize()?;
    let reply = bus.call_method(Some(SYSTEMD), &unit, Some(PROPERTIES), "GetAll", &"")?;
    let about: HashMap<String, OwnedValue> = reply.body().deserialize()?;
    let is_broken = about.get("ActiveState").is_some_and(|v| **v == Value::from("failed"));
    let status = about.get("ExecMainStatus").and_then(|v| i32::try_from(v).ok()).unwrap_or_default();
    let text = || Texts::load("kio6").get("", "Failed to launch process (status code: %1)").replace("%1", &status.to_string());
    Ok(if is_broken { Outcome::Failed(text()) } else { Outcome::Runs })
}

/// systemd allows few characters in names.
fn escaped(name: &str) -> String {
    name.bytes().map(|c| if c.is_ascii_alphanumeric() || b":_.".contains(&c) { char::from(c).to_string() } else { format!("\\x{c:02x}") }).collect()
}

/// systemd refuses everything if it doesn't like the name of one.
fn environment() -> Vec<String> {
    let is_good = |k: &str| !k.is_empty() && !k.starts_with(|c: char| c.is_ascii_digit()) && k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    env::vars_os().map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())).filter(|(k, _)| is_good(k)).map(|(k, v)| format!("{k}={v}")).collect()
}

/// Whether to ask the program itself. Those with a file or link always start anew, as KDE does it.
pub fn is_on_bus(program: &Program) -> bool { program.is("DBusActivatable") && program.text("Type") == "Application" && program.short().matches('.').count() >= 2 }

/// Asks it to show itself. The bus starts it for that.
pub fn activate(name: &str, is_wayland: bool) -> Outcome {
    let call = || -> Result<Option<String>> {
        let bus = Connection::session()?;
        let place = format!("/{}", name.replace('.', "/").replace('-', "_"));
        let face = Some("org.freedesktop.Application");
        // What lets it come to the front
        let token = HashMap::from([("activation-token", Value::from(env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default()))]);
        let reply = if is_wayland { bus.call_method(Some(name), &*place, face, "Activate", &token) } else { bus.call_method(Some(name), &*place, face, "Activate", &()) };
        match reply {
            Ok(_) => Ok(None),
            Err(zbus::Error::MethodError(kind, text, _)) => Ok(Some(text.unwrap_or_else(|| kind.to_string()))),
            Err(e) => Err(e).context("the bus doesn't answer"),
        }
    };
    match call() {
        Ok(None) => Outcome::Runs,
        Ok(Some(problem)) => Outcome::Failed(problem),
        Err(e) => Outcome::Failed(format!("{e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(escaped("org.kde.kate"), "org.kde.kate");
        assert_eq!(escaped("/usr/bin/my-t\u{f6}l"), "\\x2fusr\\x2fbin\\x2fmy\\x2dt\\xc3\\xb6l");
    }

    #[test]
    fn files() {
        let start = |called: &str| Start::file("/bin/x".into(), called, &["a b".into()], String::new()).map(|s| (s.name, s.about, s.command.words));
        assert_eq!(start("/a/my prog").unwrap(), ("/a/my".into(), "/a/my prog".into(), vec!["/bin/x".into(), "a b".into()]));
        assert!(["/a/$x", "/a/b'c", "/a=b", ""].iter().all(|n| start(n).is_none()));
    }

    #[test]
    fn only_files_are_programs() {
        assert!(is_program("/bin/sh"));
        // All of these may be executed, or are none of our business.
        assert!(["/", "/bin", "/bin/", "/bin/.", "/bin/sh/", "/dev/null", "/etc/passwd", "/gone", ""].iter().all(|f| !is_program(f)));
    }
}
