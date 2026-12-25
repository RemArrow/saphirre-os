// SPDX-FileCopyrightText: 2007, 2009, 2014 David Jarvie <djarvie@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Tells clocks when the computer has another time zone. KDE's module also writes it into a file that nobody reads.
use anyhow::Result;
use saphirre_kde::watch::Watch;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use zbus::Connection;
use zbus::names::BusName;

const FILE: &str = "/etc/localtime";
const NONE: &str = "UTC";

/// The part of a path that says which zone it is.
fn name(path: &Path) -> Option<String> {
    let (_, name) = path.to_str()?.split_once("/zoneinfo/")?;
    Some(name.strip_prefix("posix/").or(name.strip_prefix("right/")).unwrap_or(name).to_owned())
}

/// The file is a link to the one of the zone, sometimes through others.
fn zone(file: &Path) -> String {
    let mut path = PathBuf::from(file);
    for _ in 0..20 {
        let Ok(to) = fs::read_link(&path) else { break };
        path = path.parent().unwrap_or(Path::new("/")).join(to);
        if let Some(name) = name(&path) {
            return name;
        }
    }
    NONE.into()
}

pub async fn run(bus: Connection) -> Result<()> {
    // Somebody chose one only for this session.
    if env::var("TZ").is_ok_and(|z| !z.is_empty() && z != format!(":{FILE}")) {
        return Ok(());
    }
    let watch = Watch::links(&[FILE.into()])?;
    let mut before = zone(Path::new(FILE));
    loop {
        watch.next().await?;
        let now = zone(Path::new(FILE));
        if now != before {
            before = now;
            bus.emit_signal(None::<BusName>, "/Daemon", "org.kde.KTimeZoned", "timeZoneChanged", &()).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(name(Path::new("/usr/share/zoneinfo/Europe/Berlin")).as_deref(), Some("Europe/Berlin"));
        assert_eq!(name(Path::new("/etc/../usr/share/zoneinfo/posix/America/Argentina/Salta")).as_deref(), Some("America/Argentina/Salta"));
        assert_eq!(name(Path::new("/etc/my-time")), None);
        assert_eq!(zone(Path::new("/etc/passwd")), "UTC");
    }
}
