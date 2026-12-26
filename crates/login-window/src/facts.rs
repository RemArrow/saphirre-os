// SPDX-FileCopyrightText: 2025 Oliver Beard <olib141@outlook.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who can log in, with which session, and who did so the last time
use anyhow::{Result, bail};
use saphirre_kde::config::Config;
use saphirre_kde::login::{LOGIN, blockers, describe, is_possible};
use saphirre_login::person::Person;
use saphirre_login::settings::{Session, Settings};
use serde_json::{Map, Value, json};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::{env, thread};
use zbus::blocking::Connection;
use zbus::export::serde::de::DeserializeOwned;

/// More faces than this don't fit next to each other. Then people type their names.
const MOST: usize = 7;
/// Those that systemd-homed gives to people
const HOMED: std::ops::RangeInclusive<u32> = 60001..=60513;
/// KDE's name for it, so that it still knows who was here last.
const STATE: &str = "plasma-login-greeterstaterc";
const GROUP: &str = "General";

/// Which numbers are people
fn numbers(text: &str) -> (u32, u32) {
    let find = |key: &str| text.lines().find_map(|l| l.split('#').next()?.trim().strip_prefix(key)?.trim().parse().ok());
    (find("UID_MIN ").or_else(|| find("UID_MIN\t")).unwrap_or(1000), find("UID_MAX ").or_else(|| find("UID_MAX\t")).unwrap_or(60000))
}

fn can_log_in(person: &Person, (first, last): (u32, u32)) -> bool {
    let is_closed = ["nologin", "false"].iter().any(|s| person.shell.file_name().is_some_and(|f| f == *s));
    !is_closed && ((first..=last).contains(&person.user) || HOMED.contains(&person.user))
}

/// The picture that somebody has chosen. Most folders of users are closed to us, so there is a copy.
fn face(person: &Person) -> Option<PathBuf> {
    [person.home.join(".face.icon"), Path::new("/var/lib/AccountsService/icons").join(&person.name)].into_iter()
        // Looking at it comes first: opening a pipe would never end.
        .find(|f| f.metadata().is_ok_and(|m| m.is_file()) && File::open(f).is_ok())
}

fn state() -> Config {
    let home = PathBuf::from(env::var("HOME").unwrap_or_default());
    let folder = env::var("XDG_STATE_HOME").map(PathBuf::from).ok().filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".local/state"));
    Config::at(STATE, folder, Vec::new(), false)
}

/// Which session each user had the last time. In the beginning, KDE only knew the last one of all.
fn last_sessions(state: &Config) -> Map<String, Value> {
    let text = state.text(GROUP, "LastLoggedInSession").unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_else(|_| state.text(GROUP, "LastLoggedInUser").map(|user| (user, text.into())).into_iter().collect())
}

pub fn remember(user: &str, session: &str) -> Result<()> {
    let mut state = state();
    let mut sessions = last_sessions(&state);
    // Those who are gone, too
    sessions.retain(|name, _| Person::find(name).is_ok());
    sessions.insert(user.to_owned(), session.into());
    state.set(GROUP, "LastLoggedInUser", &user.to_owned());
    state.set(GROUP, "LastLoggedInSession", &Value::from(sessions).to_string());
    state.save()
}

/// Everything that the window shows
pub fn facts() -> Value {
    let possible = thread::spawn(|| {
        let bus = Connection::system().inspect_err(|e| eprintln!("nobody knows what this computer can do: {e}")).ok();
        let one = |method| bus.as_ref().and_then(|bus| ask::<String>(bus, method).ok()).is_some_and(|a| is_possible(&a));
        ["CanPowerOff", "CanReboot", "CanSuspend", "CanHibernate"].map(one)
    });
    let range = numbers(&fs::read_to_string("/etc/login.defs").unwrap_or_default());
    let users: Vec<_> = Person::all().into_iter().filter(|p| can_log_in(p, range)).collect();
    let (chosen, session, has_clock) = Settings::now().chosen();
    let state = state();
    let last = state.text(GROUP, "LastLoggedInUser").unwrap_or_default();
    let first = [&chosen, &last].iter().find_map(|name| users.iter().position(|u| u.name == **name)).unwrap_or(0);
    let sessions: Vec<_> = Session::all().iter().map(|s| json!({ "name": s.name(), "title": s.title, "isX11": s.is_x11 })).collect();
    let [off, restart, sleep, hibernate] = possible.join().unwrap_or_default();
    json!({
        "users": users.iter().map(|p| json!({
            "name": p.name,
            "realName": p.title,
            "icon": face(p).map(|f| format!("file://{}", f.display())).unwrap_or_default(),
            "needsPassword": p.needs_password,
        })).collect::<Vec<_>>(),
        "isList": (1..=MOST).contains(&users.len()),
        "first": first,
        "typed": if chosen.is_empty() { &last } else { &chosen },
        "sessions": sessions,
        "session": session,
        "lastSessions": last_sessions(&state),
        "hasClock": has_clock,
        "can": { "PowerOff": off, "Reboot": restart, "Suspend": sleep, "Hibernate": hibernate },
    })
}

fn ask<T: DeserializeOwned + zbus::zvariant::Type>(bus: &Connection, method: &str) -> Result<T> {
    let [service, path, interface] = LOGIN;
    Ok(bus.call_method(Some(service), path, Some(interface), method, &())?.body().deserialize()?)
}

/// Turns off the computer, and the like. If that isn't possible, somebody should know why.
pub fn fulfil(wish: &str) -> Result<()> {
    let bus = Connection::system()?;
    if ["PowerOff", "Reboot"].contains(&wish) {
        let all = blockers(ask(&bus, "ListInhibitors")?);
        if !all.is_empty() {
            bail!("{}", describe(&all));
        }
    }
    let [service, path, interface] = LOGIN;
    match bus.call_method(Some(service), path, Some(interface), wish, &true) {
        Err(zbus::Error::MethodError(_, Some(why), _)) => bail!("{why}"),
        other => Ok(other.map(drop)?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people() {
        let range = numbers("# UID_MIN 5\nUID_MIN\t\t 1000\nUID_MAX  60000 # many\nSYS_UID_MIN 500\n");
        assert_eq!((range, numbers("")), ((1000, 60000), (1000, 60000)));
        let person = |user, shell: &str| Person { name: "x".into(), user, group: 1, home: "/".into(), shell: shell.into(), title: String::new(), needs_password: true };
        let can = |user, shell| can_log_in(&person(user, shell), range);
        assert!(can(1000, "/bin/zsh") && can(60000, "") && can(60100, "/bin/sh"));
        assert!(!can(0, "/bin/bash") && !can(1000, "/usr/bin/nologin") && !can(1001, "/bin/false") && !can(65534, "/bin/sh"));
    }
}
