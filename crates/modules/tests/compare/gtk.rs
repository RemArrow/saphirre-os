// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Everything that GTK programs read, after random settings and random changes. What we write differently on purpose is in
//! docs/PORTING.md, and taken out here.
use super::*;
use crate::stage::{Screen, Stage};
use resvg::{render, tiny_skia, usvg};
use std::collections::BTreeSet;
use std::process::{Child, Command, Stdio};

const ONLY: [&str; 2] = ["gtkconfig", "statusnotifierwatcher"];
const GTK: &str = "org.kde.GtkConfig";
const SETS: [&str; 7] = ["View", "Window", "Button", "Selection", "Tooltip", "Complementary", "Header"];

type Key = (&'static str, String, &'static str);

/// All settings in KDE's files, and whether the programs run
#[derive(Clone, Default)]
struct Desk(BTreeMap<Key, String>, bool);

fn color(r: &mut Random) -> String { [0; 3].map(|_| r.below(256).to_string()).join(",") }

/// After one from Plasma 5, KDE's keeps some of the font before.
fn font(r: &mut Random, is_running: bool) -> String {
    let family = r.one(&["Noto Sans", "Hack", "Inter Display"]);
    let size = r.one(&["8", "10", "11", "12.5", "9.4", "20"]);
    if !is_running && r.below(5) == 0 {
        return format!("{family},{size},-1,5,{},{},0,0,0,0", r.one(&[0, 12, 25, 50, 57, 63, 75, 81, 87, 60, 99]), r.below(3));
    }
    let weight = r.one(&[1, 100, 150, 200, 300, 350, 400, 450, 500, 600, 650, 700, 800, 900, 1000]);
    let wide = r.one(&[0, 0, 0, 100, 50, 62, 75, 87, 112, 125, 150, 200, 90]);
    format!("{family},{size},-1,5,{weight},{},0,0,0,0,0,0,0,0,{wide},1", r.below(3))
}

impl Desk {
    fn set(&mut self, r: &mut Random, file: &'static str, group: &str, key: &'static str, value: Option<String>) {
        let key = (file, group.to_owned(), key);
        match value.filter(|_| r.below(8) > 0) {
            Some(value) => self.0.insert(key, value),
            None => self.0.remove(&key),
        };
    }

    /// One thing that people change in System Settings, and what KDE's module wants to hear about it: file, group and keys
    fn change(&mut self, r: &mut Random, what: u64) -> (&'static str, &'static str, Vec<&'static str>) {
        let on = |r: &mut Random| Some(r.one(&["true", "false"]).to_owned());
        let any = |r: &mut Random, of: &[&str]| Some(r.one(of).to_owned());
        let (file, group, key, value) = match what {
            0 => ("kdeglobals", "General", "font", Some(font(r, self.1))),
            1 => ("kdeglobals", "General", "fixed", Some(font(r, self.1))),
            2 => ("kdeglobals", "Icons", "Theme", any(r, &["breeze", "Papirus", "Odd one"])),
            3 => ("kdeglobals", "Sounds", "Theme", any(r, &["ocean", "none"])),
            4 => ("kdeglobals", "Sounds", "Enable", on(r)),
            5 => ("kcminputrc", "Mouse", "cursorTheme", any(r, &["breeze_cursors", "Bibata"])),
            6 => ("kcminputrc", "Mouse", "cursorSize", any(r, &["24", "36", "48", "17"])),
            7 => ("kdeglobals", "KDE", "CursorBlinkRate", any(r, &["0", "-5", "100", "500", "1999", "4000"])),
            8 => ("kdeglobals", "KDE", "DoubleClickInterval", any(r, &["200", "400", "777"])),
            9 => ("kdeglobals", "Toolbar style", "ToolButtonStyle", any(r, &["NoText", "TextOnly", "TextBesideIcon", "TextUnderIcon"])),
            10 => ("kdeglobals", "KDE", "ShowIconsOnPushButtons", on(r)),
            11 => ("kdeglobals", "KDE", "ShowIconsInMenuItems", on(r)),
            12 => ("kdeglobals", "KDE", "ScrollbarLeftClickNavigatesByPage", on(r)),
            13 => ("kwinrc", "Xwayland", "Scale", any(r, &["1", "1.25", "1.5", "1.7", "2", "3.1", "0.5", "9"])),
            14 => {
                for key in ["ButtonsOnLeft", "ButtonsOnRight"] {
                    let some = (0..r.below(6)).map(|_| r.one(&["M", "S", "H", "I", "A", "X", "_", "F", "B"])).collect();
                    self.set(r, "kwinrc", "org.kde.kdecoration2", key, Some(some));
                }
                return ("kwinrc", "org.kde.kdecoration2", vec!["ButtonsOnLeft", "ButtonsOnRight"]);
            }
            15 => {
                let theme = r.one(&["Breeze", "__aurorae__svg__saphirre", "__aurorae__svg__onyx", "__aurorae__svg__nothing"]);
                let library = if theme == "Breeze" { "org.kde.breeze" } else { "org.kde.kwin.aurorae.v2" };
                // An unknown theme has no buttons in KDE's.
                self.0.insert(("kwinrc", "org.kde.kdecoration2".into(), "theme"), if theme.ends_with("nothing") { "Breeze" } else { theme }.into());
                self.0.insert(("kwinrc", "org.kde.kdecoration2".into(), "library"), if theme.ends_with("nothing") { "org.kde.breeze" } else { library }.into());
                return ("kwinrc", "org.kde.kdecoration2", vec!["library", "theme"]);
            }
            16 => ("breezerc", "Common", "OutlineCloseButton", on(r)),
            _ => {
                self.scheme(r);
                return ("kdeglobals", "General", vec!["ColorScheme"]);
            }
        };
        self.set(r, file, group, key, value);
        (file, group, vec![key])
    }

