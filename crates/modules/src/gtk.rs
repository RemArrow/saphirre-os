// SPDX-FileCopyrightText: 2019, 2022 Mikhail Zolotukhin <zomial@protonmail.com>
// SPDX-FileCopyrightText: 2019 Nicolas Fella <nicolas.fella@gmx.de>
// SPDX-FileCopyrightText: 2023 Fushan Wen <qydwhotmail@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! GTK programs get the fonts, colours, icons and title bar buttons of the desktop. They look for them in many places.
use crate::buttons;
use crate::host::Ready;
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Timer;
use futures_lite::{StreamExt, future};
use gio::glib::Variant;
use gio::glib::variant::ToVariant;
use gio::prelude::SettingsExt;
use rustix::process::{Pid, PidfdFlags, Signal, getuid, kill_process, pidfd_open, pidfd_send_signal};
use saphirre_kde::colors::{Color, State, shades};
use saphirre_kde::config::{Config, replace, user_folder};
use saphirre_kde::mime::data_folders;
use saphirre_kde::service::{self, Offer};
use std::collections::{BTreeMap, HashMap};
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use std::{env, fs, thread};
use zbus::message::Type;
use zbus::object_server::SignalEmitter;
use zbus::{Connection, MatchRule, Message, interface};

const FILES: [&str; 4] = ["kdeglobals", "kwinrc", "kcminputrc", "breezerc"];
const THEME: &str = "gtk-theme-name";
const MODULES: &str = "gtk-modules";
/// The only theme that shows our buttons
const BREEZE: &str = "Breeze";
/// Settings often change together.
const PAUSE: Duration = Duration::from_millis(100);
/// Until programs have loaded a module that they hear about
const LOADING: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    /// GTK 2: ~/.gtkrc-2.0
    Two,
    Three,
    Four,
    /// xsettingsd tells it to all programs on X11.
    X,
}

#[derive(Clone, Debug, PartialEq)]
enum Setting {
    Text(String),
    Number(i32),
    Switch(bool),
    /// Must not be there
    Gone,
}
use Setting::{Gone, Number, Switch, Text};

/// Everything that GTK programs should know
#[derive(Default)]
struct Wanted {
    files: BTreeMap<(Place, &'static str), Setting>,
    /// GNOME's settings: schema, key and value
    gnome: Vec<(&'static str, &'static str, Variant)>,
    colors: String,
    /// Files with pictures of the buttons in title bars, if the theme shows them.
    buttons: Vec<(String, String)>,
}

/// As in Qt's `QFont`: family, size, size in pixels, hint, weight, style, four switches, …, stretch, …
struct Font {
    family: String,
    /// In Pango's words
    style: String,
    size: i32,
}

impl Font {
    fn read(text: &str, other: &str) -> Self {
        let parts: Vec<_> = text.split(',').map(str::trim).collect();
        let number = |at: usize| parts.get(at).and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.);
        let family = if parts[0].is_empty() { other } else { parts[0] }.to_owned();
        let size = [number(1), number(2) * 0.75].into_iter().find(|s| *s > 0.).unwrap_or(10.).round() as i32;
        let is_old = parts.len() < 16;
        // Qt 5 counted from 0 to 99.
        let old = [(6, 100), (18, 200), (37, 300), (53, 400), (60, 500), (69, 600), (78, 700), (84, 800), (99, 900)];
        let weight = match number(4) as i32 {
            _ if parts.len() < 10 => 400,
            w if is_old => old.iter().find(|(limit, _)| w <= *limit).map_or(900, |(_, new)| *new),
            w => w,
        };
        let weight = match weight {
            ..=100 => "Thin",
            101..=200 => "Extra-Light",
            201..=300 => "Light",
            301..500 => "",
            500..600 => "Medium",
            600..700 => "Semi-Bold",
            700..800 => "Bold",
            800..900 => "Extra-Bold",
            _ => "Black",
        };
        let slant = ["", "Italic", "Oblique"].get(number(5) as usize).copied().unwrap_or_default();
        let wide = match if is_old { 0 } else { number(14) as i32 } {
            50 => "Ultra-Condensed",
            62 => "Extra-Condensed",
            75 => "Condensed",
            87 => "Semi-Condensed",
            112 => "Semi-Expanded",
            125 => "Expanded",
            150 => "Extra-Expanded",
            200 => "Ultra-Expanded",
            _ => "",
        };
        let style = [weight, slant, wide].into_iter().filter(|w| !w.is_empty()).map(|w| format!(" {w}")).collect();
        Self { family, style, size }
    }

