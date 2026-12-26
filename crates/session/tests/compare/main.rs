// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our start of the desktop next to KDE's `startplasma-wayland`. systemd is made up. Only for tests/services/compare.sh,
//! which sets everything up.
mod compositor;
mod login;

use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, connection};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath};
use zbus::interface;

const PROGRAMS: [&str; 2] = ["/usr/bin/startplasma-wayland", "/work/target/release/saphirre-session desktop"];
const ALIVE: &str = "org.kde.KWinWrapper";
const JOB: &str = "/org/freedesktop/systemd1/job/7";

#[derive(Default)]
pub struct State {
    calls: Vec<String>,
    /// What was given to it, in the order of the calls
    lists: BTreeMap<String, Vec<String>>,
    environment: Vec<String>,
    /// How the start of the desktop ends
    result: String,
}

#[derive(Clone)]
pub struct Systemd {
    state: Arc<Mutex<State>>,
    /// The compositor and the end of the session
    others: Connection,
    /// Whether nobody logs out
    stays: bool,
}

impl Systemd {
    fn call(&self, what: impl Into<String>) { self.state.lock().expect("state").calls.push(what.into()); }

    /// Says so a moment later.
    fn done(&self, to: SignalEmitter<'_>, unit: String) {
        let (result, to) = (self.state.lock().expect("state").result.clone(), to.to_owned());
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            zbus::block_on(Self::job_removed(&to, 7, ObjectPath::from_static_str_unchecked(JOB), unit, result))
        });
    }

    fn list(&self, name: &str, mut all: Vec<String>) {
        all.sort();
        self.state.lock().expect("state").lists.insert(name.into(), all);
    }
}

/// The splash screen. It isn't there yet when the first message for it comes: the bus keeps it.
struct Splash(Systemd);

#[interface(name = "org.kde.KSplash")]
impl Splash {
    #[zbus(name = "setStage")]
    fn stage(&self, stage: String) { self.0.state.lock().expect("state").lists.entry("splash".into()).or_default().push(stage); }
}

#[interface(name = "org.freedesktop.systemd1.Manager")]
impl Systemd {
    #[zbus(property)]
    fn environment(&self) -> Vec<String> { self.state.lock().expect("state").environment.clone() }

    fn reset_failed(&self) { self.call("ResetFailed"); }
    fn reload(&self) { self.call("Reload"); }
    fn subscribe(&self) {}

    fn list_unit_files_by_patterns(&self, _states: Vec<String>, names: Vec<String>) -> Vec<(String, String)> { names.into_iter().map(|n| (n, "static".into())).collect() }

    fn unset_environment(&self, names: Vec<String>) {
        self.state.lock().expect("state").environment.retain(|l| !names.iter().any(|n| l.split('=').next() == Some(n)));
        self.list("unset", names);
    }

    fn set_environment(&self, lines: Vec<String>) {
        self.state.lock().expect("state").environment.extend(lines.clone());
        self.list("set", lines);
    }

    fn unset_and_set_environment(&self, names: Vec<String>, lines: Vec<String>) {
        self.list("unset at the end", names);
        self.list("set at the end", lines);
    }

    fn start_unit(&self, #[zbus(signal_emitter)] to: SignalEmitter<'_>, unit: String, mode: &str) -> OwnedObjectPath {
        self.call(format!("StartUnit {unit} {mode}"));
        if unit == "plasma-ksplash.service" {
            let me = self.clone();
            thread::spawn(move || {
                let _ = me.others.object_server().at("/KSplash", Splash(me.clone()));
                let _ = me.others.request_name("org.kde.KSplash");
            });
        }
        if unit == "plasma-workspace-wayland.target" {
            let (me, to) = (self.clone(), to.to_owned());
            thread::spawn(move || {
                let result = me.state.lock().expect("state").result.clone();
                thread::sleep(Duration::from_millis(50));
                let job = ObjectPath::from_static_str_unchecked(JOB);
                let _ = zbus::block_on(Self::job_removed(&to, 7, job, unit, result.clone()));
                if result != "done" {
                    return;
                }
                // The compositor needs a while. At the end, both are there for a moment.
                thread::sleep(Duration::from_millis(300));
                let _ = me.others.request_name(ALIVE);
                if me.stays {
                    return;
                }
                thread::sleep(Duration::from_millis(200));
                let _ = me.others.request_name("org.kde.Shutdown");
                let _ = me.others.release_name(ALIVE);
                thread::sleep(Duration::from_millis(200));
                me.call("the end");
                let _ = me.others.release_name("org.kde.Shutdown");
            });
        } else if unit == login::SCREEN {
            self.done(to, unit);
        }
        ObjectPath::from_static_str_unchecked(JOB).into()
    }

