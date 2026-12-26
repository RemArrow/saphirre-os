// SPDX-FileCopyrightText: 2013 Abdurrahman AVCI <abdurrahmanavci@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! The settings of the login, in KDE's files, and the sessions that one can choose
use saphirre_kde::config::{Config, INSIDE};
use saphirre_kde::mime::data_folders;
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const DEFAULTS: &str = "/usr/lib/plasmalogin/defaults.conf";
const FOLDERS: [&str; 2] = ["/usr/lib/plasmalogin/plasmalogin.conf.d", "/etc/plasmalogin.conf.d"];
const FILE: &str = "/etc/plasmalogin.conf";

pub struct Settings(Config);

fn files_in(folder: &str) -> Vec<PathBuf> {
    let mut all: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path()).filter(|f| f.is_file()).collect();
    all.sort();
    all
}

impl Settings {
    pub fn now() -> Self { Self(Config::of(&Self::files())) }

    /// The last one has the last word.
    pub fn files() -> Vec<PathBuf> { [DEFAULTS.into()].into_iter().chain(FOLDERS.iter().flat_map(|f| files_in(f))).chain([FILE.into()]).collect() }

    /// How the login screen begins: with this user, this session, and a clock
    pub fn chosen(&self) -> (String, String, bool) {
        let text = |key| self.0.get("Greeter", key, String::new());
        (text("PreselectedUser"), text("PreselectedSession"), self.0.get("Greeter", "ShowClock", true))
    }

    pub fn path(&self) -> String { self.0.get("Users", "DefaultPath", "/usr/local/bin:/usr/bin:/bin".to_owned()) }

    pub fn namespaces(&self) -> Vec<String> { self.0.get("General", "Namespaces", Vec::new()) }

    pub fn log(&self, is_x11: bool) -> String {
        let (group, name) = if is_x11 { ("X11", "xorg") } else { ("Wayland", "wayland") };
        self.0.get(group, "SessionLogFile", format!(".local/share/plasmalogin/{name}-session.log"))
    }

    /// Who logs in at this seat without a password, and with which session. A seat can have its own answer.
    pub fn automatic(&self, seat: &str, is_first: bool) -> Option<(String, String)> {
        let everywhere = self.0.get("Autologin", "Relogin", false);
        let own = format!("Autologin{INSIDE}{seat}");
        let group = if self.0.keys(&own).is_empty() { "Autologin" } else { &own };
        if !is_first && !self.0.get(group, "Relogin", everywhere) {
            return None;
        }
        let text = |key| self.0.get(group, key, String::new());
        Some((text("User"), text("Session"))).filter(|(user, _)| !user.is_empty())
    }
}

#[derive(Debug, PartialEq)]
pub struct Session {
    pub is_x11: bool,
    pub file: PathBuf,
    pub command: String,
    pub desktops: String,
    /// The name in the user's language
    pub title: String,
}

fn executable(name: &str) -> bool {
    let can_run = |p: &Path| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    if name.contains('/') {
        return Path::new(name).is_absolute() && can_run(Path::new(name));
    }
    std::env::split_paths(&Settings::now().path()).any(|dir| can_run(&dir.join(name)))
}

impl Session {
    pub fn find(name: &str, is_x11: bool) -> Option<Self> { Self::find_in(&data_folders(), name, is_x11) }

    fn find_in(folders: &[PathBuf], name: &str, is_x11: bool) -> Option<Self> {
        // Not somewhere else
        if name.is_empty() || Path::new(name).file_name() != Some(name.as_ref()) {
            return None;
        }
        let name = if name.ends_with(".desktop") { name.to_owned() } else { format!("{name}.desktop") };
        let kind = if is_x11 { "xsessions" } else { "wayland-sessions" };
        let folder = folders.iter().map(|f| f.join(kind)).find(|f| f.join(&name).is_file())?;
        let entry = Config::at(&name, folder.clone(), Vec::new(), false);
        let title = entry.translated("Desktop Entry", "Name").filter(|t| !t.is_empty()).unwrap_or_else(|| name.trim_end_matches(".desktop").to_owned());
        let text = |key| entry.get("Desktop Entry", key, String::new());
        let check = text("TryExec");
        if entry.get("Desktop Entry", "Hidden", false) || (!check.is_empty() && !executable(&check)) {
            return None;
        }
        let command = text("Exec").replace("%%", "%");
        if command.contains('\0') || shlex::split(&command)?.first()?.is_empty() {
            return None;
        }
        // The file separates them in another way than programs expect it.
        let desktops = text("DesktopNames").split([';', ':']).filter(|d| !d.is_empty()).collect::<Vec<_>>().join(":");
        Some(Self { is_x11, file: folder.join(name), command, desktops, title })
    }

    /// Settings don't say which kind it is.
    pub fn any(name: &str) -> Option<Self> { Self::find(name, false).or_else(|| Self::find(name, true)) }

    /// All that somebody can choose: the desktop first, the others by their names. No two have the same title.
    pub fn all() -> Vec<Self> { Self::all_in(&data_folders()) }