    /// The comma ends the family, so that nothing of its name is taken for a style.
    fn named(&self, end: &str) -> String { format!("{}{end}{} {}", self.family, self.style, self.size) }
}

fn themes() -> impl Iterator<Item = PathBuf> {
    [env::home_dir().unwrap_or_default().join(".themes")].into_iter().chain(data_folders().into_iter().map(|f| f.join("themes")))
}

/// GTK 2 doesn't know dark variants of themes. Some themes have a second one for that.
fn dark_theme(name: &str) -> Option<String> {
    let all: Vec<_> = themes().collect();
    ["-dark", "-Dark", " dark", " Dark", "dark", "Dark"].iter().map(|end| format!("{name}{end}")).find(|name| all.iter().any(|f| f.join(name).is_dir()))
}

fn gtk_folder(version: u32) -> PathBuf { user_folder().join(format!("gtk-{version}.0")) }
fn ini(version: u32) -> Config { Config::at("settings.ini", gtk_folder(version), Vec::new(), false) }
fn current(key: &str) -> String { ini(3).text("Settings", key).unwrap_or_default() }

impl Wanted {
    fn new(theme: &str) -> Self {
        let [shared, compositor, input, breeze] = FILES.map(Config::open);
        let mut all = Self { colors: colors(&shared), ..Self::default() };

        let font = |key, other: &str| Font::read(&shared.get("General", key, format!("{other},10")), other);
        let usual = font("font", "Noto Sans");
        all.everywhere("gtk-font-name", "Gtk/FontName", Text(usual.named(",")));
        all.gnome("font-name", usual.named(""));
        all.gnome("document-font-name", usual.named(""));
        all.gnome("monospace-font-name", font("fixed", "Hack").named(""));

        let icons = shared.get("Icons", "Theme", "breeze".to_owned());
        all.everywhere("gtk-icon-theme-name", "Net/IconThemeName", Text(icons.clone()));
        all.gnome("icon-theme", icons);
        let sounds = shared.get("Sounds", "Theme", "ocean".to_owned());
        let has_sounds = shared.get("Sounds", "Enable", true);
        all.everywhere("gtk-sound-theme-name", "Net/SoundThemeName", Text(sounds.clone()));
        all.everywhere("gtk-enable-event-sounds", "Net/EnableEventSounds", Switch(has_sounds));
        all.gnome.push(("org.gnome.desktop.sound", "theme-name", sounds.to_variant()));
        all.gnome.push(("org.gnome.desktop.sound", "event-sounds", has_sounds.to_variant()));

        // Programs on X11 count in the screen's pixels.
        let scale = Some(compositor.get("Xwayland", "Scale", 1.)).filter(|s: &f64| s.is_finite()).unwrap_or(1.).clamp(1., 5.);
        let whole = scale as i32;
        let cursor = input.get("Mouse", "cursorTheme", "breeze_cursors".to_owned());
        let size = input.get("Mouse", "cursorSize", 24);
        all.everywhere("gtk-cursor-theme-name", "Gtk/CursorThemeName", Text(cursor.clone()));
        all.everywhere("gtk-cursor-theme-size", "Gtk/CursorThemeSize", Number(size));
        all.files.insert((Place::X, "Gtk/CursorThemeSize"), Number((f64::from(size) * scale) as i32));
        all.gnome("cursor-theme", cursor);
        all.gnome("cursor-size", size);
        let dpi = (96. * 1024. * scale) as i32;
        all.ini("gtk-xft-dpi", Number(dpi));
        all.files.insert((Place::X, "Gdk/UnscaledDPI"), Number(dpi / whole));
        all.files.insert((Place::X, "Gdk/WindowScalingFactor"), Number(whole));
        all.files.insert((Place::X, "Xft/DPI"), Gone);
        all.gnome("scaling-factor", whole.unsigned_abs());
        all.gnome("text-scaling-factor", 1f64);

        let blink = shared.get("KDE", "CursorBlinkRate", 1000);
        let rate = if blink > 0 { blink.clamp(200, 2000) } else { 1000 };
        all.everywhere("gtk-cursor-blink", "Net/CursorBlink", Switch(blink > 0));
        all.everywhere("gtk-cursor-blink-time", "Net/CursorBlinkTime", Number(rate));
        all.gnome("cursor-blink", blink > 0);
        all.gnome("cursor-blink-time", rate);
        let click = shared.get("KDE", "DoubleClickInterval", 400);
        all.everywhere("gtk-double-click-time", "Net/DoubleClickTime", Number(click));
        all.gnome.push(("org.gnome.desktop.peripherals.mouse", "double-click", click.to_variant()));

        // GTK 4 doesn't have these any more.
        let (toolbar, name) = match &*shared.get("Toolbar style", "ToolButtonStyle", "TextBesideIcon".to_owned()) {
            "NoText" => (0, "icons"),
            "TextOnly" => (1, "text"),
            "TextBesideIcon" => (3, "both-horiz"),
            _ => (2, "both"),
        };
        all.older("gtk-toolbar-style", "Gtk/ToolbarStyle", Number(toolbar));
        all.gnome("toolbar-style", name);
        all.older("gtk-button-images", "Gtk/ButtonImages", Switch(shared.get("KDE", "ShowIconsOnPushButtons", true)));
        all.older("gtk-menu-images", "Gtk/MenuImages", Switch(shared.get("KDE", "ShowIconsInMenuItems", true)));

        let by_page = shared.get("KDE", "ScrollbarLeftClickNavigatesByPage", false);
        all.everywhere("gtk-primary-button-warps-slider", "Gtk/PrimaryButtonWarpsSlider", Switch(!by_page));
        let moves = shared.get("KDE", "AnimationDurationFactor", 1f64) > 1e-9;
        all.everywhere("gtk-enable-animations", "Gtk/EnableAnimations", Switch(moves));
        all.gnome("enable-animations", moves);
        let button = |c| match c {
            'X' => Some("close"),
            'I' => Some("minimize"),
            'A' => Some("maximize"),
            'M' => Some("icon"),
            _ => None,
        };
        let side = |key, other: &str| compositor.get("org.kde.kdecoration2", key, other.to_owned()).chars().filter_map(button).collect::<Vec<_>>().join(",");
        let order = format!("{}:{}", side("ButtonsOnLeft", "MS"), side("ButtonsOnRight", "HIAX"));
        all.ini("gtk-decoration-layout", Text(order.clone()));
        all.files.insert((Place::X, "Gtk/DecorationLayout"), Text(order.clone()));
        all.gnome.push(("org.gnome.desktop.wm.preferences", "button-layout", order.to_variant()));

        let is_dark = shared.get("Colors:Window", "BackgroundNormal", Color::rgb(239, 240, 241)).is_dark();
        all.ini("gtk-application-prefer-dark-theme", Switch(is_dark));
        all.gnome("color-scheme", if is_dark { "prefer-dark" } else { "prefer-light" });
        if !theme.is_empty() {
            let name = is_dark.then_some(theme).and_then(dark_theme).unwrap_or_else(|| theme.into());
            all.files.insert((Place::Two, THEME), Text(name.clone()));
            all.files.insert((Place::X, "Net/ThemeName"), Text(name));
        }
        if theme == BREEZE {
            all.buttons = buttons::pictures(&compositor, &shared, &breeze);
        }
        all
    }