    fn scheme(&mut self, r: &mut Random) {
        self.0.retain(|(_, group, key), _| !group.starts_with("Color") && group != "WM" && *key != "frameContrast");
        for set in SETS {
            for inactive in ["", "\u{1d}Inactive"] {
                if r.below(10) < if set == "Header" { 5 } else if inactive.is_empty() { 1 } else { 6 } {
                    continue;
                }
                for key in ["BackgroundNormal", "ForegroundNormal", "ForegroundLink", "ForegroundVisited", "ForegroundNegative", "ForegroundNeutral", "ForegroundPositive", "DecorationFocus", "DecorationHover"] {
                    let value = Some(color(r));
                    self.set(r, "kdeglobals", &format!("Colors:{set}{inactive}"), key, value);
                }
            }
        }
        for state in ["Inactive", "Disabled"] {
            let group = format!("ColorEffects:{state}");
            for (key, all) in [("Enable", &["true", "false", ""][..]), ("ChangeSelectionColor", &["true", "false", ""]), ("IntensityEffect", &["0", "1", "2", "3", ""]), ("ColorEffect", &["0", "1", "2", "3"]),
                ("ContrastEffect", &["0", "1", "2"]), ("IntensityAmount", &["0", "0.1", "-0.3", "0.5", ""]), ("ColorAmount", &["0", "0.2", "-0.9", "0.7"]), ("ContrastAmount", &["0", "0.25", "0.65", "1"])] {
                if r.below(3) > 0 {
                    let value = Some(r.one(all).to_owned());
                    self.set(r, "kdeglobals", &group, key, value);
                }
            }
            let value = Some(color(r));
            self.set(r, "kdeglobals", &group, "Color", value);
        }
        for key in ["activeBackground", "activeForeground", "inactiveBackground", "inactiveForeground"] {
            self.0.insert(("kdeglobals", "WM".into(), key), color(r));
        }
        let value = Some(r.one(&["0.2", "0.35", "1", "7", "-1"]).to_owned());
        self.set(r, "kdeglobals", "KDE", "frameContrast", value);
    }