    fn all_in(folders: &[PathBuf]) -> Vec<Self> {
        let mut all = Vec::new();
        for (kind, is_x11) in [("wayland-sessions", false), ("xsessions", true)] {
            let names: BTreeSet<_> = folders.iter().flat_map(|f| fs::read_dir(f.join(kind)).into_iter().flatten().flatten()).filter_map(|f| f.file_name().into_string().ok()).filter(|n| n.ends_with(".desktop")).collect();
            all.extend(names.iter().filter_map(|n| Self::find_in(folders, n, is_x11)));
        }
        all.sort_by_key(|s| (!s.name().starts_with("plasma"), s.title.to_lowercase(), s.is_x11));
        for i in 1..all.len() {
            let is_taken = |title: &str| all[..i].iter().any(|s| s.title == title);
            if is_taken(&all[i].title) {
                let kind = if all[i].is_x11 { "X11" } else { "Wayland" };
                let title = [format!("{} ({kind})", all[i].title)].into_iter().chain((2..).map(|n| format!("{} ({kind}) ({n})", all[i].title))).find(|t| !is_taken(t));
                all[i].title = title.unwrap_or_default();
            }
        }
        all
    }

    pub fn name(&self) -> &str { self.file.file_name().and_then(|n| n.to_str()).unwrap_or_default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_logs_in() {
        let folder = std::env::temp_dir().join(format!("login-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let settings = |texts: &[&str]| {
            let files: Vec<_> = (0..texts.len()).map(|i| folder.join(i.to_string())).collect();
            files.iter().zip(texts).for_each(|(f, t)| fs::write(f, t).unwrap());
            Settings(Config::of(&files))
        };
        let anna = Some(("anna".to_owned(), "plasma".to_owned()));
        let all = settings(&["[Autologin]\nUser=ben\nSession=plasma\n", "[Autologin]\nUser=anna\n"]);
        assert_eq!((all.automatic("seat0", true), all.automatic("seat0", false)), (anna.clone(), None));
        let all = settings(&["[Autologin]\nUser=anna\nSession=plasma\nRelogin=true\n[Autologin][seat1]\nRelogin=false\nUser=ben\nSession=x\n[Autologin][seat2]\nSession=x\n"]);
        assert_eq!(all.automatic("seat0", false), anna);
        assert_eq!((all.automatic("seat1", true), all.automatic("seat1", false)), (Some(("ben".into(), "x".into())), None));
        assert_eq!(all.automatic("seat2", true), None);
        assert_eq!(settings(&[]).automatic("seat0", true), None);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn sessions() {
        let folder = std::env::temp_dir().join(format!("sessions-{}", std::process::id()));
        let of = folder.join("wayland-sessions");
        fs::create_dir_all(&of).unwrap();
        fs::write(of.join("plasma.desktop"), "[Desktop Entry]\nName=Plasma\nExec=start --now\nTryExec=sh\nDesktopNames=KDE;Saphirre;\n").unwrap();
        fs::write(of.join("empty.desktop"), "[Desktop Entry]\nName=Empty\n").unwrap();
        fs::write(folder.join("outside.desktop"), "[Desktop Entry]\nExec=evil\n").unwrap();
        let find = |name, is_x11| Session::find_in(&["/no/folder".into(), folder.clone()], name, is_x11);
        let plasma = || Some(Session { is_x11: false, file: of.join("plasma.desktop"), command: "start --now".into(), desktops: "KDE:Saphirre".into(), title: "Plasma".into() });
        assert_eq!((find("plasma", false), find("plasma.desktop", false), find("plasma", true)), (plasma(), plasma(), None));
        for (kind, name, title) in [("wayland-sessions", "a", "Same"), ("wayland-sessions", "b", "Same"), ("xsessions", "a", "Same"), ("xsessions", "c", "a last one")] {
            fs::create_dir_all(folder.join(kind)).unwrap();
            fs::write(folder.join(kind).join(format!("{name}.desktop")), format!("[Desktop Entry]\nName={title}\nExec=x\n")).unwrap();
        }
        for (name, line) in [("hidden", "Hidden=true"), ("absent", "TryExec=no-such-session"), ("folder", "TryExec=/usr"), ("broken", "Exec=\"unfinished")] {
            fs::write(of.join(format!("{name}.desktop")), format!("[Desktop Entry]\nName=Gone\nExec=x\n{line}\n")).unwrap();
            assert!(find(name, false).is_none(), "{name}");
        }
        let titles: Vec<_> = Session::all_in(&[folder.clone(), folder.clone()]).iter().map(|s| (s.name().to_owned(), s.title.clone())).collect();
        let titles: Vec<_> = titles.iter().map(|(n, t)| (&**n, &**t)).collect();
        assert_eq!(titles, [("plasma.desktop", "Plasma"), ("c.desktop", "a last one"), ("a.desktop", "Same"), ("b.desktop", "Same (Wayland)"), ("a.desktop", "Same (X11)")]);
        assert!(["", "empty", "other", "../outside", "..", "../outside.desktop"].iter().all(|n| find(n, false).is_none()));
        fs::remove_dir_all(folder).unwrap();
    }
}
