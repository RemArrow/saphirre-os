// SPDX-FileCopyrightText: 2014 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2014 Vishesh Handa <me@vhanda.in>
// SPDX-FileCopyrightText: 2019 Cyril Rossi <cyril.rossi@enioka.com>
// SPDX-FileCopyrightText: 2021 Benjamin Port <benjamin.port@enioka.com>
// SPDX-FileCopyrightText: 2021 Dan Leinir Turthra Jensen <admin@leinir.dk>
// SPDX-FileCopyrightText: 2022 Dominic Hayes <ferenosdev@outlook.com>
// SPDX-FileCopyrightText: 2023 Ismael Asensio <isma.af@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Global themes ("look and feel"): packages that say how everything looks at once, and the change to one of them.
//!
//! What a theme wants goes into the folder `kdedefaults`, which counts like settings of the system. The user's own value
//! goes away, so that the theme's counts. A part that the theme doesn't name stays as it is. Only without a file for all of
//! them is it Breeze's.
use crate::colors;
use crate::config::{self, Config, INSIDE, Value as _, own_place, user_folder};
use crate::mime::{data_folders, names_in};
use crate::say::{self, Wrong};
use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use std::{env, fs};
use zbus::Message;
use zbus::message::Flags;
use zbus::zvariant::DynamicType;

const KIND: &str = "Plasma/LookAndFeel";
const FOLDER: &str = "plasma/look-and-feel";
const BREEZE: &str = "org.kde.breeze.desktop";
const PLASMA: &str = "org.kde.plasmashell";
const DECORATION: &str = "org.kde.kdecoration2";
/// Says whose settings are in the folder.
const OWNER: &str = "package";
/// For programs of X11: the pointer
const FOR_X11: &str = "/usr/lib/plasma-setup-xwayland";
/// How long the compositor takes from the old colors to the new ones, in milliseconds
const FADE: i32 = 800;
/// The numbers of what has changed, for `KGlobalSettings`
const PALETTE: i32 = 0;
const STYLE: i32 = 2;
const POINTER: i32 = 5;
/// How many kinds of icons there are for `KIconLoader`
const ICONS: i32 = 6;

