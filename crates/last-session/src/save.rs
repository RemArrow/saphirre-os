// SPDX-FileCopyrightText: 2016 Eike Hein <hein@kde.org>
// SPDX-FileCopyrightText: 2023 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2023 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later AND GPL-3.0-or-later

//! Finds the entry in the menu for each window, and writes these down.
use crate::windows::{self, Window};
use crate::{ENDING, ENTRY, GENERAL, LIST, SETTINGS, is_in_menu};
use anyhow::{Context, Result};
use saphirre_kde::config::Config;
use saphirre_kde::openers::{Openers, Program, short};
use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;
use std::{fs, thread};

/// Somebody waits for the end of the session. What isn't known by then doesn't come back.
const PATIENCE: Duration = Duration::from_secs(10);
/// Programs that only run others. Their first argument says which one it is.
const RUNNER: &str = "perl";

pub fn save() -> Result<()> {
    let (tell, told) = mpsc::channel();
    // The compositor can hang, and windows can name files on a disk that does.
    thread::spawn(move || {
        let ids = || -> Result<Vec<_>> {
            let (windows, all) = (windows::all()?, Openers::programs());
            Ok(windows.iter().map(|w| entry(w, &all).map(|p| p.id.clone())).collect())
        };
        tell.send(ids())
    });
    let ids = told.recv_timeout(PATIENCE).context("nobody says which windows there are")??;
    let left_out: String = Config::open(SETTINGS).get(GENERAL, "excludeApps", String::new());
    let mut seen: HashSet<&str> = left_out.split([',', ':']).collect();
    let mut list = Config::state(LIST);
    list.groups().iter().for_each(|g| list.delete_group(g));
    for (n, id) in ids.iter().enumerate() {
        if let Some(id) = id.as_deref().filter(|id| seen.insert(id)) {
            list.set(&n.to_string(), ENTRY, &id.to_owned());
        }
    }
    list.save()
}

fn is_same(a: &str, b: &str) -> bool { !a.is_empty() && a.to_lowercase() == b.to_lowercase() }

/// The entry in the menu that a window belongs to
fn entry<'a>(window: &Window, all: &'a Openers) -> Option<&'a Program> {
    let (id, class) = (&*window.program, &*window.class);
    if id.is_empty() {
        return if class.is_empty() { None } else { of_process(window.process, all) };
    }
    let own = format!("{id}{ENDING}");
    // This is what the name is meant for. KDE's asks first who else says that such windows are its own, and so a window of
    // Gwenview belongs to a helper that isn't in the menu.
    let exact = all.all.iter().find(|p| p.id == own && is_in_menu(p));
    let by_class = |class: &str| best(all, class, |p| is_same(&p.text("StartupWMClass"), class));
    if let Some(program) = exact.or_else(|| by_class(class)).or_else(|| by_class(id)) {
        return Some(program);
    } else if id.starts_with('/') && let Some(file) = [id, &own].into_iter().find(|f| f.ends_with(ENDING) && Path::new(f).exists()) {
        return of_file(file, all);
    }
    let by_name = || best(all, id, |p| is_in_menu(p) && is_same(&p.name(), id));
    best(all, id, |p| is_same(&p.short(), id)).or_else(by_name).or_else(|| of_process(window.process, all))
}

/// Of all that fit, one whose name begins with this, or else one that the menu shows. KDE's takes any.
fn best<'a>(all: &'a Openers, name: &str, fits: impl Fn(&Program) -> bool) -> Option<&'a Program> {
    let name = name.to_lowercase();
    all.all.iter().filter(|p| p.is_shown() && fits(p)).min_by_key(|p| (!p.id.to_lowercase().starts_with(&name), !is_in_menu(p), &p.id))
}

/// An entry that is somewhere else can only be started if the menu has one with this name.
fn of_file<'a>(file: &str, all: &'a Openers) -> Option<&'a Program> {
    all.all.iter().find(|p| p.file.as_os_str() == file).or_else(|| {
        Program::read(Path::new(file), String::new())?;
        all.named(&short(file)).map(|n| &all.all[n])
    })
}

