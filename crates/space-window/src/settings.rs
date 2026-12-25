// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window shows, and the file where it ends up
use cxx_qt_lib::QString;
use saphirre_kde::config::{Config, system_folders};
use saphirre_kde::notify::Event;
use saphirre_kde::text::Texts;
use std::path::PathBuf;

const FILE: &str = "freespacenotifierrc";
const GROUP: &str = "General";

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type Settings = super::SettingsRust;

        #[qinvokable]
        fn title(&self) -> QString;
        #[qinvokable]
        fn words(&self, text: &QString) -> QString;
        /// What is in the file now, or what the system comes with.
        #[qinvokable]
        fn enabled(&self, built_in: bool) -> bool;
        #[qinvokable]
        fn number(&self, key: &QString, built_in: bool) -> i32;
        /// Whether that worked
        #[qinvokable]
        fn save(&self, enabled: bool, least: i32, percent: i32) -> bool;
    }
}

pub struct SettingsRust {
    texts: Texts,
    now: Config,
    built_in: Config,
}

impl Default for SettingsRust {
    fn default() -> Self {
        Self { texts: Texts::load("freespacenotifier"), now: Config::open(FILE), built_in: built_in() }
    }
}

fn built_in() -> Config { Config::at(FILE, PathBuf::from("/nonexistent"), system_folders(), false) }

fn number(config: &Config, key: &str) -> i32 {
    match key {
        "minimumSpace" => config.get(GROUP, key, 200).clamp(1, 100_000),
        _ => config.get(GROUP, key, 5).clamp(1, 30),
    }
}

fn enabled(config: &Config) -> bool { config.get(GROUP, "enableNotification", true) }

fn change(config: &mut Config, on: bool, least: i32, percent: i32) {
    config.set_unless(GROUP, "enableNotification", &on, true);
    config.set_unless(GROUP, "minimumSpace", &least, 200);
    config.set_unless(GROUP, "minimumSpacePercentage", &percent, 5);
}

impl qobject::Settings {
    fn title(&self) -> QString { QString::from(&Event::new("freespacenotifier", "").caption()) }

    fn words(&self, text: &QString) -> QString { QString::from(&self.texts.get("", &text.to_string())) }

    fn enabled(&self, built_in: bool) -> bool { enabled(if built_in { &self.built_in } else { &self.now }) }

    fn number(&self, key: &QString, built_in: bool) -> i32 { number(if built_in { &self.built_in } else { &self.now }, &key.to_string()) }

    fn save(&self, on: bool, least: i32, percent: i32) -> bool {
        let mut config = Config::open(FILE);
        change(&mut config, on, least, percent);
        config.save().map_err(|e| eprintln!("can't save the settings: {e:#}")).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_what_differs() {
        let folder = std::env::temp_dir().join(format!("space-window-{}", std::process::id()));
        let [user, system] = ["user", "system"].map(|n| folder.join(n));
        fs::create_dir_all(&user).unwrap();
        fs::create_dir_all(&system).unwrap();
        fs::write(system.join(FILE), "[General]\nminimumSpace=3000\n").unwrap();
        let open = |user: &str| Config::at(FILE, folder.join(user), vec![system.clone()], false);
        let built_in = open("nowhere");
        let all = |c: &Config| (enabled(c), number(c, "minimumSpace"), number(c, "minimumSpacePercentage"));
        let save = |on, least, percent| {
            let mut config = open("user");
            change(&mut config, on, least, percent);
            config.save().unwrap();
            assert_eq!(all(&open("user")), (on, least, percent));
            fs::read_to_string(user.join(FILE)).unwrap_or_default()
        };
        assert_eq!(all(&built_in), (true, 3000, 5));
        assert_eq!(save(true, 3000, 5), "");
        assert_eq!(save(false, 200, 5), "[General]\nenableNotification=false\nminimumSpace=200\n");
        assert_eq!(save(true, 3000, 5), "[General]\nminimumSpace=3000\n", "what the system has, not KDE's 200");
        fs::write(user.join(FILE), "[General]\nminimumSpace=0\nminimumSpacePercentage=99\n").unwrap();
        assert_eq!(all(&open("user")), (true, 1, 30), "somebody has written nonsense into it");
        fs::remove_dir_all(folder).unwrap();
    }
}