    fn stop_unit(&self, #[zbus(signal_emitter)] to: SignalEmitter<'_>, unit: String, mode: &str) -> OwnedObjectPath {
        self.call(format!("StopUnit {unit} {mode}"));
        self.done(to, unit);
        ObjectPath::from_static_str_unchecked(JOB).into()
    }

    fn get_unit(&self, _unit: &str) -> OwnedObjectPath { ObjectPath::from_static_str_unchecked(login::UNIT).into() }

    #[zbus(signal)]
    async fn job_removed(to: &SignalEmitter<'_>, id: u32, job: ObjectPath<'_>, unit: String, result: String) -> zbus::Result<()>;
}

struct Locale;

#[interface(name = "org.freedesktop.locale1")]
impl Locale {
    #[zbus(property, name = "X11Layout")]
    fn layout(&self) -> &str { "de" }
    #[zbus(property, name = "X11Variant")]
    fn variant(&self) -> &str { "neo" }
    #[zbus(property, name = "X11Options")]
    fn options(&self) -> &str { "" }
}

#[derive(Debug, PartialEq)]
struct Outcome {
    calls: Vec<String>,
    lists: BTreeMap<String, Vec<String>>,
    /// What programs find that the bus starts
    on_bus: BTreeSet<String>,
    files: BTreeMap<String, String>,
}

fn files(folder: &Path, below: &Path, all: &mut BTreeMap<String, String>) -> Result<()> {
    for file in fs::read_dir(folder)?.flatten() {
        let name = file.path().strip_prefix(below)?.to_string_lossy().into_owned();
        if file.file_type()?.is_dir() {
            all.insert(name, "a folder".into());
            files(&file.path(), below, all)?;
        } else {
            all.insert(name, fs::read_to_string(file.path()).unwrap_or_else(|e| e.to_string()));
        }
    }
    Ok(())
}

/// Lines without an order, since KDE writes them in the order of its hashes.
fn plain(text: &str) -> String {
    let mut groups: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut now = "";
    for line in text.lines().filter(|l| !l.is_empty()) {
        if line.starts_with('[') && line.ends_with(']') { now = line } else { _ = groups.entry(now).or_default().insert(line) }
    }
    groups.into_iter().map(|(g, lines)| format!("{g}\n{}\n", lines.into_iter().collect::<Vec<_>>().join("\n"))).collect()
}