fn of_process(process: u32, all: &Openers) -> Option<&Program> {
    if process == 0 {
        return None;
    }
    let read = |name: &str| fs::read(format!("/proc/{process}/{name}")).map(|b| String::from_utf8_lossy(&b).into_owned());
    of_variables(&read("environ").unwrap_or_default(), all).unwrap_or_else(|| {
        let line = read("cmdline").ok()?;
        of_line(line.replace('\0', " ").trim(), all)
    })
}

/// Snaps and AppImages say there what they are. Nothing if there is no such variable, or one that leads nowhere.
fn of_variables<'a>(variables: &str, all: &'a Openers) -> Option<Option<&'a Program>> {
    let (name, value) = variables.split('\0').filter_map(|v| v.split_once('=')).find(|(n, _)| ["BAMF_DESKTOP_FILE_HINT", "APPDIR"].contains(n))?;
    if name != "APPDIR" {
        return all.all.iter().find(|p| p.file.as_os_str() == value).map(Some);
    }
    let mut files: Vec<_> = Path::new(value).is_absolute().then(|| fs::read_dir(value).ok()).flatten()?.flatten().filter_map(|f| f.path().into_os_string().into_string().ok()).collect();
    files.retain(|f| f.to_lowercase().ends_with(ENDING) && Path::new(f).is_file() && !short(f).starts_with('.'));
    files.sort_by_cached_key(|f| (f.to_lowercase(), f.clone()));
    // KDE's takes nothing else for an entry in the end.
    files.first().map(|f| of_file(f, all).filter(|_| f.ends_with(ENDING)))
}

/// By what the process was started with: as it is, without the folder, without arguments, or without both
fn of_line<'a>(line: &str, all: &'a Openers) -> Option<&'a Program> {
    let mut line = line;
    loop {
        let word = line.split(' ').next().unwrap_or_default();
        // Not if it is right below the first folder. KDE's doesn't, either.
        let folder = word.rfind('/').filter(|n| *n > 0).map(|n| n + 1);
        let forms = [Some(line), folder.map(|n| &line[n..]), Some(word), folder.map(|n| &word[n..])];
        let find = |form: &str| best(all, "", |p| !form.is_empty() && p.text("Exec") == form);
        if let Some(program) = forms.into_iter().flatten().find_map(find) {
            return Some(program);
        } else if word != RUNNER && folder.is_none_or(|n| &word[n..] != RUNNER) {
            return None;
        }
        // Without an argument, KDE's asks the same question again until it crashes.
        line = line.split_once(' ')?.1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs() {
        let folder = std::env::temp_dir().join(format!("saphirre-last-session-{}", std::process::id()));
        let mut all = Openers::programs();
        all.all.clear();
        fs::create_dir_all(&folder).unwrap();
        for (name, line) in [("b", "kate -b"), ("c", "script.py"), ("a", "app %U")] {
            let file = folder.join(format!("{name}.desktop"));
            fs::write(&file, format!("[Desktop Entry]\nType=Application\nName={name}\nExec={line}\n")).unwrap();
            all.all.push(Program::read(&file, format!("{name}.desktop")).unwrap());
        }
        let name = |found: Option<&Program>| found.map(|p| p.name());
        for (line, wanted) in [("kate -b", Some("b")), ("/usr/bin/kate -b", Some("b")), ("kate", None), ("perl script.py x", Some("c")), ("/usr/bin/perl /opt/script.py", Some("c")), ("perl", None), ("app", None), ("", None)] {
            assert_eq!(name(of_line(line, &all)).as_deref(), wanted, "{line}");
        }
        let here = folder.display();
        assert_eq!(of_variables(&format!("A=b\0APPDIR={here}"), &all).map(name), Some(Some("a".into())));
        assert_eq!(of_variables(&format!("BAMF_DESKTOP_FILE_HINT={here}/c.desktop\0APPDIR={here}"), &all).map(name), Some(Some("c".into())));
        assert!(of_variables("APPDIR=relative", &all).is_none() && of_variables("A=b", &all).is_none());
        fs::remove_dir_all(&folder).unwrap();
    }
}
