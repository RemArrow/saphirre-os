// SPDX-FileCopyrightText: 2021 Arjen Hiemstra <ahiemstra@heimr.nl>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What this computer and its system are called.
use crate::tree::{Id, New, Tree, Unit, Value};
use crate::words::{info, say, title};
use anyhow::Result;
use std::collections::HashMap;
use std::{env, fs};
use zbus::Connection;
use zbus::zvariant::OwnedValue;

/// The version of a library is in the name of its file.
fn library(name: &str) -> String {
    let file = fs::read_link(format!("/usr/lib/{name}.so.6")).unwrap_or_default();
    file.to_string_lossy().rsplit_once(".so.").map(|(_, version)| version.to_owned()).unwrap_or_default()
}

/// The system's description of itself.
fn release(text: &str) -> HashMap<&str, String> {
    let value = |v: &str| {
        let bare = ['"', '\''].iter().find_map(|&q| v.strip_prefix(q)?.strip_suffix(q)).unwrap_or(v);
        let mut escaped = false;
        bare.chars().filter(|&c| { escaped = c == '\\' && !escaped; !escaped }).collect()
    };
    text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim(), value(v.trim()))).collect()
}

pub struct System {
    uptime: Id,
    kernel: [Id; 3],
    host: Id,
    plasma: Id,
}

impl System {
    pub fn new(tree: &mut Tree) -> Self {
        tree.container("os", title("Operating System"));
        tree.object("os/kernel", &title("Kernel"));
        tree.object("os/system", &title("System"));
        tree.object("os/plasma", &title("KDE Plasma"));
        let kernel = rustix::system::uname();
        let [name, version] = [kernel.sysname(), kernel.release()].map(|t| t.to_string_lossy().into_owned());
        let os = ["/etc/os-release", "/usr/lib/os-release"].iter().find_map(|f| fs::read_to_string(f).ok()).unwrap_or_default();
        let os = release(&os);
        let of = |key| os.get(key).filter(|v| !v.is_empty()).cloned();
        let number = ["VERSION", "VERSION_ID", "VERSION_CODENAME", "IMAGE_VERSION"].into_iter().find_map(of);
        let session = if env::var("XDG_SESSION_TYPE").is_ok_and(|t| t.eq_ignore_ascii_case("x11")) { "X11" } else { "Wayland" };
        let mut add = |object, id, text, short, value: Option<String>| {
            let sensor = tree.add(object, New { id, name: title(text), short, ..New::default() });
            tree.put(sensor, value.map(Value::Text));
            sensor
        };
        let both = format!("{name} {version}");
        let kernel = [
            add("os/kernel", "name", "Kernel Name", String::new(), Some(name)),
            add("os/kernel", "version", "Kernel Version", String::new(), Some(version)),
            add("os/kernel", "prettyName", "Kernel Name and Version", say("@title Kernel Name and Version", "Kernel"), Some(both)),
        ];
        let host = add("os/system", "hostname", "Hostname", String::new(), Some(rustix::system::uname().nodename().to_string_lossy().into()));
        add("os/system", "name", "Operating System Name", String::new(), Some(of("NAME").unwrap_or_else(|| "Linux".into())));
        add("os/system", "version", "Operating System Version", String::new(), number);
        add("os/system", "prettyName", "Operating System Name and Version", say("@title Operating System Name and Version", "OS"), Some(of("PRETTY_NAME").unwrap_or_else(|| "Linux".into())));
        add("os/system", "logo", "Operating System Logo", String::new(), Some(of("LOGO").unwrap_or_default()));
        add("os/system", "url", "Operating System URL", String::new(), Some(of("HOME_URL").unwrap_or_default()));
        add("os/plasma", "qtVersion", "Qt Version", String::new(), Some(library("libQt6Core")));
        add("os/plasma", "kfVersion", "KDE Frameworks Version", String::new(), Some(library("libKF6CoreAddons")));
        let plasma = add("os/plasma", "plasmaVersion", "KDE Plasma Version", String::new(), None);
        add("os/plasma", "windowsystem", "Window System", String::new(), Some(session.into()));
        let uptime = tree.add("os/system", New { id: "uptime", name: title("Uptime"), unit: Unit::Time, ..New::default() });
        Self { uptime, kernel, host, plasma }
    }

    pub fn update(&self, tree: &mut Tree) {
        if tree.wanted(&[self.uptime]) {
            tree.set(self.uptime, Value::Long(rustix::system::sysinfo().uptime));
        }
    }

    /// The desktop knows its version.
    pub async fn ask_desktop(&self, bus: &Connection) -> Vec<(Id, Value)> {
        let ask = async {
            let reply = bus.call_method(Some("org.kde.plasmashell"), "/MainApplication", Some("org.freedesktop.DBus.Properties"), "Get", &("org.qtproject.Qt.QCoreApplication", "applicationVersion")).await?;
            anyhow::Ok(String::try_from(reply.body().deserialize::<OwnedValue>()?)?)
        };
        vec![(self.plasma, ask.await.unwrap_or_else(|_| info("Unknown")).into())]
    }

    /// The computer may have a nicer name than the one in the network.
    pub async fn ask_host(&self, bus: &Connection) -> Result<Vec<(Id, Value)>> {
        let reply = bus.call_method(Some("org.freedesktop.hostname1"), "/org/freedesktop/hostname1", Some("org.freedesktop.DBus.Properties"), "GetAll", &"org.freedesktop.hostname1").await?;
        let mut all: HashMap<String, OwnedValue> = reply.body().deserialize()?;
        let mut of = |key| all.remove(key).and_then(|v| String::try_from(v).ok()).filter(|t| !t.is_empty());
        let mut new = Vec::new();
        if let (Some(name), Some(version)) = (of("KernelName"), of("KernelRelease")) {
            let both = format!("{name} {version}");
            new.extend(self.kernel.into_iter().zip([name, version, both].map(Value::Text)));
        }
        new.extend(of("PrettyHostname").or_else(|| of("Hostname")).map(|name| (self.host, name.into())));
        Ok(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release() {
        let r = release("# NAME=no\nNAME=\"Saphirre OS\"\nID=saphirre\nPRETTY_NAME='It\\'s \\\"it\\\"'\n\nHOME_URL=\"https://a/?b=c\"\nbroken\n");
        assert_eq!((r["NAME"].as_str(), r["ID"].as_str(), r["PRETTY_NAME"].as_str(), r["HOME_URL"].as_str(), r.len()), ("Saphirre OS", "saphirre", "It's \"it\"", "https://a/?b=c", 4));
    }
}
