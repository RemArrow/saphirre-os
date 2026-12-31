//! Finding rices and switching to them.
use crate::model::{Kind, Rice};
use crate::share::Ask;
use crate::theme::{self, SHELL};
use crate::undo::Undo;
use crate::{build, fingerprint};
use anyhow::{Context, Result, anyhow, bail, ensure};
use saphirre_kde::config::{Config, system_folders, user_folder};
use saphirre_kde::look::{self, Package};
use saphirre_kde::say;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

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

pub(crate) fn quiet(program: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(program).args(args).stdin(Stdio::null()).output().with_context(|| format!("could not start {program}"))?;
    ensure!(out.status.success(), "{program} failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

type Setting = (&'static str, &'static str, &'static str, String);

/// Whether all of them may be changed. Otherwise a switch would end halfway.
fn check(all: &[Setting]) -> Result<()> {
    for (file, group, key, _) in all {
        let config = Config::at(file, user_folder(), system_folders(), false);
        ensure!(config.is_writable() && !config.is_fixed(group, key), "{key} in {file} may not be changed, so nothing was");
    }
    Ok(())
}

/// Write settings (file, group, key, value), and tell the programs that run.
fn set(all: &[Setting]) -> Result<()> {
    for file in all.iter().map(|s| s.0).collect::<BTreeSet<_>>() {
        let mut config = Config::at(file, user_folder(), system_folders(), false);
        for (_, group, key, value) in all.iter().filter(|s| s.0 == file) {
            ensure!(config.is_writable() && !config.is_fixed(group, key), "{key} in {file} may not be changed");
            config.set(group, key, value);
        }
        let news = say::by_group(config.changed());
        config.save()?;
        // Nobody has to be there.
        let _ = say::changed(&config.bus_path(), &news);
    }
    Ok(())
}

/// The rice in use, as (id, name of the generated files), if the desktop still uses one.
pub fn current() -> Option<(String, String)> {
    let package = Config::at("kdeglobals", user_folder(), system_folders(), false).local("KDE", "LookAndFeelPackage")?;
    let name = package.strip_prefix("org.saphirre.")?.to_string();
    // rice-ID for the system's, rice-ID.1a2b3c4d for the user's.
    let id = name.strip_prefix("rice-")?.split('.').next()?.to_string();
    Some((id, name))
}

/// Names of generated files: the system's rices are built into the package, the user's into the home folder.
/// The user's carry a fingerprint, because KDE keeps using what it has loaded under a name.
fn prepare(p: &Places, rice: &Rice) -> Result<String> {
    if rice.dir.starts_with(SYSTEM) { return Ok(format!("rice-{}", rice.id)); }
    let name = format!("rice-{}.{}", rice.id, fingerprint(rice)?);
    build(rice, &name, &p.data)?;
    Ok(name)
}

/// Remove generated files of the user's rices that neither the look in use nor going back needs.
fn tidy(p: &Places, keep: &[String]) {
    // rice-ID.1a2b3c4d, and then maybe an ending like .colors
    let version = |n: &str| -> Option<String> {
        let mut parts = n.splitn(3, '.');
        let (rice, print) = (parts.next()?, parts.next()?);
        (rice.strip_prefix("rice-").is_some_and(crate::model::valid_id) && print.len() == 8 && print.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("{rice}.{print}"))
    };
    for (dir, before) in [("plasma/desktoptheme", ""), ("aurorae/themes", ""), ("color-schemes", ""), ("konsole", ""), ("wallpapers", ""),
        ("org.kde.syntax-highlighting/themes", ""), ("union/styles", ""), ("plasma/look-and-feel", "org.saphirre.")] {
        for e in fs::read_dir(p.data.join(dir)).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            if file.strip_prefix(before).and_then(version).is_some_and(|v| !keep.contains(&v)) {
                let _ = if e.path().is_dir() { fs::remove_dir_all(e.path()) } else { fs::remove_file(e.path()) };
            }
        }
    }
}

const PLASMA: &str = "org.kde.plasmashell";

/// Whether the panels are there. Plasma has its name before that.
fn plasma_running() -> bool {
    say::has(PLASMA).unwrap_or(false) && say::ask(PLASMA, "/PlasmaShell", "org.freedesktop.DBus.Introspectable", "Introspect", &()).is_ok()
}

pub(crate) fn script(text: &str) -> Result<String> { look::script(text).map(|said| said.trim().to_string()).map_err(|e| anyhow!("Plasma did not do it: {}", e.text)) }

/// Plasma writes its panels to disk up to ten seconds late, but at once when a widget goes.
fn write_layout() {
    if plasma_running() { let _ = script("var p = panels(); if (p.length) p[0].addWidget('org.kde.plasma.panelspacer').remove();"); }
}

fn wait_for(what: &str, seconds: u64, done: impl Fn() -> bool) -> Result<()> {
    let end = Instant::now() + Duration::from_secs(seconds);
    while !done() {
        ensure!(Instant::now() < end, "{what}");
        sleep(Duration::from_millis(100));
    }
    Ok(())
}

const UNIT: &str = "plasma-plasmashell.service";

/// Stop Plasma's panels and desktop. Returns whether systemd runs them, for starting them again.
fn stop_plasma() -> Result<bool> {
    let managed = quiet("systemctl", &["--user", "is-active", UNIT]).is_ok();
    if managed { quiet("systemctl", &["--user", "stop", UNIT])?; } else { quiet("kquitapp6", &["plasmashell"])?; }
    wait_for("Plasma did not stop, so nothing was changed", 10, || !plasma_running())?;
    Ok(managed)
}

fn start_plasma(managed: bool) -> Result<()> {
    if managed { quiet("systemctl", &["--user", "start", UNIT])?; } else {
        Command::new("setsid").args(["-f", "plasmashell"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    }
    wait_for("the panels did not come back; to start them: systemctl --user restart plasma-plasmashell", 20, plasma_running)
}

pub struct Options { pub allow_code: bool, pub keep_panels: bool }

pub fn apply(p: &Places, rice: &Rice, o: &Options) -> Result<()> {
    ensure!(rice.m.kind == Kind::Theme || rice.code().is_empty() || o.allow_code, Ask::code(rice));
    let name = prepare(p, rice)?;
    let package = theme::package(&name);
    let look = Package::find(&package).with_context(|| format!("{package} is not there"))?;
    let mut settings = theme::settings(rice, &name);
    settings.push(("kdeglobals", "KDE", "LookAndFeelPackage", package));
    check(&settings)?;
    let undo = Undo::of(p);
    write_layout();
    undo.start(p)?;
    let result = switch(p, rice, &name, &look, &settings, o);
    write_layout();
    undo.finish(p)?;
    result.context("something went wrong halfway; to return to the look from before: saphirre-rice back")?;
    // Now that the panels are written down, widgets that nothing uses any more can go.
    link_code(p, Some(rice))?;
    tidy(p, &[undo.names(), vec![name]].concat());
    Ok(())
}

fn switch(p: &Places, rice: &Rice, name: &str, look: &Package, settings: &[Setting], o: &Options) -> Result<()> {
    link_code(p, Some(rice))?;
    // This sets what a global theme can say, and tells running programs about it.
    look::apply(look, false, false)?;
    set(settings)?;
    reconfigure();
    announce();
    if plasma_running() {
        if let Some(w) = theme::wallpaper(rice, name) {
            let at = [p.data.join("wallpapers").join(&w), Path::new("/usr/share/wallpapers").join(&w)].into_iter().find(|d| d.exists());
            if let Some(at) = at { look::wallpaper(&at.to_string_lossy(), None).map_err(|e| anyhow!(e))?; }
        }
        if !rice.m.panels.is_empty() && !o.keep_panels {
            let said = script(&theme::panel_script(&rice.m.panels, true))?;
            ensure!(said.lines().any(|l| l == "done"), "Plasma could not set up the panels: {said}");
        }
    }
    Ok(())
}

fn reconfigure() { let _ = say::ask("org.kde.KWin", "/KWin", "org.kde.KWin", "reconfigure", &()); }

/// Tell running programs that colours, style, settings and fonts changed, the way KDE's settings pages do.
fn announce() {
    let _ = say::tell("/KDEPlatformTheme", "org.kde.KDEPlatformTheme", "refreshFonts", &());
    for what in [0, 2, 3] { let _ = say::tell("/KGlobalSettings", "org.kde.KGlobalSettings", "notifyChange", &(what, 0i32)); }
}

/// The widgets that panels and desktops in these layout files use.
fn placed(files: &[PathBuf]) -> Result<BTreeSet<String>> {
    let mut found = BTreeSet::new();
    for file in files {
        let text = crate::undo::read(file)?.unwrap_or_default();
        found.extend(text.lines().filter_map(|l| l.strip_prefix("plugin=")).map(String::from));
    }
    Ok(found)
}

/// Widgets and shell files of a full rice are linked into place, and those of the rice before are taken away.
/// A widget stays while a panel or desktop has it, or going back would bring one that has it.
pub(crate) fn link_code(p: &Places, rice: Option<&Rice>) -> Result<()> {
    let (widgets, shells) = (p.data.join("plasma/plasmoids"), p.data.join("plasma/shells"));
    let is_ours = |link: &Path| fs::read_link(link).is_ok_and(|to| to.starts_with(p.rices()) || to.starts_with(SYSTEM));
    let mut links = Vec::new();
    if let Some(rice) = rice.filter(|r| r.m.kind == Kind::Full) {
        for e in fs::read_dir(rice.dir.join("widgets")).into_iter().flatten().flatten() { links.push((e.path(), widgets.join(e.file_name()))); }
        if rice.dir.join("shell").is_dir() { links.push((rice.dir.join("shell"), shells.join(SHELL))); }
    }
    // Before those of the rice in use go away.
    for (_, to) in &links { ensure!(fs::symlink_metadata(to).is_err() || is_ours(to), "{} is in the way; it was not made by a rice, so it stays", to.display()); }
    let used = placed(&Undo::of(p).layouts(p))?;
    for dir in [&widgets, &shells] {
        for e in fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| is_ours(&e.path())) {
            let stays = *dir == widgets && e.file_name().to_str().is_some_and(|n| used.contains(n)) && !links.iter().any(|(_, to)| *to == e.path());
            if !stays { fs::remove_file(e.path())?; }
        }
    }
    for (from, to) in links {
        fs::create_dir_all(to.parent().context("no folder")?)?;
        std::os::unix::fs::symlink(&from, &to)?;
    }
    Ok(())
}

/// Return to the look before the last switch. Doing it twice returns to the newer one.
pub fn back(p: &Places) -> Result<()> {
    let undo = Undo::of(p);
    ensure!(undo.possible(), "there is no earlier look to go back to");
    // Plasma writes its panels when it quits, so it has to be gone before they are replaced.
    let managed = if plasma_running() { Some(stop_plasma()?) } else { None };
    let result = undo.back(p).and_then(|()| {
        let rice = current().and_then(|(id, _)| find(p, &id).ok());
        link_code(p, rice.as_ref())
    });
    // Also when that failed: better the wrong panels than none.
    let started = managed.map_or(Ok(()), start_plasma);
    announce();
    reconfigure();
    result.and(started)
}

pub fn remove(p: &Places, id: &str) -> Result<()> {
    ensure!(crate::model::valid_id(id), "{id:?} is not a rice id");
    let dir = p.rices().join(id);
    ensure!(dir.is_dir(), "{id} is not one of your own rices");
    ensure!(current().is_none_or(|(now, _)| now != id), "{id} is in use; switch to another rice first");
    let widgets = p.data.join("plasma/plasmoids");
    let needed = placed(&[Undo::of(p).layout(p)])?.iter().any(|w| fs::read_link(widgets.join(w)).is_ok_and(|to| to.starts_with(&dir)));
    ensure!(!needed, "a widget of {id} is still on a panel or the desktop; remove it there, or switch to a rice with panels of its own first");
    fs::remove_dir_all(&dir)?;
    // Going back to it still works: what was made from it stays until the next switch.
    let mut keep = Undo::of(p).names();
    keep.extend(current().map(|(_, name)| name));
    tidy(p, &keep);
    Ok(())
}
