// SPDX-FileCopyrightText: 2019 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! The variables that all programs of the desktop find when they start.
use anyhow::{Context, Result};
use saphirre_kde::config::Config;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

/// Prints the variables that are there after some scripts have run.
const SOURCE: &str = "/usr/lib/plasma-sourceenv.sh";
const FORMATS: [&str; 14] = [
    "LANG", "LC_ADDRESS", "LC_COLLATE", "LC_CTYPE", "LC_IDENTIFICATION", "LC_MONETARY", "LC_MESSAGES", "LC_MEASUREMENT", "LC_NAME", "LC_NUMERIC", "LC_PAPER", "LC_TELEPHONE",
    "LC_TIME", "LC_ALL",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Environment(pub BTreeMap<String, String>);

/// Those of a shell only mean something in there.
fn is_of_shell(name: &str) -> bool { name == "_" || name == "SHELL" || name.starts_with("SHLVL") }

fn is_of_snap(name: &str) -> bool { name == "SNAP" || name.starts_with("SNAP_") }

/// They belong to one session, and can be left over from an earlier one.
pub fn is_of_session(name: &str) -> bool { ["DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET"].contains(&name) || name.starts_with("XDG_") }

/// systemd and the bus don't take all of them.
fn is_proper(name: &str) -> bool { name.chars().enumerate().all(|(i, c)| c == '_' || if i == 0 { c.is_alphabetic() } else { c.is_alphanumeric() }) && !name.is_empty() }

fn is_plain(value: &str) -> bool { !value.chars().any(|c| matches!(c, '\u{1}'..='\u{1f}' | '\u{7f}') && c != '\n' && c != '\t') }

impl Environment {
    pub fn now() -> Self { Self(env::vars_os().map(|(k, v)| (k.to_string_lossy().into(), v.to_string_lossy().into())).collect()) }

    pub fn get(&self, name: &str) -> Option<&str> { self.0.get(name).map(String::as_str).filter(|v| !v.is_empty()) }

    pub fn set(&mut self, name: &str, value: impl Into<String>) { self.0.insert(name.into(), value.into()); }

    /// Scripts of the system and the user, `plasma-workspace/env/*.sh`. The user's come last.
    pub fn run_scripts(&mut self) -> Result<()> {
        let places = Places::new(self);
        let mut scripts = Vec::new();
        for folder in places.system.iter().rev().chain([&places.config]) {
            let folder = folder.join("plasma-workspace/env");
            let mut own: Vec<_> = fs::read_dir(&folder).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.is_file() && p.to_string_lossy().ends_with(".sh")).collect();
            own.retain(|p| rustix::fs::access(p, rustix::fs::Access::READ_OK).is_ok());
            own.sort_by_key(|p| p.file_name().map(|n| (n.to_string_lossy().to_lowercase(), n.to_owned())));
            scripts.extend(own);
        }
        if scripts.is_empty() {
            return Ok(());
        }
        let output = Command::new("/bin/sh").arg(SOURCE).args(scripts).env_clear().envs(&self.0).stdin(Stdio::null()).stderr(Stdio::inherit()).output().context("the user's scripts don't run")?;
        let all = output.stdout.split(|b| *b == 0).map(String::from_utf8_lossy);
        for (name, value) in all.filter_map(|l| l.split_once('=').map(|(k, v)| (k.to_owned(), v.to_owned()))).filter(|(k, _)| !k.is_empty() && !is_of_shell(k)) {
            self.0.insert(name, value);
        }
        Ok(())
    }

    /// Programs find KDE's settings, menus and plugins with these.
    pub fn add_desktop(&mut self) {
        let user = rustix::process::getuid().as_raw().to_string();
        let all = [
            ("KDE_FULL_SESSION", "true"), ("KDE_SESSION_VERSION", "6"), ("KDE_SESSION_UID", &*user), ("XDG_CURRENT_DESKTOP", "KDE"), ("XDG_SESSION_TYPE", "wayland"),
            // Every program is on its own for systemd.
            ("KDE_APPLICATIONS_AS_SCOPE", "1"),
            ("XDG_MENU_PREFIX", "plasma-"),
            // Programs wait for the compositor if it starts anew.
            ("QT_WAYLAND_RECONNECT", "1"),
            // Without it, windows of Java programs are empty.
            ("_JAVA_AWT_WM_NONREPARENTING", "1"),
        ];
        all.iter().for_each(|(name, value)| self.set(name, *value));
        self.add_defaults();
    }

    /// The login screen isn't a whole desktop, so Qt has to be told whose settings and look it uses.
    pub fn add_login_screen(&mut self) {
        for (name, value) in [("QT_WAYLAND_RECONNECT", "1"), ("QT_AUTO_SCREEN_SCALE_FACTOR", "0"), ("QT_QPA_PLATFORMTHEME", "kde"), ("KDE_APPLICATIONS_AS_SCOPE", "1")] {
            self.set(name, value);
        }
        self.add_defaults();
    }

    /// What the global theme wants comes before the settings of the system.
    fn add_defaults(&mut self) {
        let places = Places::new(self);
        self.set("XDG_CONFIG_DIRS", format!("{}:{}", places.defaults().display(), self.get("XDG_CONFIG_DIRS").unwrap_or("/etc/xdg")));
    }

    /// The language and the formats that the user has chosen
    pub fn add_language(&mut self) -> Result<()> {
        let mut settings = Places::new(self).config("plasma-localerc");
        for (group, name) in FORMATS.map(|f| ("Formats", f)).into_iter().chain([("Translations", "LANGUAGE")]) {
            if let Some(value) = settings.text(group, name).filter(|v| !v.is_empty()) {
                self.set(name, value);
            }
        }
        if let Some(language) = self.get("LANG").filter(|_| settings.text("Formats", "LANG").is_none()) {
            settings.set("Formats", "LANG", &language.to_owned());
            settings.save()?;
        }
        Ok(())
    }

    /// For the bus and for systemd, which starts all programs. It takes fewer kinds of values.
    pub fn for_others(&self) -> (BTreeMap<&str, &str>, Vec<String>) {
        let all: BTreeMap<_, _> = self.0.iter().map(|(k, v)| (&**k, &**v)).filter(|(k, _)| is_proper(k) && !is_of_shell(k) && !is_of_snap(k)).collect();
        let lines = all.iter().filter(|(_, v)| is_plain(v)).map(|(k, v)| format!("{k}={v}")).collect();
        (all, lines)
    }
}

