//! Finding rices and switching to them.
use crate::model::{Kind, Rice};
use crate::theme::{self, SHELL};
use crate::{build, fingerprint};
use anyhow::{Context, Result, bail, ensure};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const SYSTEM: &str = "/usr/share/saphirre/rices";

pub struct Places { pub data: PathBuf, pub config: PathBuf, pub state: PathBuf }

impl Places {
    pub fn new() -> Result<Places> {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
        let dir = |var: &str, normal: &str| std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(normal));
        Ok(Places { data: dir("XDG_DATA_HOME", ".local/share"), config: dir("XDG_CONFIG_HOME", ".config"), state: dir("XDG_STATE_HOME", ".local/state").join("saphirre") })
    }
    pub fn rices(&self) -> PathBuf { self.data.join("saphirre/rices") }
}

/// Every rice, the user's own first. Broken ones come back as errors, so one bad folder doesn't hide the rest.
pub fn all(p: &Places) -> Vec<(String, Result<Rice>)> {
    let mut found: Vec<(String, Result<Rice>)> = Vec::new();
    for root in [p.rices(), PathBuf::from(SYSTEM)] {
        let mut names: Vec<_> = fs::read_dir(&root).into_iter().flatten().flatten()
            .filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for n in names {
            if !n.starts_with('.') && !found.iter().any(|(id, _)| *id == n) {
                let rice = Rice::load(&root.join(&n));
                found.push((n, rice));
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

pub fn find(p: &Places, id: &str) -> Result<Rice> {
    ensure!(crate::model::valid_id(id), "{id:?} is not a rice id");
    for root in [p.rices(), PathBuf::from(SYSTEM)] {
        if root.join(id).is_dir() { return Rice::load(&root.join(id)); }
    }
    bail!("there is no rice called {id}; see: saphirre-rice list")
}

fn quiet(program: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(program).args(args).stdin(Stdio::null()).output().with_context(|| format!("could not start {program}"))?;
    ensure!(out.status.success(), "{program} failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn set(file: &str, group: &str, key: &str, value: &str) -> Result<()> {
    quiet("kwriteconfig6", &["--notify", "--file", file, "--group", group, "--key", key, value]).map(drop)
}

/// The rice in use, as (id, name of the generated files), if the desktop still uses one.
pub fn current() -> Option<(String, String)> {
    let package = quiet("kreadconfig6", &["--file", "kdeglobals", "--group", "KDE", "--key", "LookAndFeelPackage"]).ok()?;
    let name = package.strip_prefix("org.saphirre.")?.to_string();
    // rice-ID for the system's, rice-ID.1a2b3c4d for the user's.
    let id = name.strip_prefix("rice-")?.split('.').next()?.to_string();
    Some((id, name))
}

/// Files that together are the look. Copied before every switch, for `back`.
const LOOK: &[&str] = &["kdeglobals", "kwinrc", "plasmarc", "kcminputrc", "ksplashrc", "konsolerc", "kscreenlockerrc", "plasmashellrc"];
fn layout_file() -> String { format!("plasma-{SHELL}-appletsrc") }

fn copy_look(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for f in LOOK.iter().map(|f| f.to_string()).chain([layout_file()]) {
        match fs::copy(from.join(&f), to.join(&f)) {
            Ok(_) => {}
            // Not there before means not there afterwards.
            Err(e) if e.kind() == ErrorKind::NotFound => match fs::remove_file(to.join(&f)) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            },
            Err(e) => return Err(e).with_context(|| format!("could not copy {f}")),
        }
    }
    Ok(())
}

/// Names of generated files: the system's rices are built into the package, the user's into the home folder.
/// The user's carry a fingerprint, because KDE keeps using what it has loaded under a name.
fn prepare(p: &Places, rice: &Rice) -> Result<String> {
    if rice.dir.starts_with(SYSTEM) { return Ok(format!("rice-{}", rice.id)); }
    let name = format!("rice-{}.{}", rice.id, fingerprint(rice)?);
    build(rice, &name, &p.data)?;
    Ok(name)
}

/// Remove generated files of older versions of a user's rice.
fn tidy(p: &Places, id: &str, keep: Option<&str>) {
    let ours = |n: &str| n.strip_prefix(&format!("rice-{id}.")).is_some_and(|r| r.len() >= 8 && r.as_bytes()[..8].iter().all(u8::is_ascii_hexdigit));
    for (dir, before) in [("plasma/desktoptheme", ""), ("aurorae/themes", ""), ("color-schemes", ""), ("konsole", ""), ("wallpapers", ""),
        ("org.kde.syntax-highlighting/themes", ""), ("union/styles", ""), ("plasma/look-and-feel", "org.saphirre.")] {
        for e in fs::read_dir(p.data.join(dir)).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            let Some(n) = file.strip_prefix(before) else { continue };
            if ours(n) && !keep.is_some_and(|k| n.starts_with(k)) {
                let _ = if e.path().is_dir() { fs::remove_dir_all(e.path()) } else { fs::remove_file(e.path()) };
            }
        }
    }
}

fn plasma_running() -> bool { quiet("qdbus6", &["org.kde.plasmashell", "/PlasmaShell"]).is_ok() }

pub struct Options { pub allow_code: bool, pub keep_panels: bool }

pub fn apply(p: &Places, rice: &Rice, o: &Options) -> Result<()> {
    let code = rice.code();
    ensure!(rice.m.kind == Kind::Theme || code.is_empty() || o.allow_code,
        "{} is a full rice: it contains programs ({}) that can do anything you can do. If you trust {}, run this again with --allow-code",
        rice.m.name, code.join(", "), if rice.m.author.is_empty() { "its author" } else { &rice.m.author });
    let name = prepare(p, rice)?;
    let before = p.state.join("look-before");
    copy_look(&p.config, &before)?;
    switch(p, rice, &name, o).inspect_err(|_| eprintln!("Something went wrong halfway. To return to the look from before: saphirre-rice back"))?;
    tidy(p, &rice.id, Some(&name));
    Ok(())
}

fn switch(p: &Places, rice: &Rice, name: &str, o: &Options) -> Result<()> {
    // Read before anything changes: it says which widgets the user added.
    let old = current().and_then(|(id, _)| find(p, &id).ok()).map(|r| r.m.panels).unwrap_or_default();
    link_code(p, rice)?;
    // KDE's own tool sets what it knows and tells running programs about it.
    quiet("plasma-apply-lookandfeel", &["--apply", &theme::package(name)])?;
    for (file, group, key, value) in theme::settings(rice, name) { set(file, group, key, &value)?; }
    set("kdeglobals", "KDE", "LookAndFeelPackage", &theme::package(name))?;
    let _ = quiet("qdbus6", &["org.kde.KWin", "/KWin", "org.kde.KWin.reconfigure"]);
    announce();
    if plasma_running() {
        if let Some(w) = theme::wallpaper(rice, name) {
            let at = [p.data.join("wallpapers").join(&w), Path::new("/usr/share/wallpapers").join(&w)].into_iter().find(|d| d.exists());
            if let Some(at) = at { quiet("plasma-apply-wallpaperimage", &[&at.to_string_lossy()])?; }
        }
        if !rice.m.panels.is_empty() && !o.keep_panels {
            let script = theme::panel_script(&rice.m.panels, Some(&old));
            quiet("qdbus6", &["org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell.evaluateScript", &script])?;
        }
    }
    Ok(())
}

/// Tell running programs that colours, fonts, style and settings changed, the way KDE's settings pages do.
fn announce() {
    for what in ["0", "1", "2", "3"] {
        let _ = quiet("dbus-send", &["--session", "--type=signal", "/KGlobalSettings", "org.kde.KGlobalSettings.notifyChange", &format!("int32:{what}"), "int32:0"]);
    }
}

/// Widgets and shell files of a full rice are linked into place, and those of the rice before are taken away.
fn link_code(p: &Places, rice: &Rice) -> Result<()> {
    let (widgets, shells) = (p.data.join("plasma/plasmoids"), p.data.join("plasma/shells"));
    for dir in [&widgets, &shells] {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            if fs::read_link(e.path()).is_ok_and(|to| to.starts_with(p.rices()) || to.starts_with(SYSTEM)) { fs::remove_file(e.path())?; }
        }
    }
    if rice.m.kind != Kind::Full { return Ok(()); }
    let link = |from: PathBuf, to: PathBuf| -> Result<()> {
        ensure!(fs::symlink_metadata(&to).is_err(), "{} is in the way; it was not made by a rice, so it stays", to.display());
        fs::create_dir_all(to.parent().context("no folder")?)?;
        std::os::unix::fs::symlink(&from, &to).map_err(Into::into)
    };
    for e in fs::read_dir(rice.dir.join("widgets")).into_iter().flatten().flatten() {
        link(e.path(), widgets.join(e.file_name()))?;
    }
    if rice.dir.join("shell").is_dir() { link(rice.dir.join("shell"), shells.join(SHELL))?; }
    Ok(())
}

/// Return to the look before the last switch. Doing it twice returns to the newer one.
pub fn back(p: &Places) -> Result<()> {
    let (before, now) = (p.state.join("look-before"), p.state.join("look-now"));
    ensure!(before.is_dir(), "there is no earlier look to go back to");
    let running = plasma_running();
    // Plasma writes its panels when it quits, so it has to be gone before they are replaced.
    if running { let _ = quiet("systemctl", &["--user", "stop", "plasma-plasmashell.service"]); }
    let result = copy_look(&p.config, &now).and_then(|()| copy_look(&before, &p.config)).and_then(|()| copy_look(&now, &before));
    if running { let _ = quiet("systemctl", &["--user", "start", "plasma-plasmashell.service"]); }
    result?;
    if let Some((id, _)) = current() {
        if let Ok(rice) = find(p, &id) && rice.m.kind == Kind::Full { link_code(p, &rice)?; }
    }
    announce();
    let _ = quiet("qdbus6", &["org.kde.KWin", "/KWin", "org.kde.KWin.reconfigure"]);
    Ok(())
}

pub fn remove(p: &Places, id: &str) -> Result<()> {
    ensure!(crate::model::valid_id(id), "{id:?} is not a rice id");
    let dir = p.rices().join(id);
    ensure!(dir.is_dir(), "{id} is not one of your own rices");
    ensure!(current().is_none_or(|(now, _)| now != id), "{id} is in use; switch to another rice first");
    fs::remove_dir_all(&dir)?;
    tidy(p, id, None);
    Ok(())
}