    fn write(&self, world: &World) -> Result<()> {
        let mut files = BTreeMap::<_, String>::new();
        let mut last = None;
        for ((file, group, key), value) in &self.0 {
            let text = files.entry(file).or_default();
            if last != Some((file, group)) {
                *text += &format!("[{}]\n", group.replace('\u{1d}', "]["));
                last = Some((file, group));
            }
            *text += &format!("{key}={value}\n");
        }
        for file in ["kdeglobals", "kwinrc", "kcminputrc", "breezerc"] {
            world.write(&format!("config/{file}"), files.get(&file).map_or("", |t| t))?;
        }
        Ok(())
    }
}

/// The order doesn't matter. In fonts, there are words that Pango knows, where KDE's have others.
fn plain(line: &str) -> String {
    if let Some(all) = line.strip_prefix("gtk-modules=") {
        return format!("gtk-modules={:?}", all.split(':').collect::<BTreeSet<_>>());
    }
    if !line.contains("font") && !line.contains("Font") {
        return line.into();
    }
    let mut line = line.to_owned();
    for (theirs, ours) in [("Demi Bold", "Semi-Bold"), ("Extra Bold", "Extra-Bold"), ("Extra Light", "Extra-Light"), ("UltraCondensed", "Ultra-Condensed"), ("ExtraCondensed", "Extra-Condensed"),
        ("SemiCondensed", "Semi-Condensed"), ("SemiExpanded", "Semi-Expanded"), ("ExtraExpanded", "Extra-Expanded"), ("UltraExpanded", "Ultra-Expanded"), ("Unstretched ", "")] {
        line = line.replace(theirs, ours);
    }
    while line.contains("  ") {
        line = line.replace("  ", " ");
    }
    line
}

fn pixels(picture: &str) -> Result<Vec<u8>> {
    let tree = usvg::Tree::from_str(picture, &usvg::Options::default(), &usvg::Resolvers::default())?;
    let mut out = tiny_skia::Pixmap::new(50, 50).context("no pixels")?;
    let scale = tiny_skia::Transform::from_scale(50. / tree.size().width(), 50. / tree.size().height());
    render(&tree, scale, &mut out.as_mut());
    Ok(out.data().to_vec())
}

struct Side {
    world: World,
    bus: Connection,
    is_theirs: bool,
    _stage: Stage,
}

impl Side {
    fn new(program: &str, desk: &Desk, files: &[(&str, String)]) -> Result<Self> {
        let mut world = world_with(program, &ONLY)?;
        let socket = world.folder.join("wayland");
        let stage = Stage::open(&socket, vec![Screen::new("eDP-1", 1, 5000)])?;
        world.variables.retain(|(k, _)| k != "QT_QPA_PLATFORM");
        let data = world.folder.join("home/.local/share");
        world.variables.extend([("QT_QPA_PLATFORM", "wayland"), ("WAYLAND_DISPLAY", &*socket.to_string_lossy()), ("XDG_DATA_HOME", &*data.to_string_lossy()), ("GSETTINGS_BACKEND", "keyfile")].map(|(k, v)| (k.to_owned(), v.to_owned())));
        // KDE's looks for themes only among the user's files, and doesn't know buttons for inactive windows that somebody touches.
        for name in ["saphirre", "onyx"] {
            let (from, to) = (Path::new("/usr/share/aurorae/themes").join(format!("rice-{name}")), data.join("aurorae/themes").join(name));
            fs::create_dir_all(&to)?;
            for file in ["close", "minimize", "maximize", "restore"] {
                let text = fs::read_to_string(from.join(format!("{file}.svg")))?;
                // One theme has no picture of its own for maximized windows.
                if (name, file) != ("onyx", "restore") {
                    fs::write(to.join(format!("{file}.svg")), text.replace("hover-inactive-center", "x").replace("pressed-inactive-center", "y"))?;
                }
            }
        }
        fs::create_dir_all(world.folder.join("home/.themes/Odd-dark"))?;
        for folder in ["gtk-3.0", "gtk-4.0", "xsettingsd"] {
            fs::create_dir_all(world.folder.join("config").join(folder))?;
        }
        for (name, text) in files {
            world.write(name, text)?;
        }
        desk.write(&world)?;
        let bus = begin_with(&mut world, program, &ONLY)?;
        Ok(Self { world, bus, is_theirs: program == PROGRAMS[0], _stage: stage })
    }