/// Folders, as programs will find them with these variables
pub struct Places {
    pub config: PathBuf,
    pub state: PathBuf,
    pub system: Vec<PathBuf>,
    data: Vec<PathBuf>,
}

impl Places {
    pub fn new(all: &Environment) -> Self {
        let home = PathBuf::from(all.get("HOME").unwrap_or("/"));
        let own = |name: &str, usual: &str| all.get(name).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(usual));
        let many = |name: &str, usual: &str| -> Vec<PathBuf> { all.get(name).unwrap_or(usual).split(':').map(PathBuf::from).filter(|p| p.is_absolute()).collect() };
        Self {
            config: own("XDG_CONFIG_HOME", ".config"),
            state: own("XDG_STATE_HOME", ".local/state"),
            system: many("XDG_CONFIG_DIRS", "/etc/xdg"),
            data: [own("XDG_DATA_HOME", ".local/share")].into_iter().chain(many("XDG_DATA_DIRS", "/usr/local/share:/usr/share")).collect(),
        }
    }

    pub fn config(&self, name: &str) -> Config { Config::at(name, self.config.clone(), self.system.clone(), true) }

    /// What the global theme wants
    pub fn defaults(&self) -> PathBuf { self.config.join("kdedefaults") }

    pub fn data(&self, name: &str) -> Option<PathBuf> { self.data.iter().map(|f| f.join(name)).find(|f| f.exists()) }

    /// The file of a colour scheme, and whether it has exactly this name. KDE only guesses: `Foo's own` is in `FoosOwn.colors`,
    /// and there may be anything in front of that.
    pub fn scheme(&self, name: &str) -> Option<(PathBuf, bool)> {
        let guess = format!("{}.colors", guess(name));
        let folders = || self.data.iter().map(|f| f.join("color-schemes"));
        let mut all = folders().flat_map(|f| {
            let mut names: Vec<_> = fs::read_dir(&f).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.to_string_lossy().ends_with(&guess)).collect();
            names.sort();
            names
        });
        let exact = || folders().map(|f| f.join(format!("{name}.colors"))).find(|f| f.is_file() && Path::new(name).components().count() == 1);
        all.next().map(|f| (f, false)).or_else(|| exact().map(|f| (f, true)))
    }
}

/// Without odd characters, and with a capital letter after each of them
fn guess(name: &str) -> String {
    let (mut new, mut is_start) = (String::new(), true);
    for c in name.chars().filter(|c| *c != '\'') {
        if c.is_alphanumeric() || c == '_' {
            if is_start { new.extend(c.to_uppercase()) } else { new.push(c) }
            is_start = false;
        } else {
            is_start = true;
        }
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_gets_what() {
        let all = [("PATH", "/usr/bin"), ("SHELL", "/bin/zsh"), ("SHLVL", "2"), ("_", "x"), ("SNAP_NAME", "a"), ("A", "a\u{1b}[0m"), ("B", "two\nlines"), ("BASH_FUNC_x%%", "()"), ("1A", "b")];
        let all = Environment(all.map(|(k, v)| (k.into(), v.into())).into());
        let (bus, systemd) = all.for_others();
        assert_eq!(bus.into_keys().collect::<Vec<_>>(), ["A", "B", "PATH"]);
        assert_eq!(systemd, ["B=two\nlines", "PATH=/usr/bin"]);
        assert!(is_of_session("XDG_SEAT") && is_of_session("DISPLAY") && !is_of_session("PATH"));
    }

    #[test]
    fn names_of_schemes() {
        assert_eq!(["BreezeDark", "Foo's own", "rice-onyx", "a, b.c", "breeze_x"].map(guess), ["BreezeDark", "FoosOwn", "RiceOnyx", "ABC", "Breeze_x"]);
    }
}