    fn ini(&mut self, key: &'static str, value: Setting) {
        self.files.insert((Place::Three, key), value.clone());
        self.files.insert((Place::Four, key), value);
    }

    fn older(&mut self, key: &'static str, x: &'static str, value: Setting) {
        for (place, key) in [(Place::Two, key), (Place::Three, key), (Place::X, x)] {
            self.files.insert((place, key), value.clone());
        }
    }

    fn everywhere(&mut self, key: &'static str, x: &'static str, value: Setting) {
        self.older(key, x, value.clone());
        self.files.insert((Place::Four, key), value);
    }

    fn gnome(&mut self, key: &'static str, value: impl ToVariant) { self.gnome.push(("org.gnome.desktop.interface", key, value.to_variant())); }
}

/// What Breeze's GTK theme calls them. In a row: active windows, inactive ones, and what is disabled in both.
const COLORS: [[&str; 4]; 15] = [
    ["theme_fg_color", "theme_unfocused_fg_color", "insensitive_fg_color", "insensitive_unfocused_fg_color"],
    ["theme_bg_color", "theme_unfocused_bg_color", "insensitive_bg_color", "insensitive_unfocused_bg_color"],
    ["theme_text_color", "theme_unfocused_text_color", "insensitive_base_fg_color", "theme_unfocused_view_text_color"],
    ["theme_base_color", "theme_unfocused_base_color", "insensitive_base_color", "theme_unfocused_view_bg_color"],
    ["theme_selected_bg_color", "theme_unfocused_selected_bg_color", "insensitive_selected_bg_color", "insensitive_unfocused_selected_bg_color"],
    ["theme_selected_fg_color", "theme_unfocused_selected_fg_color", "insensitive_selected_fg_color", "insensitive_unfocused_selected_fg_color"],
    ["theme_button_background_normal", "theme_button_background_backdrop", "theme_button_background_insensitive", "theme_button_background_backdrop_insensitive"],
    ["theme_button_decoration_hover", "theme_button_decoration_hover_backdrop", "theme_button_decoration_hover_insensitive", "theme_button_decoration_hover_backdrop_insensitive"],
    ["theme_button_decoration_focus", "theme_button_decoration_focus_backdrop", "theme_button_decoration_focus_insensitive", "theme_button_decoration_focus_backdrop_insensitive"],
    ["theme_button_foreground_normal", "theme_button_foreground_backdrop", "theme_button_foreground_insensitive", "theme_button_foreground_backdrop_insensitive"],
    ["theme_button_foreground_active", "theme_button_foreground_active_backdrop", "theme_button_foreground_active_insensitive", "theme_button_foreground_active_backdrop_insensitive"],
    ["borders", "unfocused_borders", "insensitive_borders", "unfocused_insensitive_borders"],
    ["warning_color", "warning_color_backdrop", "warning_color_insensitive", "warning_color_insensitive_backdrop"],
    ["success_color", "success_color_backdrop", "success_color_insensitive", "success_color_insensitive_backdrop"],
    ["error_color", "error_color_backdrop", "error_color_insensitive", "error_color_insensitive_backdrop"],
];

/// The file colors.css
fn colors(shared: &Config) -> String {
    let contrast = shared.get("KDE", "frameContrast", 0.2f64).clamp(0., 1.);
    let shades = |set, state| shades(shared, set, state);
    let mut all = BTreeMap::new();
    for (at, state) in [State::Active, State::Inactive, State::Disabled, State::Disabled].into_iter().enumerate() {
        let [view, window, button, selection] = ["View", "Window", "Button", "Selection"].map(|set| shades(set, state));
        let row = [
            window.text, window.back, view.text, view.back, selection.back, selection.text, button.back, button.hover, button.focus, button.text, selection.text,
            window.back.mix(window.text, contrast), view.neutral, view.positive, view.negative,
        ];
        all.extend(COLORS.iter().zip(row).map(|(names, color)| (names[at].to_owned(), color)));
    }
    let [view, window, selection, tip] = ["View", "Window", "Selection", "Tooltip"].map(|set| shades(set, State::Active));
    let others = [
        ("theme_view_hover_decoration_color", view.hover), ("theme_view_active_decoration_color", view.hover), ("theme_hovering_selected_bg_color", selection.hover),
        ("theme_unfocused_selected_bg_color_alt", shades("Selection", State::Inactive).back), ("content_view_bg", view.back),
        ("link_color", view.link), ("link_visited_color", view.visited),
        ("tooltip_text", tip.text), ("tooltip_background", tip.back), ("tooltip_border", tip.back.mix(tip.text, contrast)),
    ];
    all.extend(others.map(|(name, color)| (name.to_owned(), color)));

    let has_header = !shared.keys("Colors:Header").is_empty() || !shared.keys(&format!("Colors:Header{}Inactive", saphirre_kde::config::INSIDE)).is_empty();
    let set = if has_header { "Header" } else { "Window" };
    let [active, inactive] = [State::Active, State::Inactive].map(|state| shades(set, state)).map(|s| [s.back, s.text]);
    let own = |state: &str, [back, text]: [Color; 2]| [shared.get("WM", &format!("{state}Background"), back), shared.get("WM", &format!("{state}Foreground"), text)];
    let title = if has_header { [active, inactive] } else { [own("active", active), own("inactive", inactive)] };
    for (part, [[back, text], [dim_back, dim_text]]) in [("header", [active, inactive]), ("titlebar", title)] {
        for (name, color) in [
            ("background", back), ("foreground", text), ("background_light", window.back), ("background_backdrop", dim_back), ("foreground_backdrop", dim_text),
            ("foreground_insensitive", dim_text), ("foreground_insensitive_backdrop", dim_text),
        ] {
            all.insert(format!("theme_{part}_{name}"), color);
        }
    }
    all.iter().map(|(name, color)| format!("@define-color {name}_breeze {};\n", color.hex())).collect()
}

/// Every line with this setting gets the new value, or goes away. If there is none, a new one becomes the first.
fn put(text: &[u8], start: &str, value: Option<&str>) -> Vec<u8> {
    let line = value.map(|v| format!("{start}{v}\n").into_bytes()).unwrap_or_default();
    let (mut out, mut is_there) = (Vec::new(), false);
    for old in text.split_inclusive(|b| *b == b'\n') {
        if old.trim_ascii_start().starts_with(start.as_bytes()) {
            is_there = true;
            out.extend(&line);
        } else {
            out.extend(old);
            if !old.ends_with(b"\n") {
                out.push(b'\n');
            }
        }
    }
    if is_there { out } else { [line, out].concat() }
}

/// What is in a file that we are about to change. If nobody can read it, it must not get lost.
fn before(file: &Path) -> Result<Vec<u8>> {
    match fs::read(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        all => all.with_context(|| file.display().to_string()),
    }
}

/// Both formats have a line for each setting.
fn change_lines(file: &Path, space: char, all: &[(&str, &Setting)]) -> Result<bool> {
    let old = before(file)?;
    let new = all.iter().fold(old.clone(), |text, (key, value)| {
        let value = match value {
            Text(t) => Some(format!("\"{t}\"")),
            Number(n) => Some(n.to_string()),
            Switch(on) => Some(i32::from(*on).to_string()),
            Gone => None,
        };
        put(&text, &format!("{key}{space}"), value.as_deref())
    });
    if old == new { Ok(false) } else { replace(file, &new).map(|()| true) }
}

fn change_ini(version: u32, all: &[(&str, &Setting)]) -> Result<bool> {
    let mut file = ini(version);
    for (key, value) in all {
        match value {
            Text(t) => file.set("Settings", key, t),
            Number(n) => file.set("Settings", key, n),
            Switch(on) => file.set("Settings", key, on),
            Gone => file.delete("Settings", key),
        }
    }
    let changed = !file.changed().is_empty();
    file.save()?;
    Ok(changed)
}

/// Programs load what stands here.
fn add_module(name: &str) -> Result<bool> {
    let old = current(MODULES);
    let mut all: Vec<_> = old.split(':').filter(|m| !m.is_empty()).collect();
    if all.contains(&name) {
        return Ok(false);
    }
    all.push(name);
    change_ini(3, &[(MODULES, &Text(all.join(":")))])
}

/// Programs from GNOME read these on Wayland. Nothing is there without its schemas.
fn change_gnome(all: &[(&str, &str, Variant)]) {
    let Some(schemas) = gio::SettingsSchemaSource::default() else { return };
    for (schema, key, value) in all {
        if schemas.lookup(schema, true).is_some_and(|s| s.has_key(key)) && let Err(e) = gio::Settings::new(schema).set_value(key, value) {
            eprintln!("can't change {schema} {key}: {e}");
        }
    }
    gio::Settings::sync();
}

/// The newest one of the user's
fn xsettingsd() -> Option<i32> {
    let all = fs::read_dir("/proc").ok()?.flatten().filter_map(|p| p.file_name().to_str()?.parse::<i32>().ok());
    let mine = all.filter(|p| fs::metadata(format!("/proc/{p}")).is_ok_and(|m| m.uid() == getuid().as_raw()));
    mine.filter(|p| fs::read_to_string(format!("/proc/{p}/comm")).is_ok_and(|c| c.trim() == "xsettingsd")).max()
}

/// It ends if it isn't prepared for the signal yet.
fn is_prepared(process: i32) -> Option<bool> {
    let status = fs::read_to_string(format!("/proc/{process}/status")).ok()?;
    let caught = status.lines().find_map(|l| l.strip_prefix("SigCgt:"))?;
    Some(u64::from_str_radix(caught.trim(), 16).ok()? >> (Signal::HUP.as_raw() - 1) & 1 == 1)
}

fn tell_x11() -> Result<()> {
    let Some(process) = xsettingsd() else { return crate::start("xsettingsd", &[], None) };
    for _ in 0..60 {
        match is_prepared(process) {
            Some(true) => return Ok(kill_process(Pid::from_raw(process).context("odd process")?, Signal::HUP)?),
            Some(false) => thread::sleep(Duration::from_millis(50)),
            None => return crate::start("xsettingsd", &[], None),
        }
    }
    Ok(())
}

/// One that fails must not keep the others from getting theirs.
fn tried<T: Default>(what: &str, result: Result<T>) -> T {
    result.unwrap_or_else(|e| {
        eprintln!("{what}: {e:#}");
        T::default()
    })
}

/// For GTK 3: only its module reads them. The pictures come first, because programs read all of it again when the last file changes.
fn change_buttons(all: &[(String, String)]) -> Result<()> {
    let folder = gtk_folder(3);
    let style = folder.join("window_decorations.css");
    if all.is_empty() {
        for version in [3, 4] {
            let _ = fs::remove_file(gtk_folder(version).join("window_decorations.css"));
        }
        return Ok(());
    }
    let mut is_new = false;
    fs::create_dir_all(folder.join("assets"))?;
    for (name, picture) in all {
        let file = folder.join("assets").join(name);
        if fs::read(&file).ok().as_deref() != Some(picture.as_bytes()) {
            replace(&file, picture.as_bytes())?;
            is_new = true;
        }
    }
    let source = themes().map(|f| f.join("Breeze/window_decorations.css")).find(|f| f.is_file()).context("Breeze's GTK theme is missing")?;
    let text = fs::read(source)?;
    if is_new || fs::read(&style).ok().as_deref() != Some(&*text) {
        replace(&style, &text)?;
    }
    Ok(())
}

fn change_colors(text: &str) -> Result<()> {
    for version in [3, 4] {
        let folder = gtk_folder(version);
        let (colors, style) = (folder.join("colors.css"), folder.join("gtk.css"));
        fs::create_dir_all(&folder)?;
        if fs::read_to_string(&colors).ok().as_deref() != Some(text) {
            replace(&colors, text.as_bytes())?;
        }
        let (old, import) = (before(&style)?, b"@import 'colors.css';");
        if !old.windows(import.len()).any(|w| w == import) {
            replace(&style, &[old.trim_ascii(), import].join(&b'\n'))?;
        }
    }
    Ok(())
}

/// Writes what is different from last time. Until KDE's settings change again, other tools may have their way.
/// Says whether there are new modules, and whether it's about animations.
fn change(last: &Wanted, new: &Wanted) -> [bool; 2] {
    let of = |place| new.files.iter().filter(|(key, value)| key.0 == place && last.files.get(key) != Some(value)).map(|((_, name), value)| (*name, value)).collect::<Vec<_>>();
    let home = env::home_dir().unwrap_or_default().join(".gtkrc-2.0");
    // It can be a list.
    let two = env::var_os("GTK2_RC_FILES").filter(|f| !f.is_empty() && !f.to_string_lossy().contains(":/")).map_or(home, PathBuf::from);
    tried("GTK 2", change_lines(&two, '=', &of(Place::Two)));
    let [three, four] = [(3, Place::Three), (4, Place::Four)].map(|(version, place)| tried("GTK's settings", change_ini(version, &of(place))));
    let x = user_folder().join("xsettingsd");
    let is_new = tried("programs on X11", fs::create_dir_all(&x).map_err(Into::into).and_then(|()| change_lines(&x.join("xsettingsd.conf"), ' ', &of(Place::X))));
    if is_new || xsettingsd().is_none() {
        tried("programs on X11", tell_x11());
    }
    change_gnome(&new.gnome.iter().filter(|g| !last.gnome.contains(g)).cloned().collect::<Vec<_>>());
    if last.buttons != new.buttons || last.files.is_empty() {
        tried("buttons in title bars", change_buttons(&new.buttons));
    }
    let mut has_modules = tried("GTK's modules", add_module("colorreload-gtk-module"));
    if !new.buttons.is_empty() {
        has_modules |= tried("GTK's modules", add_module("window-decorations-gtk-module"));
    }
    [has_modules, three || four]
}

/// What GTK programs on Wayland ask for, if there is no GNOME.
struct Settings;

#[interface(name = "org.gtk.Settings")]
impl Settings {
    /// When the fonts have changed. Nobody knows, so: just now.
    #[zbus(property, name = "FontconfigTimestamp")]
    fn fonts(&self) -> i64 { jiff::Timestamp::now().as_second() }