fn run(program: &str, result: &str, prepare: &dyn Fn(&mut World) -> Result<()>) -> Result<(Outcome, World, Duration)> {
    let mut world = World::new("Europe/Berlin")?;
    world.variables.push(("XDG_RUNTIME_DIR".into(), world.folder.join("home").to_string_lossy().into()));
    prepare(&mut world)?;
    let service = format!("[D-BUS Service]\nName=org.example.Env\nExec=/bin/sh -c \"env -0 > {}/env; exit 1\"\n", world.folder.display());
    world.write("services/org.example.Env.service", &service)?;
    world.write("services/org.kde.KSplash.service", &fs::read_to_string("/usr/share/dbus-1/services/org.kde.KSplash.service")?)?;
    let others = world.session.connect()?;
    let environment = ["DISPLAY=:9", "XDG_SEAT=old", "EDITOR=vim", "LANG=C"].map(str::to_owned).into();
    let state = Arc::new(Mutex::new(State { result: result.into(), environment, ..State::default() }));
    let _systemd = connection::Builder::address(&*world.session.address)?.serve_at("/org/freedesktop/systemd1", Systemd { state: state.clone(), others, stays: false })?.name("org.freedesktop.systemd1")?.build()?;
    let _locale = connection::Builder::address(&*world.system.address)?.serve_at("/org/freedesktop/locale1", Locale)?.name("org.freedesktop.locale1")?.build()?;
    let start = Instant::now();
    let mut child = world.command(program).stdin(Stdio::null()).stderr(fs::File::create(world.folder.join("log"))?).spawn()?;
    let mut is_asked = false;
    while child.try_wait()?.is_none() {
        // Nobody logs in. The login screen only ends when it's told to.
        if !is_asked && state.lock().expect("state").calls.iter().any(|c| c.contains(login::SCREEN)) {
            is_asked = true;
            thread::sleep(Duration::from_millis(300));
            rustix::process::kill_process(rustix::process::Pid::from_child(&child), rustix::process::Signal::TERM)?;
        }
        if start.elapsed() > Duration::from_secs(20) {
            child.kill()?;
            anyhow::bail!("{program} doesn't end: {:?} {}", state.lock().expect("state").calls, world.read("log").unwrap_or_default());
        }
        thread::sleep(Duration::from_millis(5));
    }
    let time = start.elapsed();
    let folder = world.folder.to_string_lossy().into_owned();
    // What the bus gives to those that it starts
    let _ = world.session.connect()?.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "StartServiceByName", &("org.example.Env", 0u32));
    let on_bus = world.read("env").context("the bus starts nothing")?;
    // Every bus has an id of its own.
    let clean = |t: &str| t.replace(&folder, "FOLDER").split(",guid=").next().unwrap_or_default().to_owned();
    let on_bus = on_bus.split('\0').filter(|l| !["DBUS_STARTER", "_=", "PWD=", "SHLVL=", "OLDPWD="].iter().any(|p| l.starts_with(p))).map(clean).collect();
    let state = std::mem::take(&mut *state.lock().expect("state"));
    let lists = state.lists.into_iter().map(|(k, all)| (k, all.iter().map(|l| clean(l)).filter(|l| !l.starts_with("OLDPWD") && !l.starts_with("PWD")).collect())).collect();
    let mut all = BTreeMap::new();
    files(&world.folder.join("config"), &world.folder, &mut all)?;
    // The scheme's lines are in a hash's order, and other files have none.
    let files = all.into_iter().filter(|(name, _)| !name.ends_with(".lock")).map(|(name, text)| (name, plain(&clean(&text)))).collect();
    Ok((Outcome { calls: state.calls, lists, on_bus, files }, world, time))
}

/// What isn't the same
struct Differences {
    programs: [&'static str; 2],
    all: Vec<String>,
}

impl Default for Differences {
    fn default() -> Self { Self { programs: PROGRAMS, all: Vec::new() } }
}

impl Differences {
    fn same(&mut self, name: &str, prepare: &(dyn Fn(&mut World) -> Result<()> + Sync)) -> Option<Outcome> {
        same(self.programs, name, prepare).inspect_err(|e| self.all.push(format!("{e:#}"))).ok()
    }

