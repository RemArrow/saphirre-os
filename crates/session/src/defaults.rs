// SPDX-FileCopyrightText: 2002 Karol Szwed <gallium@kde.org>
// SPDX-FileCopyrightText: 2014 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2019 Kevin Ottens <kevin.ottens@enioka.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! What the global theme wants, before any program looks at it. The settings of the user are above all of this.
use crate::environment::Places;
use anyhow::{Context, Result};
use saphirre_kde::config::{Config, INSIDE, replace};
use saphirre_kde::colors;
use saphirre_kde::daylight::Schedule;
use std::fs;
use std::path::PathBuf;

const BREEZE: &str = "org.kde.breeze.desktop";
const DARK: &str = "org.kde.breezedark.desktop";
/// Says whose settings are in the folder `kdedefaults`.
const OWNER: &str = "package";

/// What a theme says, where it says so, and what is meant if it doesn't. A part only counts if the theme has one of its
/// settings that are marked.
struct Part {
    /// Also when the theme only changes for the night
    is_look: bool,
    settings: &'static [Setting],
}

struct Setting {
    from: [&'static str; 3],
    to: [&'static str; 3],
    other: &'static str,
    is_mark: bool,
}

const fn setting(from: [&'static str; 3]) -> Setting { Setting { from, to: from, other: "", is_mark: true } }

const DECORATION: &str = "org.kde.kdecoration2";
const PARTS: [Part; 9] = [
    Part { is_look: true, settings: &[setting(["kdeglobals", "KDE", "widgetStyle"])] },
    Part { is_look: true, settings: &[setting(["kdeglobals", "Icons", "Theme"])] },
    Part { is_look: true, settings: &[setting(["plasmarc", "Theme", "name"])] },
    Part { is_look: true, settings: &[setting(["kcminputrc", "Mouse", "cursorTheme"])] },
    Part { is_look: true, settings: &[Setting { to: ["kwinrc", "TabBox", "LayoutName"], ..setting(["kwinrc", "WindowSwitcher", "LayoutName"]) }] },
    Part { is_look: false, settings: &[setting(["kwinrc", "Windows", "Placement"])] },
    Part {
        is_look: true,
        settings: &[
            Setting { other: "org.kde.breeze", ..setting(["kwinrc", DECORATION, "library"]) },
            Setting { other: "Breeze", is_mark: false, ..setting(["kwinrc", DECORATION, "theme"]) },
            Setting { other: "false", ..setting(["kwinrc", DECORATION, "NoPlugin"]) },
        ],
    },
    Part {
        is_look: true,
        settings: &[
            setting(["kdeglobals", "General", "font"]), setting(["kdeglobals", "General", "fixed"]), setting(["kdeglobals", "General", "smallestReadableFont"]),
            setting(["kdeglobals", "General", "toolBarFont"]), setting(["kdeglobals", "General", "menuFont"]), setting(["kdeglobals", "WM", "activeFont"]),
        ],
    },
    Part { is_look: true, settings: &[setting(["kwinrc", DECORATION, "BorderSize"])] },
];
/// The one part of the layout that isn't a matter of the panels
const BUTTONS: [&str; 2] = ["ButtonsOnLeft", "ButtonsOnRight"];

/// A file of the theme, or of Breeze if the theme has none.
fn file(places: &Places, theme: &str, name: &str) -> Option<PathBuf> { [theme, BREEZE].iter().find_map(|t| places.data(&format!("plasma/look-and-feel/{t}/contents/{name}"))) }

fn read(file: &std::path::Path) -> Config { Config::at(&file.to_string_lossy(), PathBuf::new(), Vec::new(), false) }

/// Theme for this time of the day, if it changes
fn by_daylight(places: &Places, settings: &Config) -> Option<String> {
    let state = Config::at("lookandfeelautoswitcherstaterc", places.state.clone(), Vec::new(), false);
    let schedule = Schedule::read(&state.text("DarkLightCycle", "SerializedSchedule")?)?;
    let (is_day, _) = schedule.is_day(jiff::Timestamp::now().as_millisecond(), &jiff::tz::TimeZone::system())?;
    let (key, other) = if is_day { ("DefaultLightLookAndFeel", BREEZE) } else { ("DefaultDarkLookAndFeel", DARK) };
    Some(settings.get("KDE", key, other.to_owned()))
}

/// Writes what this theme wants into the folder for that. Later, `kdedefaults` is before the settings of the system.
fn write(places: &Places, theme: &str, only_look: bool) -> Result<()> {
    let folder = places.defaults();
    let mut files = ["kdeglobals", "plasmarc", "kcminputrc", "kwinrc", "ksplashrc"].map(|name| (name, Config::at(name, folder.clone(), Vec::new(), false)));
    let mut set = |[name, group, key]: [&str; 3], value: &str| {
        if let Some((_, config)) = files.iter_mut().find(|(n, _)| *n == name) {
            config.set(group, key, &value.to_owned());
        }
    };
    if let Some(layout) = file(places, theme, "layouts/defaults").map(|f| read(&f)).filter(|_| !only_look) {
        let sides = BUTTONS.map(|key| layout.text(&["kwinrc", DECORATION].join(&INSIDE.to_string()), key).unwrap_or_default());
        if sides.iter().any(|s| !s.is_empty()) {
            BUTTONS.iter().zip(&sides).for_each(|(key, side)| set(["kwinrc", DECORATION, key], side));
        }
    }
    if let Some(wanted) = file(places, theme, "defaults").map(|f| read(&f)) {
        let text = |[file, group, key]: [&str; 3]| wanted.text(&format!("{file}{INSIDE}{group}"), key).unwrap_or_default();
        for part in PARTS.iter().filter(|p| p.is_look || !only_look) {
            if !part.settings.iter().any(|s| s.is_mark && !text(s.from).is_empty()) {
                continue;
            }
            for one in part.settings {
                let value = text(one.from);
                let value = if value.is_empty() { one.other } else { &value };
                if !value.is_empty() {
                    // Some themes write its name like this.
                    set(one.to, if value == "breeze" && one.from[2] == "widgetStyle" { "Breeze" } else { value });
                }
            }
        }
        let scheme = text(["kdeglobals", "General", "ColorScheme"]);
        let own = file(places, theme, "colors").is_some();
        let name = if scheme.is_empty() && own { places.data(&format!("plasma/look-and-feel/{theme}/metadata.json")).and_then(|f| title(&f)).unwrap_or_default() } else { scheme };
        if !name.is_empty() && (own || places.scheme(&name).is_some()) {
            set(["kdeglobals", "General", "ColorScheme"], &name);
        }
        if file(places, theme, "splash/Splash.qml").is_some() {
            let splash = text(["ksplashrc", "KSplash", "Theme"]);
            set(["ksplashrc", "KSplash", "Theme"], if splash.is_empty() { theme } else { &splash });
            set(["ksplashrc", "KSplash", "Engine"], "KSplashQML");
        }
        for (_, mut config) in files {
            config.save()?;
        }
        // One that isn't there yet has another chance at the next login.
        let is_there = places.data(&format!("plasma/look-and-feel/{theme}")).is_some();
        let owner = if is_there { theme } else { BREEZE };
        replace(&folder.join(OWNER), owner.as_bytes()).context("the theme's settings have no owner")?;
    }
    Ok(())
}

/// The name of a theme for people
fn title(file: &std::path::Path) -> Option<String> {
    let all: serde_json::Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    Some(all.get("KPlugin")?.get("Name")?.as_str()?.to_owned())
}

/// The theme and its colours can have changed since the last time: at night, or with an update.
pub fn prepare(places: &Places) -> Result<()> {
    let folder = places.defaults();
    fs::create_dir_all(&folder)?;
    let mut settings = places.config("kdeglobals");
    let known = settings.get("KDE", "LookAndFeelPackage", BREEZE.to_owned());
    let new = Some(()).filter(|()| settings.get("KDE", "AutomaticLookAndFeel", false)).and_then(|()| by_daylight(places, &settings));
    let (theme, only_look) = (new.clone().unwrap_or_else(|| known.clone()), new.is_some());
    if theme != known {
        settings.set_unless("KDE", "LookAndFeelPackage", &theme, BREEZE.to_owned());
        settings.save()?;
    }
    let owner = fs::read_to_string(folder.join(OWNER)).unwrap_or_default();
    if owner.split_inclusive('\n').next() != Some(&*theme) {
        write(places, &theme, only_look)?;
    }
    renew_colors(places)
}

/// After an update of the colour scheme, programs still have the old colours.
fn renew_colors(places: &Places) -> Result<()> {
    let mut settings = places.config("kdeglobals");
    let scheme = settings.get("General", "ColorScheme", "BreezeLight".to_owned());
    let known = settings.text("General", "ColorSchemeHash").unwrap_or_default();
    let Some((file, is_exact)) = places.scheme(&scheme) else { return Ok(()) };
    // KDE doesn't find schemes with names like this. Leave them alone until somebody has chosen one.
    if (is_exact && known.is_empty()) || colors::mark(&fs::read(&file)?) == known {
        return Ok(());
    }
    let mut defaults = Config::at("kdeglobals", places.defaults(), Vec::new(), false);
    defaults.set("General", "ColorScheme", &scheme);
    defaults.save()?;
    colors::apply(&file, &mut settings, None)?;
    settings.revert("General", "ColorScheme");
    settings.save()
}
