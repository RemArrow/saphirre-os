// SPDX-FileCopyrightText: 2020 Henri Chain <henri.chain@enioka.com>
// SPDX-FileCopyrightText: 2020 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Start programs the way the desktop does: each as a service of its own, named after its entry in the menu.
use anyhow::{Context, Result};
use rustix::rand::{GetRandomFlags, getrandom};
use saphirre_kde::config::Config;
use saphirre_kde::mime::data_folders;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use zbus::Connection;
use zbus::zvariant::{OwnedObjectPath, Value};

/// An entry of the menu.
struct Entry {
    file: PathBuf,
    /// Its path below the folder, with dashes, and without the ending.
    id: String,
}

fn executable(name: &str) -> Option<PathBuf> {
    let can_run = |p: &Path| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    let path = env::var_os("PATH").unwrap_or_default();
    // An absolute name stays as it is.
    env::split_paths(&path).map(|f| f.join(name)).find(|p| can_run(p))
}

/// The program in a line like `env A=b /usr/bin/program %U`.
fn program(line: &str) -> &str {
    let word = line.split_whitespace().find(|w| *w != "env" && !w.split('/').next().unwrap_or_default().contains('='));
    word.unwrap_or_default().trim_matches('"')
}

fn entries(folder: &Path, before: &str, out: &mut Vec<Entry>) {
    let mut all: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    for file in all {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if let Some(id) = name.strip_suffix(".desktop") {
            let id = format!("{before}{id}");
            // The user's come before the system's.
            if out.iter().all(|e| e.id != id) {
                out.push(Entry { file, id });
            }
        } else if file.is_dir() {
            entries(&file, &format!("{before}{name}-"), out);
        }
    }
}

/// The entry that starts this program. If several do, the one that is named after it.
fn entry(command: &str) -> Option<Entry> {
    let name = command.rsplit('/').next()?;
    let mut all = Vec::new();
    data_folders().iter().for_each(|f| entries(&f.join("applications"), "", &mut all));
    let fits = |e: &Entry| {
        let Ok(text) = fs::read_to_string(&e.file) else { return false };
        let lines = text.lines().map(str::trim).skip_while(|l| *l != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
        let value = |key: &str| lines.clone().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim_end() == key)).map(|(_, v)| v.trim().to_owned());
        let hidden = lines.clone().any(|l| matches!(&*l.replace(' ', ""), "NoDisplay=true" | "Hidden=true"));
        let line = value("Exec").unwrap_or_default();
        let started = program(&line);
        !hidden && value("Type").as_deref() == Some("Application") && (started == command || started == name || started.contains('/') && !command.contains('/') && started.ends_with(&format!("/{name}")))
    };
    all.retain(fits);
    all.sort_by_key(|e| e.id.rsplit('.').next() != Some(name));
    all.into_iter().next()
}

/// systemd allows few characters in names.
fn escaped(name: &str) -> String {
    name.bytes().map(|c| if c.is_ascii_alphanumeric() || b":_.".contains(&c) { char::from(c).to_string() } else { format!("\\x{c:02x}") }).collect()
}

pub async fn start(bus: &Connection, command: &[String], variables: &[(String, String)]) -> Result<()> {
    let name = command.first().context("no program")?;
    let file = executable(name).with_context(|| format!("there is no program {name}"))?.to_string_lossy().into_owned();
    let entry = entry(name);
    let mut about = name.clone();
    if let Some(e) = &entry {
        let config = Config::at(&e.file.file_name().unwrap_or_default().to_string_lossy(), e.file.parent().unwrap_or(Path::new("/")).into(), Vec::new(), false);
        let text = |key: &str| config.text("Desktop Entry", key).filter(|t| !t.is_empty());
        about = [text("Name"), text("GenericName")].into_iter().flatten().collect::<Vec<_>>().join(" - ");
    }
    let mut number = [0; 16];
    getrandom(&mut number, GetRandomFlags::empty())?;
    let number: String = number.iter().map(|b| format!("{b:02x}")).collect();
    let service = format!("app-{}@{number}.service", escaped(entry.as_ref().map_or(name, |e| &e.id)));
    let good = |k: &str| !k.is_empty() && !k.starts_with(|c: char| c.is_ascii_digit()) && k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    let mut environment: Vec<String> = env::vars().filter(|(k, _)| good(k) && variables.iter().all(|(v, _)| v != k)).map(|(k, v)| format!("{k}={v}")).collect();
    environment.extend(variables.iter().map(|(k, v)| format!("{k}={v}")));
    // systemd would put variables in the place of $ and a name.
    let words: Vec<String> = std::iter::once(&file).chain(&command[1..]).map(|w| w.replace('$', "$$")).collect();
    let source = entry.map(|e| e.file.to_string_lossy().into_owned()).unwrap_or_default();
    let properties: Vec<(&str, Value)> = vec![
        ("Type", "simple".into()),
        ("ExitType", "cgroup".into()),
        ("Slice", "app.slice".into()),
        ("Description", about.into()),
        ("SourcePath", source.into()),
        ("Environment", environment.into()),
        ("ExecStart", vec![(file, words, false)].into()),
    ];
    let more: Vec<(&str, Vec<(&str, Value)>)> = Vec::new();
    let manager = Some("org.freedesktop.systemd1.Manager");
    let reply = bus.call_method(Some("org.freedesktop.systemd1"), "/org/freedesktop/systemd1", manager, "StartTransientUnit", &(&service, "fail", properties, more)).await?;
    let _job: OwnedObjectPath = reply.body().deserialize()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        assert_eq!(program("dolphin %u"), "dolphin");
        assert_eq!(program("env GDK_BACKEND=x11 \"/usr/bin/old\" -x"), "/usr/bin/old");
        assert_eq!(program("/opt/a=b/run"), "/opt/a=b/run");
        assert_eq!(program(""), "");
    }

    #[test]
    fn names() {
        assert_eq!(escaped("org.kde.kate"), "org.kde.kate");
        assert_eq!(escaped("/usr/bin/my-tool"), "\\x2fusr\\x2fbin\\x2fmy\\x2dtool");
    }
}