    fn call(&self, method: &str, argument: &str) -> Result<()> {
        self.bus.call_method(Some(GTK), "/GtkConfig", Some(GTK), method, &argument)?;
        Ok(())
    }

    fn tell(&self, file: &str, group: &str, keys: &[&str]) -> Result<()> {
        let news = HashMap::from([(group, keys.iter().map(|k| k.as_bytes().to_vec()).collect::<Vec<_>>())]);
        Ok(self.bus.emit_signal(None::<&str>, format!("/{file}"), "org.kde.kconfig.notify", "ConfigChanged", &news)?)
    }

    fn property(&self, name: &str) -> Result<String> {
        let place = "org.gtk.Settings";
        let reply = self.bus.call_method(Some(place), "/org/gtk/Settings", Some("org.freedesktop.DBus.Properties"), "Get", &(place, name))?;
        Ok(format!("{:?}", reply.body().deserialize::<OwnedValue>()?))
    }

    /// All lines of all files, in the order of the alphabet, and what programs on the bus hear
    fn look(&self) -> Result<BTreeSet<String>> {
        let mut all = BTreeSet::new();
        for file in ["home/.gtkrc-2.0", "config/gtk-3.0/settings.ini", "config/gtk-4.0/settings.ini", "config/xsettingsd/xsettingsd.conf", "config/gtk-3.0/colors.css", "config/gtk-4.0/colors.css",
            "config/gtk-3.0/gtk.css", "config/gtk-4.0/gtk.css", "config/gtk-3.0/window_decorations.css", "config/glib-2.0/settings/keyfile"] {
            let (text, mut group) = (self.world.read(file).unwrap_or_default(), String::new());
            for line in text.lines().filter(|l| !l.is_empty()) {
                if line.starts_with('[') {
                    group = line.into();
                } else if !self.is_theirs && line.starts_with("toolbar-style=") {
                    // KDE's write the numbers of GTK, where GNOME's settings have others.
                    let wrong = [("'icons'", "'both'"), ("'text'", "'both-horiz'"), ("'both'", "'icons'"), ("'both-horiz'", "'text'")];
                    let value = line.split_once('=').map_or("", |l| l.1);
                    all.insert(format!("{file} {group} toolbar-style={}", wrong.iter().find(|(right, _)| *right == value).map_or(value, |(_, wrong)| wrong)));
                } else {
                    all.insert(format!("{file} {group} {}", plain(line)));
                }
            }
        }
        let modules = self.property("Modules")?;
        all.insert(format!("Modules {:?}", modules.split(['"', ':']).collect::<BTreeSet<_>>()));
        all.insert(format!("EnableAnimations {}", self.property("EnableAnimations")?));
        let theme: String = self.bus.call_method(Some(GTK), "/GtkConfig", Some(GTK), "gtkTheme", &())?.body().deserialize()?;
        all.insert(format!("theme {theme}"));
        Ok(all)
    }

    fn pictures(&self) -> BTreeMap<String, String> {
        let folder = self.world.folder.join("config/gtk-3.0/assets");
        fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|f| Some((f.file_name().into_string().ok()?, fs::read_to_string(f.path()).ok()?))).collect()
    }
}

/// Waits until both are the same. Else says what differs.
fn same(sides: &[Side; 2]) -> Result<Vec<String>> {
    let start = Instant::now();
    loop {
        let [theirs, ours] = [sides[0].look()?, sides[1].look()?];
        if theirs == ours {
            return Ok(Vec::new());
        }
        if start.elapsed() > Duration::from_secs(4) {
            return Ok(theirs.difference(&ours).map(|l| format!("only KDE's: {l}")).chain(ours.difference(&theirs).map(|l| format!("only ours: {l}"))).collect());
        }
        thread::sleep(Duration::from_millis(40));
    }
}

/// Qt draws black frames around what only has a background.
fn without_frames(picture: &str) -> String {
    picture.lines().map(|l| if l.contains("fill=\"#") { l.replace("stroke=\"#000000\"", "stroke=\"none\"") } else { l.into() }).collect::<Vec<_>>().join("\n")
}