    #[zbus(property, name = "Modules")]
    fn modules(&self) -> String { current(MODULES) }

    #[zbus(property, name = "EnableAnimations")]
    fn animations(&self) -> bool { current("gtk-enable-animations") == "true" }
}

/// For System Settings
struct Themes {
    changed: Sender<()>,
    preview: Option<OwnedFd>,
}

#[interface(name = "org.kde.GtkConfig")]
impl Themes {
    #[zbus(name = "gtkTheme")]
    fn theme(&self) -> String { current(THEME) }

    #[zbus(name = "setGtkTheme")]
    async fn set_theme(&self, theme_name: String) {
        blocking::unblock(move || {
            for version in [3, 4] {
                tried("GTK's theme", change_ini(version, &[(THEME, &Text(theme_name.clone()))]));
            }
            change_gnome(&[("org.gnome.desktop.interface", "gtk-theme", theme_name.to_variant())]);
        }).await;
        let _ = self.changed.try_send(());
    }

    /// Opens a window in this theme. If there is one already, it's closed instead.
    #[zbus(name = "showGtkThemePreview")]
    fn preview(&mut self, theme_name: &str) {
        if self.preview.take().is_some_and(|old| pidfd_send_signal(&old, Signal::KILL).is_ok()) {
            return;
        }
        let color = Config::open("kdeglobals").get("Colors:Window", "BackgroundNormal", Color::rgb(239, 240, 241));
        let variant = if color.is_dark() { "dark" } else { "light" };
        let open = || -> Result<OwnedFd> {
            let mut child = Command::new("/usr/lib/gtk3_preview").env("GTK_THEME", format!("{theme_name}:{variant}")).spawn()?;
            let window = pidfd_open(Pid::from_child(&child), PidfdFlags::empty());
            thread::spawn(move || child.wait());
            Ok(window?)
        };
        self.preview = tried("a preview", open().map(Some));
    }
}

/// Whether it is about us, and whether the whole look is new.
fn is_ours(message: &Message) -> Option<bool> {
    let header = message.header();
    let path = header.path()?;
    FILES.iter().find(|f| path.as_str().strip_prefix('/') == Some(f))?;
    let all: HashMap<String, Vec<Vec<u8>>> = message.body().deserialize().unwrap_or_default();
    Some(all.get("KDE").is_some_and(|keys| keys.iter().any(|k| k == b"LookAndFeelPackage")))
}

pub async fn run(bus: Connection, ready: Ready) -> Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).interface("org.kde.kconfig.notify")?.member("ConfigChanged")?.build();
    let mut news = service::listen(&bus, rule).await?;
    let (changed, themes) = async_channel::bounded(1);
    let mut own = Offer::new(&bus, "/GtkConfig", Themes { changed, preview: None }).await?;
    own.name("org.kde.GtkConfig").await?;
    let path = "/org/gtk/Settings";
    // Whoever wants programs to ask the portal doesn't need this.
    let mut settings = None;
    if env::var("GTK_USE_PORTAL").as_deref() != Ok("1") {
        // If somebody else has the name, for example GNOME's service, programs get these from there.
        tried("GTK's settings on the bus", settings.insert(Offer::new(&bus, path, Settings).await?).name("org.gtk.Settings").await.map_err(Into::into));
    }
    drop(ready);
    let mut last = Wanted::default();
    loop {
        let (is_new, [modules, animations]);
        (last, is_new, [modules, animations]) = blocking::unblock(move || {
            let new = Wanted::new(&current(THEME));
            let changed = change(&last, &new);
            let is_new = last.colors != new.colors;
            (new, is_new, changed)
        }).await;
        if let Ok(object) = bus.object_server().interface::<_, Settings>(path).await {
            let to: &SignalEmitter = object.signal_emitter();
            if modules {
                Settings.modules_changed(to).await?;
            }
            if animations {
                Settings.enable_animations_changed(to).await?;
            }
        }
        if is_new {
            if modules {
                Timer::after(LOADING).await;
            }
            let colors = last.colors.clone();
            blocking::unblock(move || tried("GTK's colours", change_colors(&colors))).await;
        }
        let next = async {
            loop {
                if let Some(is_all) = is_ours(&news.next().await.context("no bus")??) {
                    return anyhow::Ok(is_all);
                }
            }
        };
        let mut is_all = future::or(next, async { Ok(themes.recv().await.map(|()| false)?) }).await?;
        Timer::after(PAUSE).await;
        while let Some(Some(message)) = future::poll_once(news.next()).await {
            is_all |= is_ours(&message?).unwrap_or(false);
        }
        if is_all {
            last = Wanted::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts() {
        let name = |text: &str| Font::read(text, "Other").named(",");
        assert_eq!(name("Noto Sans,11,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"), "Noto Sans, 11");
        assert_eq!(name("Inter,10.5,-1,5,600,1,0,0,0,0,0,0,0,0,75,1"), "Inter, Semi-Bold Italic Condensed 11");
        assert_eq!(name("Noto Sans,10,-1,5,75,0,0,0,0,0"), "Noto Sans, Bold 10");
        assert_eq!([name("Hack,-1,16,5,400,0,0,0,0,0,0,0,0,0,0,1"), name("Hack"), name("")], ["Hack, 12", "Hack, 10", "Other, 10"]);
        assert_eq!(Font::read("A,9,-1,5,100,0,0,0,0,0,0,0,0,0,0,1", "").named(""), "A Thin 9");
    }

    #[test]
    fn lines() {
        let old = "# gtk-font-name=\"a\"\ngtk-font-name=\"b\"\n  gtk-font-name=\"c\"\nother=1";
        assert_eq!(put(old.as_bytes(), "gtk-font-name=", Some("\"d\"")), b"# gtk-font-name=\"a\"\ngtk-font-name=\"d\"\ngtk-font-name=\"d\"\nother=1\n");
        assert_eq!(put(b"a 1\n", "b ", Some("2")), b"b 2\na 1\n");
        assert_eq!([put(b"a 1\nXft/DPI 5\n", "Xft/DPI ", None), put(b"", "a ", None)], [&b"a 1\n"[..], b""]);
    }

    /// Whatever people have written there stays, and nothing takes the place of what nobody can read.
    #[test]
    fn nothing_is_lost() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("gtkrc");
        assert!(change_lines(&file, '=', &[("a", &Number(1))]).unwrap());
        fs::write(&file, b"# f\xfcr mich\na=1\n").unwrap();
        assert!(change_lines(&file, '=', &[("a", &Number(2))]).unwrap());
        assert_eq!(fs::read(&file).unwrap(), b"# f\xfcr mich\na=2\n");
        assert!(!change_lines(&file, '=', &[("a", &Number(2))]).unwrap());
        let link = folder.path().join("link");
        std::os::unix::fs::symlink("gtkrc", &link).unwrap();
        assert!(change_lines(&link, '=', &[("a", &Number(3))]).unwrap());
        assert!(link.is_symlink());
        assert_eq!(fs::read(&file).unwrap(), b"# f\xfcr mich\na=3\n");
        // Nobody can read a folder either.
        let other = folder.path().join("other");
        fs::create_dir(&other).unwrap();
        assert!(change_lines(&other, '=', &[("a", &Number(2))]).is_err());
    }

    #[test]
    fn prepared() {
        assert_eq!(is_prepared(i32::MAX), None);
        assert!(is_prepared(std::process::id().cast_signed()).is_some());
    }
}
