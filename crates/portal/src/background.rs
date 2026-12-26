// SPDX-FileCopyrightText: 2020 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Programs in a sandbox that go on without a window, and those that start with the session.
use crate::PATH;
use crate::theirs::Theirs;
use crate::windows::Windows;
use anyhow::{Result, ensure};
use async_io::Timer;
use futures_lite::future;
use saphirre_kde::config::{self, Config};
use saphirre_kde::watch::Folders;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use std::{env, fs, io};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue};
use zbus::{Connection, fdo, interface};

pub const NAME: &str = "org.freedesktop.impl.portal.Background";
const RUNNING: u32 = 1;
const ACTIVE: u32 = 2;
/// It may go on, until it does the same again.
const FOR_NOW: u32 = 2;
/// The bus can start it.
const ON_BUS: u32 = 1;
/// The compositor may be busy, or start anew.
const PAUSE: Duration = Duration::from_secs(5);

/// As a shell would need it, without line ends and the like
fn quote(word: &str) -> String {
    const ODD: &str = "\\'\"$`<>|;&(){}*?#!~[]";
    let is_plain = |c: char| c != ' ' && !ODD.contains(c);
    let word: String = word.chars().filter(|c| !c.is_control()).collect();
    if !word.is_empty() && word.chars().all(is_plain) { word } else { format!("'{}'", word.replace('\'', r"'\''")) }
}

/// Starts a program with the session, or doesn't any more. Says whether it will start.
fn start(program: &str, starts: bool, command: &[String], flags: u32) -> Result<bool> {
    ensure!(!program.is_empty() && !program.starts_with('.') && !program.contains('/'), "a program without a proper name");
    let (folder, name) = (config::user_folder().join("autostart"), format!("{program}.desktop"));
    if !starts {
        return match fs::remove_file(folder.join(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(false),
        };
    }
    let mut file = Config::at(&name, folder, Vec::new(), false);
    let mut set = |key: &str, value: &str| file.set("Desktop Entry", key, &value.to_owned());
    set("Type", "Application");
    set("Name", program);
    set("Exec", &command.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" "));
    if flags & ON_BUS != 0 {
        set("DBusActivatable", "true");
    }
    set("X-Flatpak", program);
    file.save()?;
    Ok(true)
}

pub struct Background(pub Theirs);

#[interface(name = "org.freedesktop.impl.portal.Background")]
impl Background {
    async fn get_app_state(&self) -> fdo::Result<HashMap<String, OwnedValue>> {
        let all = blocking::unblock(|| Windows::new().map(|w| w.programs())).await.map_err(|e| fdo::Error::Failed(format!("{e:#}")))?;
        Ok(all.into_iter().map(|(program, is_active)| (program, if is_active { ACTIVE } else { RUNNING }.into())).collect())
    }

    async fn notify_background(&self, handle: ObjectPath<'_>, program: &str, name: &str) -> fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        if !Config::open("xdg-desktop-portal-kderc").get("Background", "NotifyBackgroundApps", true) {
            let reply = self.0.may_stay(&handle, program, name).await.map_err(|e| fdo::Error::Failed(format!("{e:#}")))?;
            return Ok(reply.body().deserialize()?);
        }
        Ok((0, [("result".to_owned(), FOR_NOW.into())].into()))
    }

    async fn enable_autostart(&self, program: String, starts: bool, command: Vec<String>, flags: u32) -> bool {
        blocking::unblock(move || start(&program, starts, &command, flags)).await.unwrap_or_else(|e| {
            eprintln!("a program can't start with the session: {e:#}");
            false
        })
    }

    #[zbus(signal)]
    pub async fn running_applications_changed(to: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Where Flatpak has a folder for every sandbox. Those of programs that are gone stay until somebody looks for them.
fn sandboxes() -> PathBuf { PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap_or_default()).join(".flatpak") }

fn has_any() -> bool {
    let is_number = |name: &str| name.bytes().all(|b| b.is_ascii_digit());
    fs::read_dir(sandboxes()).into_iter().flatten().flatten().any(|f| f.file_name().to_str().is_some_and(is_number))
}

async fn wait_for(wanted: bool, folders: &mut Folders<()>) -> Result<()> {
    while { folders.add(&sandboxes(), ()); has_any() } != wanted {
        folders.wait().await?;
        folders.read()?;
    }
    Ok(())
}

/// Says when a program in a sandbox opens its first window or closes its last one. Then somebody asks for all programs.
/// KDE's says so whenever another window becomes the active one, whether or not there is a sandbox.
pub async fn watch(bus: &Connection) -> Result<()> {
    let to = SignalEmitter::new(bus, PATH)?;
    let mut folders = Folders::new()?;
    loop {
        wait_for(true, &mut folders).await?;
        let follow = async {
            let mut windows = blocking::unblock(Windows::new).await?;
            let mut last = windows.sandboxed();
            loop {
                windows.next().await?;
                let new = windows.sandboxed();
                if new != last {
                    Background::running_applications_changed(&to).await?;
                    last = new;
                }
            }
        };
        let over = async { wait_for(false, &mut folders).await };
        if let Err(e) = future::or(over, follow).await {
            eprintln!("the windows of programs in a sandbox are unknown: {e:#}");
            Timer::after(PAUSE).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_for_a_shell() {
        let all = ["flatpak", "--command=a b", "it's", "\n", "a@b\t%c", "$x"].map(quote);
        assert_eq!(all, ["flatpak", "'--command=a b'", r"'it'\''s'", "''", "a@b%c", "'$x'"]);
    }
}