/// How different pictures of buttons are. Two programs never draw the edge of a circle the same way.
fn same_pictures(sides: &[Side; 2]) -> Result<Vec<String>> {
    let [theirs, ours] = [sides[0].pictures(), sides[1].pictures()];
    ensure!(theirs.keys().eq(ours.keys()), "{:?} {:?}", theirs.keys(), ours.keys());
    let mut out = Vec::new();
    for (name, picture) in &theirs {
        let [a, b] = [pixels(&without_frames(picture))?, pixels(&ours[name])?];
        let far = a.iter().zip(&b).filter(|(a, b)| a.abs_diff(**b) > 40).count();
        let sum: u64 = a.iter().zip(&b).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        if far > 60 || sum / a.len() as u64 > 1 {
            out.push(format!("{name}: {far} parts of pixels, {sum} in all\n{picture}\n{}", ours[name]));
        }
    }
    Ok(out)
}

fn story(seed: u64) -> Result<(usize, usize)> {
    let mut r = Random(seed * 131 + 7);
    let mut desk = Desk::default();
    for what in 0..18 {
        // Without any colours, KDE's title bars are black on black.
        if r.below(3) > 0 || what == 17 {
            desk.change(&mut r, what);
        }
    }
    desk.1 = true;
    let theme = r.one(&["Breeze", "Breeze", "Adwaita", "Odd"]);
    let files = [
        ("home/.gtkrc-2.0", r.one(&["", "gtk-font-name=\"Old 9\"\ngtk-odd=1\n", "gtk-theme-name=\"Old\"\ngtk-menu-images=0\nstyle \"mine\"\n"]).to_owned()),
        ("config/gtk-3.0/settings.ini", format!("[Settings]\ngtk-theme-name={theme}\n{}", r.one(&["", "gtk-modules=mine\n", "gtk-modules=mine:colorreload-gtk-module\ngtk-odd=true\n"]))),
        ("config/gtk-4.0/settings.ini", format!("[Settings]\ngtk-theme-name={theme}\ngtk-odd=3\n")),
        ("config/gtk-3.0/gtk.css", r.one(&["", "\n* { color: red; }\n\n", "@import 'colors.css';\nb {}\n"]).to_owned()),
        ("config/xsettingsd/xsettingsd.conf", r.one(&["", "Xft/DPI 98304\nXft/Antialias 1\n", "Net/ThemeName \"Old\"\n"]).to_owned()),
    ];
    let sides = [Side::new(PROGRAMS[0], &desk, &files)?, Side::new(PROGRAMS[1], &desk, &files)?];
    for (service, path) in [(GTK, "/GtkConfig"), ("org.gtk.Settings", "/org/gtk/Settings")] {
        let [theirs, ours] = [interface(&sides[0].bus, service, path)?, interface(&sides[1].bus, service, path)?];
        ensure!(theirs == ours, "{theirs:#?}\n{ours:#?}");
    }
    // At the start, KDE's forgets these two. While somebody has just logged in, all of it takes a while.
    for (group, key) in [("KDE", "DoubleClickInterval"), ("Sounds", "Enable")] {
        sides[0].tell("kdeglobals", group, &[key])?;
    }
    let mut pictures = 0;
    for step in 0..14 {
        let mut what = String::from("the start");
        if step > 0 {
            if r.below(7) == 0 {
                let theme = r.one(&["Breeze", "Breeze", "Breeze-Dark", "Odd"]);
                what = format!("theme {theme}");
                for side in &sides {
                    side.call("setGtkTheme", theme)?;
                }
            } else {
                let number = r.below(20);
                let (file, group, keys) = desk.change(&mut r, number);
                what = format!("{file} {group} {keys:?}");
                for side in &sides {
                    desk.write(&side.world)?;
                    side.tell(file, group, &keys)?;
                }
                if keys == ["ScrollbarLeftClickNavigatesByPage"] {
                    // KDE's looks at that when anything else changes.
                    sides[0].tell(file, group, &["Other"])?;
                }
            }
        }
        let different = same(&sides)?;
        ensure!(different.is_empty(), "seed {seed}, step {step}, {what}: {different:#?}\n{}\n{:?}", sides[1].world.read("log").unwrap_or_default(), desk.0);
        // While KDE's draws, some of the pictures are old.
        let mut different = same_pictures(&sides)?;
        for _ in 0..40 {
            if different.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
            different = same_pictures(&sides)?;
        }
        ensure!(different.is_empty(), "seed {seed}, step {step}, {what}: {}\n{:?}", different.join("\n"), desk.0);
        pictures += sides[1].pictures().len();
    }
    Ok((14, pictures))
}