/// File, group and key
type Place = [&'static str; 3];

const FONTS: [Place; 6] = [
    ["kdeglobals", "General", "font"], ["kdeglobals", "General", "fixed"], ["kdeglobals", "General", "smallestReadableFont"],
    ["kdeglobals", "General", "toolBarFont"], ["kdeglobals", "General", "menuFont"], ["kdeglobals", "WM", "activeFont"],
];

pub struct Package {
    folder: PathBuf,
    pub id: String,
    /// For people
    title: String,
}

/// What a package says about itself
fn about(folder: &Path) -> Option<Value> { serde_json::from_slice(&fs::read(folder.join("metadata.json")).ok()?).ok() }

/// It is also the name of the folder that it is looked for in.
fn id(about: &Value) -> Option<&str> { about.get("KPlugin")?.get("Id")?.as_str().filter(|id| !["", ".", ".."].contains(id) && !id.contains('/')) }

/// The name of a package in the user's language
pub fn title(about: &Value) -> String {
    let place = own_place();
    let find = |key: String| about.get("KPlugin")?.get(key).map(|n| n.as_str().unwrap_or_default().to_owned());
    [place, place.split('_').next().unwrap_or_default()].into_iter().find_map(|l| find(format!("Name[{l}]"))).or_else(|| find("Name".into())).unwrap_or_default()
}

/// Where a package with this name is. The user's own come first.
fn folder_of(name: &str) -> Option<PathBuf> { fs::canonicalize(data_folders().iter().map(|f| f.join(FOLDER).join(name)).find(|f| f.is_dir())?).ok() }

/// Nothing that a package only has a link to
fn inside(package: &Path, name: &str) -> Option<PathBuf> {
    let file = package.join("contents").join(name);
    fs::canonicalize(&file).is_ok_and(|f| f.starts_with(package)).then_some(file)
}

impl Package {
    /// By its name, or by the path of its folder
    pub fn find(name: &str) -> Option<Self> {
        let is_path = name.contains('/');
        let folder = if is_path { fs::canonicalize(name).ok()? } else { folder_of(name).filter(|_| !name.is_empty())? };
        // Some themes don't say what they are, but a wallpaper isn't one.
        let about = about(&folder).filter(|a| a.get("KPackageStructure").is_none_or(|k| k == KIND))?;
        let id = id(&about)?.to_owned();
        // Nobody would find it again after the next login.
        (is_path || id == name).then(|| Self { folder, id, title: title(&about) })
    }

    /// A file of this package, or of Breeze if this one has none
    fn file(&self, name: &str) -> Option<PathBuf> { inside(&self.folder, name).or_else(|| inside(&folder_of(BREEZE).filter(|_| self.id != BREEZE)?, name)) }

    fn settings(&self, name: &str) -> Option<Config> { Some(Config::open(&self.file(name)?.to_string_lossy())) }
}

/// The names of all global themes. They can also lie deeper in the folder.
pub fn all() -> Vec<String> {
    fn search(folder: &Path, seen: &mut BTreeSet<PathBuf>, found: &mut Vec<String>) {
        // A link can lead back to where it is.
        if !fs::canonicalize(folder).is_ok_and(|f| seen.insert(f)) {
            return;
        }
        if let Some(about) = about(folder).filter(|a| a.get("KPackageStructure").is_some_and(|k| k == KIND))
            && let Some(id) = id(&about) && found.iter().all(|f| f != id) {
            found.push(id.to_owned());
        }
        names_in(folder, false, Path::is_dir).iter().for_each(|name| search(&folder.join(name), seen, found));
    }
    let mut found = Vec::new();
    data_folders().iter().for_each(|f| search(&f.join(FOLDER), &mut BTreeSet::new(), &mut found));
    found
}

/// The file of a color scheme that somebody has written the name of. Files from the internet often have a number before the
/// name, so the end is enough, and the first one counts.
fn scheme(name: &str) -> Option<PathBuf> {
    let end = Some(joined(name)).filter(|n| !n.is_empty())? + ".colors";
    data_folders().iter().map(|f| f.join("color-schemes")).find_map(|f| names_in(&f, false, Path::exists).into_iter().find(|n| n.ends_with(&end)).map(|n| f.join(n)))
}

/// `my dark-scheme` is `MyDarkScheme`: that's how KDE names the files.
fn joined(name: &str) -> String {
    let mut is_start = true;
    let parts = name.chars().filter(|c| *c != '\'').filter_map(|c| {
        let is_letter = c.is_ascii_alphanumeric() || c == '_';
        let letter = is_letter.then(|| if is_start { c.to_ascii_uppercase() } else { c });
        is_start = !is_letter;
        letter
    });
    parts.collect()
}

/// Whether Qt has this style for windows and buttons. Some themes want one that isn't installed.
fn has_style(name: &str) -> bool {
    if ["fusion", "windows"].iter().any(|own| name.eq_ignore_ascii_case(own)) {
        return true;
    }
    let more = env::var_os("QT_PLUGIN_PATH").unwrap_or_default();
    let folders = env::split_paths(&more).chain([PathBuf::from("/usr/lib/qt6/plugins")]).map(|f| f.join("styles"));
    let files = folders.filter_map(|f| fs::read_dir(f).ok()).flatten().flatten().map(|e| e.path()).filter(|p| p.extension() == Some(OsStr::new("so")));
    files.filter_map(|f| fs::read(f).ok()).any(|bytes| styles(&bytes).iter().any(|s| s.to_lowercase() == name.to_lowercase()))
}

/// The names in a plugin of Qt's: a list of texts with the name "Keys", in the form CBOR
fn styles(plugin: &[u8]) -> Vec<&str> {
    let after = |bytes: &'static [u8], text: &[u8]| text.windows(bytes.len()).position(|w| w == bytes).map(|at| at + bytes.len());
    let Some(start) = after(b"qt-project!", plugin) else { return Vec::new() };
    let Some(list) = after(b"\x64Keys", &plugin[start..]).map(|at| start + at) else { return Vec::new() };
    let (mut rest, mut all) = (&plugin[list..], Vec::new());
    let count = rest.split_off_first().filter(|kind| (0x80..0x98).contains(*kind)).map_or(0, |kind| kind - 0x80);
    for _ in 0..count {
        let size = match rest.split_off_first().copied() {
            Some(size @ 0x60..0x78) => Some(size - 0x60),
            Some(0x78) => rest.split_off_first().copied(),
            _ => None,
        };
        let Some(text) = size.and_then(|s| rest.split_off(..s.into())) else { break };
        all.extend(str::from_utf8(text));
    }
    all
}

/// All that a theme changes. The files are written at the end, and only then does anybody hear about it: whoever reads them
/// then finds all of it.
struct Change {
    /// Where the theme's settings are
    folder: PathBuf,
    /// The user's settings, and the theme's for the folder
    files: BTreeMap<&'static str, [Config; 2]>,
    /// With the file that it's about: if that can't be written, there is nothing to say.
    news: Vec<(Option<&'static str>, Message)>,
}

impl Change {
    fn new(folder: PathBuf) -> Self { Self { folder, files: BTreeMap::new(), news: Vec::new() } }

    fn file(&mut self, name: &'static str) -> &mut [Config; 2] {
        self.files.entry(name).or_insert_with(|| [Config::open(name), Config::at(name, self.folder.clone(), Vec::new(), false)])
    }

    /// Returns whether the user or the system had something there: only then is it news for KDE's programs.
    fn set(&mut self, [file, group, key]: Place, value: &str) -> bool {
        let [own, theirs] = self.file(file);
        theirs.set(group, key, &value.to_owned());
        own.revert(group, key)
    }

    fn set_and_tell(&mut self, place @ [file, group, key]: Place, value: &str) -> Result<()> {
        let news = self.set(place, value).then(|| (group.to_owned(), key.to_owned()));
        self.tell_of(file, news.into_iter().collect())
    }

    fn tell_of(&mut self, file: &'static str, news: Vec<(String, String)>) -> Result<()> {
        if !news.is_empty() {
            let path = self.file(file)[0].bus_path();
            self.news.push((Some(file), say::news(&path, &say::by_group(news))?));
        }
        Ok(())
    }

    fn tell(&mut self, path: &str, interface: &str, signal: &str, body: &(impl Serialize + DynamicType)) -> Result<()> {
        self.news.push((None, Message::signal(path, interface, signal)?.build(body)?));
        Ok(())
    }

    fn tell_all(&mut self, what: i32) -> Result<()> { self.tell("/KGlobalSettings", "org.kde.KGlobalSettings", "notifyChange", &(what, 0i32)) }

    /// Writes the files, and returns what went wrong.
    fn save(&mut self, owner: Option<&str>) -> Vec<String> {
        let (mut wrong, mut is_whole) = (Vec::new(), true);
        for (name, [own, theirs]) in &mut self.files {
            // The theme's comes first, so nothing is without a value in between. What the user has only goes if that is there.
            let written = theirs.save();
            is_whole &= written.is_ok();
            if let Err(e) = written.and_then(|()| own.save()) {
                wrong.push(e);
                self.news.retain(|(file, _)| *file != Some(*name));
            }
        }
        // At the next login, a theme that isn't the owner is written again.
        if let Some(owner) = owner.filter(|_| is_whole) {
            wrong.extend(config::replace(&self.folder.join(OWNER), owner.as_bytes()).err());
        }
        wrong.iter().map(|e| format!("{e:#}")).collect()
    }
}

/// Changes everything to this theme, and tells the programs that run. With `keeps_auto`, the change between a light and a
/// dark one goes on. With `resets_layout`, the panels, the buttons of windows and where new windows open are the theme's, too.
/// If a file can't be written, all others still are. Without the theme's name, nothing is: the next login would bring the
/// theme from before back, but not what the user had.
pub fn apply(package: &Package, keeps_auto: bool, resets_layout: bool) -> Result<()> {
    // Plasma looks for the panels by the name alone.
    ensure!(!resets_layout || folder_of(&package.id).as_ref() == Some(&package.folder), "{} is not installed, so its layout can't be used", package.id);
    let folder = user_folder().join("kdedefaults");
    // Two themes at the same time would each be half there.
    fs::create_dir_all(user_folder())?;
    let _alone = config::lock(&folder, Duration::from_secs(45))?;
    let mut change = Change::new(folder.clone());
    let settings = &mut change.file("kdeglobals")[0];
    let is_this = |s: &Config| s.local("KDE", "LookAndFeelPackage").as_deref().unwrap_or(BREEZE) == package.id;
    ensure!(is_this(settings) || !settings.is_fixed("KDE", "LookAndFeelPackage"), "the theme may not be changed");
    if !keeps_auto {
        settings.set_unless("KDE", "AutomaticLookAndFeel", &false, false);
    }
    if !is_this(settings) {
        settings.set_unless("KDE", "LookAndFeelPackage", &package.id, BREEZE.to_owned());
    }
    let news = say::by_group(settings.changed());
    settings.save()?;
    // Nobody has to be there.
    let _ = say::changed(&settings.bus_path(), &news);

    let (wanted, own_colors) = (package.settings("defaults"), package.file("colors"));
    let text = |[file, group, key]: Place| wanted.as_ref()?.local(&format!("{file}{INSIDE}{group}"), key);
    let filled = |place: Place| text(place).filter(|t| !t.is_empty());
    let colors = filled(["kdeglobals", "General", "ColorScheme"]);
    // Whether the compositor has to read its settings again
    let mut is_for_windows = false;

    if wanted.is_some() && (colors.is_some() || own_colors.is_some()) {
        // It has to know before the first program changes its colors.
        let _ = say::ask("org.kde.KWin", "/org/kde/KWin/BlendChanges", "org.kde.KWin.BlendChanges", "start", &FADE);
    }
    if resets_layout && package.file("layouts").is_some() {
        // Plasma does this on its own. It takes longer than anybody would like to wait.
        let panels = Message::method_call("/PlasmaShell", "loadLookAndFeelDefaultLayout")?.interface("org.kde.PlasmaShell")?.destination(PLASMA)?;
        let _ = say::send(&[panels.with_flags(Flags::NoReplyExpected)?.build(&package.id)?]);
    }
    let layout = package.settings("layouts/defaults").filter(|_| resets_layout);
    if let Some(layout) = &layout {
        let buttons = ["ButtonsOnLeft", "ButtonsOnRight"].map(|key| (key, layout.local(&format!("kwinrc{INSIDE}{DECORATION}"), key).unwrap_or_default()));
        if buttons.iter().any(|(_, side)| !side.is_empty()) {
            is_for_windows = true;
            buttons.iter().try_for_each(|(key, side)| change.set_and_tell(["kwinrc", DECORATION, key], side))?;
        }
        if package.file("layouts").is_some() {
            // A theme that says nothing about it was made for windows with borders.
            let borderless = layout.local(&format!("kwinrc{INSIDE}Windows"), "BorderlessMaximizedWindows").filter(|b| !b.is_empty());
            change.set_and_tell(["kwinrc", "Windows", "BorderlessMaximizedWindows"], borderless.as_deref().unwrap_or("false"))?;
        }
    }

    if let Some(style) = filled(["kdeglobals", "KDE", "widgetStyle"]) {
        // Some themes write its name like this.
        let style = if style == "breeze" { "Breeze" } else { &style };
        if has_style(style) {
            change.set_and_tell(["kdeglobals", "KDE", "widgetStyle"], style)?;
            change.tell_all(STYLE)?;
        }
    }
    // Without a file that can be read, there would be no colors at all.
    if let Some(file) = own_colors.filter(|_| wanted.is_some()).or_else(|| scheme(colors.as_ref()?)).filter(|f| fs::File::open(f).is_ok()) {
        let mut news = colors::apply_if_there(Some(&file), &mut change.file("kdeglobals")[0], None, true);
        let place @ [_, group, key] = ["kdeglobals", "General", "ColorScheme"];
        if change.set(place, colors.as_ref().unwrap_or(&package.title)) {
            news.push((group.into(), key.into()));
        }
        change.tell_of("kdeglobals", news)?;
        change.tell_all(PALETTE)?;
    }
    if let Some(icons) = filled(["kdeglobals", "Icons", "Theme"]) {
        change.set_and_tell(["kdeglobals", "Icons", "Theme"], &icons)?;
        (0..ICONS).try_for_each(|kind| change.tell("/KIconLoader", "org.kde.KIconLoader", "iconChanged", &kind))?;
    }
    if let Some(style) = filled(["plasmarc", "Theme", "name"]) {
        change.set_and_tell(["plasmarc", "Theme", "name"], &style)?;
    }
    let pointer = filled(["kcminputrc", "Mouse", "cursorTheme"]);
    if let Some(pointer) = &pointer {
        change.set_and_tell(["kcminputrc", "Mouse", "cursorTheme"], pointer)?;
        change.tell_all(POINTER)?;
    }
    if let Some(switcher) = filled(["kwinrc", "WindowSwitcher", "LayoutName"]) {
        is_for_windows = true;
        change.set(["kwinrc", "TabBox", "LayoutName"], &switcher);
    }
    if let Some(placement) = filled(["kwinrc", "Windows", "Placement"]).filter(|_| resets_layout) {
        is_for_windows = true;
        change.set(["kwinrc", "Windows", "Placement"], &placement);
    }
    let [library, theme, no_plugin] = ["library", "theme", "NoPlugin"].map(|key| ["kwinrc", DECORATION, key]);
    if filled(library).is_some() || filled(no_plugin).is_some() {
        is_for_windows = true;
        let from = text(library).unwrap_or_else(|| "org.kde.breeze".into());
        if !from.is_empty() {
            change.set(library, &from);
            change.set_and_tell(theme, &text(theme).unwrap_or_else(|| "Breeze".into()))?;
            change.set_and_tell(no_plugin, &text(no_plugin).and_then(|t| bool::read(&t)).unwrap_or(false).to_string())?;
        }
    }
    let mut has_fonts = false;
    for (place, font) in FONTS.iter().filter_map(|place| Some((place, filled(*place)?))) {
        has_fonts = true;
        change.set_and_tell(*place, &font)?;
    }
    if has_fonts {
        change.tell("/KDEPlatformTheme", "org.kde.KDEPlatformTheme", "refreshFonts", &())?;
    }
    if let Some(border) = filled(["kwinrc", DECORATION, "BorderSize"]) {
        is_for_windows = true;
        change.set_and_tell(["kwinrc", DECORATION, "BorderSize"], &border)?;
    }
    if wanted.is_some() && package.file("splash/Splash.qml").is_some() {
        change.set(["ksplashrc", "KSplash", "Theme"], &filled(["ksplashrc", "KSplash", "Theme"]).unwrap_or_else(|| package.id.clone()));
        change.set(["ksplashrc", "KSplash", "Engine"], "KSplashQML");
    }
    if is_for_windows {
        change.tell("/KWin", "org.kde.KWin", "reloadConfig", &())?;
    }

    let wrong = change.save(wanted.as_ref().map(|_| &*package.id));
    if pointer.is_some() {
        // It goes on without us.
        let _ = Command::new(FOR_X11).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
    let _ = say::send(&change.news.into_iter().map(|(_, message)| message).collect::<Vec<_>>());
    ensure!(wrong.is_empty(), "{}", wrong.join("; "));
    Ok(())
}

/// Shows a picture, or a package with one in many sizes, on all desktops. Returns what to say about it, also if it didn't work.
pub fn wallpaper(file: &str, mode: Option<&str>) -> Result<String, String> {
    // It ends up in a small program for the desktop.
    if file.contains('\'') {
        return Err(format!("There is a stray single quote in the filename of this wallpaper (') - please contact the author of the wallpaper to fix this, or rename the file yourself: {file}"));
    }
    let path = Path::new(file);
    let is_package = !path.is_file() && ["metadata.desktop", "metadata.json"].iter().any(|m| path.join(m).exists());
    if !path.is_file() && !is_package {
        return Err(format!("The file passed to be set as wallpaper does not exist, or we cannot identify it as a wallpaper: {file}"));
    }
    let mode = match mode {
        None => String::new(),
        Some(name) => {
            let number = match name {
                "stretch" => 0,
                "preserveAspectFit" => 1,
                "preserveAspectCrop" => 2,
                "pad" => 6,
                _ => return Err(format!("Invalid fill mode specified: {name}")),
            };
            format!("d.writeConfig('FillMode', {number});")
        }
    };
    let script = format!("for (var key in desktops()) {{var d = desktops()[key];d.wallpaperPlugin = 'org.kde.image';d.currentConfigGroup = ['Wallpaper', 'org.kde.image', 'General'];d.writeConfig('Image', 'file://{file}');{mode}}}");
    say::ask(PLASMA, "/PlasmaShell", "org.kde.PlasmaShell", "evaluateScript", &script).map_err(|e| format!("An error occurred while attempting to set the Plasma wallpaper:\n{}", e.text))?;
    Ok(format!("Successfully set the wallpaper for all desktops to the {} {file}", if is_package { "KPackage based" } else { "image" }))
}

/// Lets Plasma run a small program about its panels and desktops, and returns what that prints.
pub fn script(text: &str) -> Result<String, Wrong> { say::ask_for(PLASMA, "/PlasmaShell", "org.kde.PlasmaShell", "evaluateScript", &text) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_styles() {
        let plugin = b"\x7fELF Keys qt-project!\x01\x02\xbf\x02\x78\x20org.qt\x04\xbf\x64Keys\x82\x66Breeze\x78\x03abc\xff";
        assert_eq!(styles(plugin), ["Breeze", "abc"]);
        assert_eq!(styles(b"qt-project!\x64Keys\x82\x66Bre"), Vec::<&str>::new());
        assert_eq!([styles(b"\x64Keys\x81\x61a"), styles(b"qt-project!\x64Keys\x61a"), styles(b"")], [const { Vec::<&str>::new() }; 3]);
        assert!(["Fusion", "WINDOWS"].iter().all(|s| has_style(s)) && !has_style("nothing like this"));
    }

    #[test]
    fn names_of_schemes() {
        for (name, file) in [("my dark-scheme", "MyDarkScheme"), ("Bob's 2", "Bobs2"), ("a_b", "A_b"), ("aüb", "AB"), ("--", ""), ("", "")] {
            assert_eq!(joined(name), file, "{name}");
        }
    }

    /// A folder that goes away with it
    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let place = Self(env::temp_dir().join(format!("saphirre-kde-look-{}-{name}", std::process::id())));
            fs::create_dir_all(place.0.join("kdedefaults")).unwrap();
            place
        }

        fn write(&self, name: &str, text: &str) { fs::write(self.0.join(name), text).unwrap(); }

        fn read(&self, name: &str) -> String { fs::read_to_string(self.0.join(name)).unwrap_or_default() }
    }

    impl Drop for Place {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn half_a_theme() {
        let place = Place::new("half");
        let folder = place.0.join("kdedefaults");
        let mut change = Change::new(folder.clone());
        for name in ["kwinrc", "plasmarc"] {
            place.write(name, "[Theme]\nname=mine\n");
            change.files.insert(name, [Config::at(name, place.0.clone(), vec![folder.clone()], false), Config::at(name, folder.clone(), Vec::new(), false)]);
            change.set_and_tell([name, "Theme", "name"], "new").unwrap();
        }
        place.write("before", "org.test.before");
        fs::hard_link(place.0.join("before"), folder.join(OWNER)).unwrap();
        // This one can't be written.
        fs::create_dir(folder.join("plasmarc")).unwrap();
        assert_eq!(change.save(Some("org.test.new")).len(), 1);
        // So what the user had stays, and the next login tries again.
        assert_eq!(["plasmarc", "kwinrc", "kdedefaults/kwinrc", "kdedefaults/package"].map(|f| place.read(f)), ["[Theme]\nname=mine\n", "", "[Theme]\nname=new\n", "org.test.before"]);
        assert_eq!(change.news.iter().map(|(file, _)| *file).collect::<Vec<_>>(), [Some("kwinrc")]);
        fs::remove_dir(folder.join("plasmarc")).unwrap();
        assert_eq!(change.save(Some("org.test.new")), Vec::<String>::new());
        assert_eq!(["plasmarc", "kdedefaults/plasmarc", "kdedefaults/package"].map(|f| place.read(f)), ["", "[Theme]\nname=new\n", "org.test.new"]);
        assert_eq!(place.read("before"), "org.test.before", "the old file was never half a file");
    }

    #[test]
    fn what_a_theme_is() {
        let place = Place::new("kinds");
        let id = |about: &str| {
            place.write("metadata.json", about);
            Package::find(&format!("{}/", place.0.display())).map(|p| p.id)
        };
        assert_eq!(id(r#"{"KPackageStructure": "Plasma/LookAndFeel", "KPlugin": {"Id": "org.test"}}"#).as_deref(), Some("org.test"));
        assert_eq!(id(r#"{"KPlugin": {"Id": "org.test"}}"#).as_deref(), Some("org.test"));
        for about in [r#"{"KPackageStructure": "Plasma/Wallpaper", "KPlugin": {"Id": "org.test"}}"#, r#"{"KPlugin": {"Id": "../other"}}"#, r#"{"KPlugin": {"Id": ".."}}"#, r#"{"KPlugin": {"Id": ""}}"#, "{}", "{"] {
            assert_eq!(id(about), None, "{about}");
        }
    }

    #[test]
    fn titles() {
        let title = |text: &str| title(&serde_json::from_str(text).unwrap_or_default());
        assert_eq!(title(r#"{"KPlugin": {"Name": "Sea", "Name[xx]": "no"}}"#), "Sea");
        assert_eq!(["{", "[]", r#"{"KPlugin": {"Name": 1}}"#].map(title), ["", "", ""]);
    }
}