    fn end(self) -> Result<()> {
        ensure!(self.all.is_empty(), "{}", self.all.join("\n\n"));
        Ok(())
    }
}

fn same(programs: [&str; 2], name: &str, prepare: &(dyn Fn(&mut World) -> Result<()> + Sync)) -> Result<Outcome> {
    let [a, b] = thread::scope(|s| programs.map(|p| s.spawn(move || run(p, "done", prepare))).map(|t| t.join().expect("a run")));
    let ((kde, _, slow), (ours, _, fast)) = (a.context("KDE's")?, b.context("ours")?);
    let differ = |what: &str, a: BTreeSet<String>, b: BTreeSet<String>| {
        let lines: Vec<_> = a.symmetric_difference(&b).map(|l| format!("{} {l}", if a.contains(l) { "KDE:" } else { "ours:" })).collect();
        ensure!(lines.is_empty(), "{name}: {what}:\n{}", lines.join("\n"));
        Ok(())
    };
    // KDE's login screen has no second chance after a few crashes.
    let calls = |o: &Outcome| -> Vec<String> { o.calls.iter().filter(|c| programs == PROGRAMS || *c != "ResetFailed").cloned().collect() };
    let (theirs, own) = (calls(&kde), calls(&ours));
    ensure!(theirs.first() == own.first() && theirs.iter().collect::<BTreeSet<_>>() == own.iter().collect::<BTreeSet<_>>(), "{name}: {theirs:#?} {own:#?}");
    for list in kde.lists.keys().chain(ours.lists.keys()).collect::<BTreeSet<_>>() {
        let all = |o: &Outcome| o.lists.get(list).cloned().unwrap_or_default().into_iter().collect();
        differ(list, all(&kde), all(&ours))?;
    }
    differ("on the bus", kde.on_bus.clone(), ours.on_bus.clone())?;
    let all = |o: &Outcome| o.files.iter().flat_map(|(n, t)| if t.is_empty() { vec![format!("{n}: nothing")] } else { t.lines().map(|l| format!("{n}: {l}")).collect() }).collect();
    differ("files", all(&kde), all(&ours))?;
    println!("{name}: {} variables, {} files, {slow:.0?} and {fast:.0?}", ours.lists.get("set").map_or(0, Vec::len), ours.files.len());
    Ok(ours)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_start() -> Result<()> {
    let mut all = Differences::default();
    let ours = all.same("a new user", &|_| Ok(())).context("not even a new user")?;
    let set = &ours.lists["set"];
    ensure!(set.contains(&"XKB_DEFAULT_LAYOUT=de".into()) && set.contains(&"XDG_CONFIG_DIRS=FOLDER/config/kdedefaults:FOLDER/system".into()), "{set:#?}");
    ensure!(ours.files.contains_key("config/kdedefaults/kwinrc"), "{:#?}", ours.files);
    all.same("the user's variables", &|w| {
        for (name, value) in [("LANG", "de_DE.UTF-8"), ("SNAP_NAME", "x"), ("SHELL", "/bin/zsh"), ("SHLVL", "3"), ("ODD", "a\u{1b}[1m"), ("TWO", "a\nb\tc"), ("BASH_FUNC_a%%", "() { b }"), ("9A", "x"), ("ä", "ö"), ("EMPTY", ""), ("XDG_CONFIG_DIRS", "/etc/xdg")] {
            w.variables.push((name.into(), value.into()));
        }
        w.write("config/plasma-localerc", "[Formats]\nLC_TIME=en_DK.UTF-8\nLC_ALL=\nLC_NAME=a b\n[Translations]\nLANGUAGE=de:en_US\n")
    });
    all.same("a language", &|w| {
        w.variables.push(("LANG".into(), "en_US.UTF-8".into()));
        w.write("config/plasma-localerc", "[Formats]\nLANG=fr_FR.UTF-8\n")
    });
    all.same("scripts", &|w| {
        for folder in ["system", "config"] {
            fs::create_dir_all(w.folder.join(folder).join("plasma-workspace/env"))?;
        }
        w.write("system/plasma-workspace/env/b.sh", "export ORDER=\"$ORDER system-b\"\nexport QT_SCALE_FACTOR=2\n")?;
        w.write("system/plasma-workspace/env/A.sh", "export ORDER=\"$ORDER system-a\"\necho nobody should see this\n")?;
        w.write("config/plasma-workspace/env/c.sh", "export ORDER=\"$ORDER user-c\"\nexport QT_SCALE_FACTOR=3\nunset HOME_OF_NOBODY\nLOCAL=1\nexport LINES_OF_TEXT='a\nb'\n")?;
        w.write("config/plasma-workspace/env/B.sh", "export ORDER=\"$ORDER user-b\"\n")?;
        w.write("config/plasma-workspace/env/not", "export NOT=1\n")
    });
    all.same("old scripts", &|w| {
        let folder = w.folder.join("config/autostart-scripts");
        fs::create_dir_all(&folder)?;
        for name in ["one.sh", "two~", "three.bak", "#four#", "five"] {
            fs::write(folder.join(name), "#!/bin/sh\n")?;
            fs::set_permissions(folder.join(name), fs::Permissions::from_mode(0o755))?;
        }
        Ok(symlink("/usr/bin/true", folder.join("six"))?)
    });
    all.same("only a link", &|w| {
        fs::create_dir_all(w.folder.join("config/autostart-scripts"))?;
        Ok(symlink("/usr/bin/true", w.folder.join("config/autostart-scripts/six"))?)
    });
    all.same("no splash screen", &|w| w.write("config/ksplashrc", "[KSplash]\nEngine=none\n"));
    all.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn same_themes() -> Result<()> {
    let mut all = Differences::default();
    let mut themes: Vec<_> = fs::read_dir("/usr/share/plasma/look-and-feel")?.flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
    themes.sort();
    ensure!(themes.len() > 5, "{themes:?}");
    for theme in &themes {
        all.same(theme, &|w| w.write("config/kdeglobals", &format!("[KDE]\nLookAndFeelPackage={theme}\n")));
    }
    all.same("one that is gone", &|w| w.write("config/kdeglobals", "[KDE]\nLookAndFeelPackage=org.example.gone\n"));
    all.same("another one than last time", &|w| {
        fs::create_dir_all(w.folder.join("config/kdedefaults"))?;
        w.write("config/kdedefaults/kwinrc", "[Mine]\na=b\n[org.kde.kdecoration2]\ntheme=old\nBorderSize=Huge\n")?;
        w.write("config/kdedefaults/package", "org.kde.breezedark.desktop")
    });
    all.same("the same one", &|w| {
        fs::create_dir_all(w.folder.join("config/kdedefaults"))?;
        w.write("config/kdedefaults/package", "org.kde.breeze.desktop")
    });
    // Themes from somewhere else have all kinds of things in them.
    let mut random = Random(2);
    for number in 0..12 {
        let mut one = |line: &str| if random.below(3) == 0 { String::new() } else { format!("{line}\n") };
        let defaults = [
            ("kdeglobals][KDE", vec![one("widgetStyle=breeze"), one("other=1")]), ("kdeglobals][General", vec![one("ColorScheme=BreezeDark"), one("font=Noto Sans,9"), one("fixed=Hack,9"), one("menuFont=")]),
            ("kdeglobals][Icons", vec![one("Theme=breeze-dark")]), ("kdeglobals][WM", vec![one("activeFont=Noto Sans,10")]), ("plasmarc][Theme", vec![one("name=breeze-dark")]), ("kcminputrc][Mouse", vec![one("cursorTheme=Breeze_Light")]),
            ("kwinrc][WindowSwitcher", vec![one("LayoutName=org.kde.thumbnails")]), ("kwinrc][Windows", vec![one("Placement=Smart")]),
            ("kwinrc][org.kde.kdecoration2", vec![one("library=org.kde.kwin.aurorae"), one("theme=x"), one("BorderSize=None"), one("NoPlugin=true")]), ("ksplashrc][KSplash", vec![one("Theme=None")]),
        ];
        let defaults: String = defaults.iter().map(|(group, lines)| format!("[{group}]\n{}", lines.concat())).collect();
        let layout = [one("ButtonsOnLeft=MS"), one("ButtonsOnRight=HIAX")].concat();
        let (has_layout, has_colors, has_splash, scheme) = (random.below(2) == 0, random.below(4) == 0, random.below(2) == 0, random.one(&["", "ColorScheme=Nothing\n", "ColorScheme=breeze dark\n"]));
        let defaults = if scheme.is_empty() { defaults } else { defaults.replace("ColorScheme=BreezeDark\n", scheme) };
        all.same(&format!("theme {number}"), &|w| {
            let theme = w.folder.join("home/.local/share/plasma/look-and-feel/org.example.x");
            fs::create_dir_all(theme.join("contents/layouts"))?;
            fs::create_dir_all(theme.join("contents/splash"))?;
            fs::write(theme.join("metadata.json"), r#"{"KPackageStructure": "Plasma/LookAndFeel", "KPlugin": {"Id": "org.example.x", "Name": "An Example"}}"#)?;
            fs::write(theme.join("contents/defaults"), &defaults)?;
            if has_layout {
                fs::write(theme.join("contents/layouts/defaults"), format!("[kwinrc][org.kde.kdecoration2]\n{layout}"))?;
            }
            if has_colors {
                fs::copy("/usr/share/color-schemes/BreezeDark.colors", theme.join("contents/colors"))?;
            }
            if has_splash {
                fs::write(theme.join("contents/splash/Splash.qml"), "")?;
            }
            w.write("config/kdeglobals", "[KDE]\nLookAndFeelPackage=org.example.x\n")
        });
    }
    all.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn same_colors() -> Result<()> {
    let mut all = Differences::default();
    all.same("an old scheme", &|w| w.write("config/kdeglobals", "[General]\nColorScheme=BreezeDark\nColorSchemeHash=123\n[Colors:View]\nBackgroundNormal=1,2,3\nMine=4,5,6\n"));
    all.same("an accent colour", &|w| w.write("config/kdeglobals", "[General]\nColorScheme=BreezeClassic\nAccentColor=200,30,90\n[WM]\nfoo=bar\n"));
    all.same("one with an odd name", &|w| w.write("config/kdeglobals", "[General]\nColorScheme=breeze-dark\n"));
    all.same("one that isn't there", &|w| w.write("config/kdeglobals", "[General]\nColorScheme=Nothing\nColorSchemeHash=1\n"));
    // Ours only: KDE doesn't find schemes with names like this.
    let update = |hash: &'static str| move |w: &mut World| w.write("config/kdeglobals", &format!("[General]\nColorScheme=rice-onyx\n{hash}\n[Colors:View]\nBackgroundNormal=1,2,3\n"));
    let (ours, ..) = run(PROGRAMS[1], "done", &update("ColorSchemeHash=1"))?;
    ensure!(!ours.files["config/kdeglobals"].contains("BackgroundNormal=1,2,3") && ours.files["config/kdeglobals"].contains("[Colors:Window]"), "{}", ours.files["config/kdeglobals"]);
    let (ours, ..) = run(PROGRAMS[1], "done", &update(""))?;
    ensure!(ours.files["config/kdeglobals"].contains("BackgroundNormal=1,2,3"), "{}", ours.files["config/kdeglobals"]);
    all.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn same_day_and_night() -> Result<()> {
    let mut all = Differences::default();
    // By the clock, from six to six
    for hour in [0, 3, 5, 6, 7, 12, 17, 18, 19, 23] {
        for schedule in ["{\"fixed\":true}", "nonsense"] {
            all.same(&format!("{hour} o'clock {schedule}"), &|w| {
                // The first of July 2027 in Berlin
                let time = 1_814_392_800 + hour * 3600 + 120;
                w.set_clock(time)?;
                let text = if schedule == "nonsense" { schedule.to_owned() } else { saphirre_kde::daylight::Times::default().schedule(jiff::Timestamp::from_second(time)?, &jiff::tz::TimeZone::get("Europe/Berlin")?).text() };
                w.write("state/lookandfeelautoswitcherstaterc", &format!("[DarkLightCycle]\nSerializedSchedule={text}\n"))?;
                w.write("config/kdeglobals", "[KDE]\nAutomaticLookAndFeel=true\nLookAndFeelPackage=org.kde.breezetwilight.desktop\nDefaultDarkLookAndFeel=org.saphirre.rice-onyx\n")
            });
        }
    }
    all.end()
}

/// The login screen ends the session, or the computer shuts down.
#[test]
#[ignore = "needs a bus"]
fn an_end_from_outside() -> Result<()> {
    let world = World::new("Europe/Berlin")?;
    let state = Arc::new(Mutex::new(State { result: "done".into(), environment: vec!["EDITOR=vim".into()], ..State::default() }));
    let others = world.session.connect()?;
    let _systemd = connection::Builder::address(&*world.session.address)?.serve_at("/org/freedesktop/systemd1", Systemd { state: state.clone(), others: others.clone(), stays: true })?.name("org.freedesktop.systemd1")?.build()?;
    let names = zbus::blocking::fdo::DBusProxy::new(&others)?;
    for is_there_already in [false, true] {
        *state.lock().expect("state") = State { result: "done".into(), environment: vec!["EDITOR=vim".into()], ..State::default() };
        let mut child = world.command(PROGRAMS[1]).stdin(Stdio::null()).spawn()?;
        let start = Instant::now();
        while is_there_already && !names.name_has_owner(ALIVE.try_into()?)? {
            ensure!(start.elapsed() < Duration::from_secs(10), "no desktop");
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(if is_there_already { 50 } else { 20 }));
        ensure!(child.try_wait()?.is_none(), "it ended by itself");
        rustix::process::kill_process(rustix::process::Pid::from_child(&child), rustix::process::Signal::TERM)?;
        let start = Instant::now();
        while child.try_wait()?.is_none() {
            ensure!(start.elapsed() < Duration::from_secs(5), "it doesn't end");
            thread::sleep(Duration::from_millis(5));
        }
        let state = state.lock().expect("state");
        if is_there_already {
            ensure!(state.calls.last().is_some_and(|c| c == "StopUnit plasma-workspace.target fail"), "{:?}", state.calls);
            ensure!(state.lists["set at the end"] == ["EDITOR=vim"] && state.lists["unset at the end"].contains(&"KDE_FULL_SESSION".into()), "{:?}", state.lists);
        }
        println!("{} calls, over after {:.0?}", state.calls.len(), start.elapsed());
        drop(state);
        thread::sleep(Duration::from_millis(500));
        let _ = others.release_name(ALIVE);
    }
    Ok(())
}

/// What a program needs
fn memory(child: &std::process::Child) -> Result<String> {
    let all = fs::read_to_string(format!("/proc/{}/smaps_rollup", child.id()))?;
    let lines = all.lines().filter(|l| ["Rss", "Pss:", "Private_Dirty"].iter().any(|n| l.starts_with(n))).map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "));
    Ok(lines.collect::<Vec<_>>().join(", "))
}

#[test]
#[ignore = "needs KDE's program"]
fn cost_of_the_starter() -> Result<()> {
    for program in PROGRAMS {
        let world = World::new("Europe/Berlin")?;
        let state = Arc::new(Mutex::new(State { result: "done".into(), ..State::default() }));
        let systemd = Systemd { state: state.clone(), others: world.session.connect()?, stays: true };
        let _systemd = connection::Builder::address(&*world.session.address)?.serve_at("/org/freedesktop/systemd1", systemd)?.name("org.freedesktop.systemd1")?.build()?;
        let start = Instant::now();
        let mut child = world.command(program).stdin(Stdio::null()).stderr(Stdio::null()).spawn()?;
        while !state.lock().expect("state").calls.iter().any(|c| c.starts_with("StartUnit plasma-workspace")) {
            ensure!(start.elapsed() < Duration::from_secs(10), "no start");
            thread::sleep(Duration::from_millis(1));
        }
        let time = start.elapsed();
        thread::sleep(Duration::from_secs(1));
        println!("{program}: starts the desktop after {time:.0?}, {}", memory(&child)?);
        child.kill()?;
        child.wait()?;
    }
    Ok(())
}

/// Ours only: KDE's waits for good, and nobody can do anything but switch off the computer.
#[test]
#[ignore = "needs a bus"]
fn a_desktop_that_does_not_start() -> Result<()> {
    let (outcome, world, time) = run(PROGRAMS[1], "dependency", &|_| Ok(()))?;
    let log = world.read("log").unwrap_or_default();
    ensure!(log.contains("doesn't start: dependency") && time < Duration::from_secs(15), "{time:?} {log}");
    ensure!(outcome.calls.iter().any(|c| c.starts_with("StopUnit")) && outcome.lists.contains_key("set at the end"), "{outcome:#?}");
    Ok(())
}
