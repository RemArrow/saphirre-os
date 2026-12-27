// SPDX-FileCopyrightText: 2020 Red Hat Inc
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! The name and the picture of the person at the computer.
use crate::questions::{Answer, CANCELLED, DONE, Questions, Who};
use crate::values::{Options, address, clean, clean_lines, text};
use anyhow::{Context, Result};
use rustix::process::getuid;
use saphirre_kde::plain::plain;
use saphirre_kde::text::fill;
use saphirre_kde::{bus, service};
use saphirre_portal::{Ask, What};
use std::collections::HashMap;
use std::fs::{self, File};
use std::os::unix::ffi::OsStrExt;
use std::process::Command;
use zbus::zvariant::{OwnedObjectPath, Value};

type Call = (OwnedObjectPath, String, String, Options);

const REASON: &str = "The application will be able to see your username, full name, and profile picture.<nl/><nl/>Reason: “%1”";
const NO_REASON: &str = "The application will be able to see your username, full name, and profile picture.<nl/><nl/>The application did not provide a reason.";

/// Login, full name and the file of the picture
type Person = [String; 3];

async fn from_accounts() -> Result<Person> {
    let system = service::system().await?;
    let path = format!("/org/freedesktop/Accounts/User{}", getuid().as_raw());
    let all = service::drive(&system, bus::properties(&system, "org.freedesktop.Accounts", &path, "org.freedesktop.Accounts.User")).await?;
    Ok(["UserName", "RealName", "IconFile"].map(|key| bus::text(&all, key)))
}

/// From a line of `getent`, which also knows people who aren't in /etc/passwd
fn parts(line: &str) -> Option<Person> {
    let fields: Vec<_> = line.trim_end().split(':').collect();
    let name = fields.get(4)?.split(',').next().unwrap_or_default();
    Some([fields[0].into(), name.into(), String::new()]).filter(|p| !p[0].is_empty())
}

async fn person() -> Result<Person> {
    match from_accounts().await {
        Ok(person) if !person[0].is_empty() => Ok(person),
        _ => blocking::unblock(|| {
            let found = Command::new("getent").args(["passwd", &getuid().as_raw().to_string()]).output()?;
            parts(&String::from_utf8_lossy(&found.stdout)).context("nobody knows this person")
        }).await,
    }
}

/// The front half passes on the file itself, so this can't be a link to it.
fn place(file: &str) -> Option<String> { File::open(file).ok().and_then(|_| fs::canonicalize(file).ok()).filter(|f| f.is_file()).map(|f| address(f.as_os_str().as_bytes())) }

pub async fn ask(questions: Questions, (_, id, parent, options): Call) -> Result<Answer> {
    let (who, [login, name, picture]) = (Who::find(&id).await, person().await?);
    let word = |context, text| who.words.get(context, text);
    let title = word("@title:window", "User Information Requested");
    let reason = clean_lines(&text(&options, "reason").unwrap_or_default());
    let picture = place(&picture).unwrap_or_default();
    let ask = Ask {
        text: if who.name.is_empty() { title.clone() } else { fill(&word("@title", "Share user info with %1?"), &[&who.name]) },
        title,
        more: if reason.is_empty() { plain(&word("@info:usagetip", NO_REASON)) } else { fill(&plain(&word("@info:usagetip", REASON)), &[&reason]) },
        icon: "user-identity".into(),
        yes: word("@action:button", "Share"),
        what: What::Person { name: clean(&name), login: login.clone(), picture: picture.clone() },
        ..who.ask(parent, &options)
    };
    let reply = questions.ask(ask).await?;
    if !reply.yes {
        return Ok((CANCELLED, HashMap::new()));
    }
    // The front half needs a picture. People without one get the one that the window has shown.
    let image = if picture.is_empty() { place(&reply.icon).unwrap_or_else(|| "file://".into()) } else { picture };
    Ok((DONE, HashMap::from([("id", login.into()), ("name", name.into()), ("image", Value::from(image))])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people() {
        assert_eq!(parts("ada:x:1000:1000:Ada Löve,Room 1:/home/ada:/bin/sh\n"), Some(["ada".into(), "Ada Löve".into(), String::new()]));
        assert_eq!(parts("ada:x:1000:1000::/home/ada:/bin/sh"), Some(["ada".into(), String::new(), String::new()]));
        assert!(parts("").is_none() && parts("ada:x").is_none());
        assert!(place("/").is_none() && place("/nowhere").is_none() && place("").is_none());
    }
}