/// A program that ends with the test
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Programs on X11 hear about changes from the real xsettingsd. In a session, systemd starts it together with Xwayland.
fn x11_programs_hear_it() -> Result<()> {
    let _server = Running(Command::new("Xvfb").args([":78", "-screen", "0", "640x480x24"]).stderr(Stdio::null()).spawn()?);
    let start = Instant::now();
    while !Path::new("/tmp/.X11-unix/X78").exists() {
        ensure!(start.elapsed() < Duration::from_secs(10), "no X server");
        thread::sleep(Duration::from_millis(20));
    }
    let mut world = world_with(PROGRAMS[1], &ONLY)?;
    world.variables.extend([("DISPLAY", ":78"), ("GSETTINGS_BACKEND", "memory")].map(|(k, v)| (k.to_owned(), v.to_owned())));
    world.write("config/kcminputrc", "[Mouse]\ncursorSize=31\n")?;
    let bus = begin_with(&mut world, PROGRAMS[1], &ONLY)?;
    let settings = world.folder.join("config/xsettingsd/xsettingsd.conf");
    let start = Instant::now();
    while !settings.exists() {
        ensure!(start.elapsed() < Duration::from_secs(5), "no settings for X11 programs");
        thread::sleep(Duration::from_millis(20));
    }
    let _daemon = Running(Command::new("xsettingsd").arg("-c").arg(&settings).env("DISPLAY", ":78").stderr(Stdio::null()).spawn()?);
    let size = || -> Result<String> {
        let all = String::from_utf8(Command::new("dump_xsettings").env("DISPLAY", ":78").output()?.stdout)?;
        Ok(all.lines().find_map(|l| l.strip_prefix("Gtk/CursorThemeSize ")).unwrap_or_default().to_owned())
    };
    let wait = |wanted: &str| -> Result<()> {
        let start = Instant::now();
        while size()? != wanted {
            ensure!(start.elapsed() < Duration::from_secs(5), "{} instead of {wanted}", size()?);
            thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    };
    wait("31")?;
    let news = HashMap::from([("Mouse", vec![b"cursorSize".to_vec()])]);
    for new in ["47", "24", "33"] {
        world.write("config/kcminputrc", &format!("[Mouse]\ncursorSize={new}\n"))?;
        bus.emit_signal(None::<&str>, "/kcminputrc", "org.kde.kconfig.notify", "ConfigChanged", &news)?;
        wait(new)?;
    }
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_gtk() -> Result<()> {
    x11_programs_hear_it()?;
    // From now on one that does nothing, because both look for any of them.
    fs::write("/run/xsettingsd", "#!/bin/bash\ntrap : HUP\nwhile :; do sleep 0.2; done\n")?;
    fs::set_permissions("/run/xsettingsd", fs::Permissions::from_mode(0o755))?;
    let _nobody = Running(Command::new("/run/xsettingsd").spawn()?);
    let next = std::sync::atomic::AtomicU64::new(1);
    let work = || -> Result<(usize, usize)> {
        let mut all = (0, 0);
        loop {
            let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if seed > 36 {
                return Ok(all);
            }
            let (steps, pictures) = story(seed)?;
            all = (all.0 + steps, all.1 + pictures);
        }
    };
    let results: Vec<_> = thread::scope(|s| (0..6).map(|_| s.spawn(work)).collect::<Vec<_>>().into_iter().map(|t| t.join().expect("side")).collect());
    let mut all = (0, 0);
    for result in results {
        let (steps, pictures) = result?;
        all = (all.0 + steps, all.1 + pictures);
    }
    println!("36 desktops: all files the same {} times, {} pictures of buttons", all.0, all.1);
    Ok(())
}
