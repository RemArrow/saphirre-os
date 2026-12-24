//! The KDE global theme that ties a rice together, and the panels.
use crate::apps::{color_groups, font};
use crate::model::{Edge, Hide, Length, Manifest, Mode, Panel, Place, Rice, WIDGETS};
use crate::out::Out;
use crate::window::letters;
use anyhow::{Context, Result};
use serde_json::json;
use std::fmt::Write;
use std::fs;

pub const SHELL: &str = "org.saphirre.desktop";

/// Names of everything made from a rice.
pub fn package(name: &str) -> String { format!("org.saphirre.{name}") }

/// (file, group, key, value). One list for the global theme, for the system's defaults and for switching.
pub fn settings(rice: &Rice, name: &str) -> Vec<(&'static str, &'static str, &'static str, String)> {
    let m = &rice.m;
    let dark = m.mode == Mode::Dark;
    let ui = font(&m.fonts.ui, m.fonts.size, 400);
    let icons = m.icons.theme.clone().unwrap_or_else(|| if dark { "breeze-dark" } else { "breeze" }.into());
    let border = if m.shape.border == 0 { "None" } else { "Tiny" };
    vec![
        ("kdeglobals", "KDE", "widgetStyle", "Union".into()),
        ("kdeglobals", "KDE", "unionStyle", name.into()),
        ("kdeglobals", "KDE", "AnimationDurationFactor", format!("{}", if m.motion.speed == 0.0 { 0.0 } else { (100.0 / m.motion.speed).round() / 100.0 })),
        ("kdeglobals", "General", "ColorScheme", name.into()),
        ("kdeglobals", "General", "font", ui.clone()),
        ("kdeglobals", "General", "menuFont", ui.clone()),
        ("kdeglobals", "General", "toolBarFont", ui),
        ("kdeglobals", "General", "smallestReadableFont", font(&m.fonts.ui, m.fonts.size - 1, 400)),
        ("kdeglobals", "General", "fixed", font(&m.fonts.mono, m.fonts.size, 400)),
        ("kdeglobals", "Icons", "Theme", icons),
        ("kdeglobals", "WM", "activeFont", font(&m.fonts.ui, m.fonts.size, 500)),
        ("plasmarc", "Theme", "name", name.into()),
        ("kcminputrc", "Mouse", "cursorTheme", m.icons.cursor.clone().unwrap_or_else(|| "breeze_cursors".into())),
        ("kcminputrc", "Mouse", "cursorSize", m.icons.cursor_size.unwrap_or(24).to_string()),
        ("kwinrc", "org.kde.kdecoration2", "library", "org.kde.kwin.aurorae.v2".into()),
        ("kwinrc", "org.kde.kdecoration2", "theme", format!("__aurorae__svg__{name}")),
        ("kwinrc", "org.kde.kdecoration2", "ButtonsOnLeft", letters(&m.window.buttons_left)),
        ("kwinrc", "org.kde.kdecoration2", "ButtonsOnRight", letters(&m.window.buttons_right)),
        ("kwinrc", "org.kde.kdecoration2", "BorderSizeAuto", "false".into()),
        ("kwinrc", "org.kde.kdecoration2", "BorderSize", border.into()),
        ("kwinrc", "TabBox", "LayoutName", "org.saphirre.switcher".into()),
        ("ksplashrc", "KSplash", "Theme", package(name)),
        ("ksplashrc", "KSplash", "Engine", "KSplashQML".into()),
        ("konsolerc", "Desktop Entry", "DefaultProfile", format!("{name}.profile")),
    ]
}

/// The wallpaper: a file of this rice (relative to the data folder), or the name of an installed one.
pub fn wallpaper(rice: &Rice, name: &str) -> Option<String> {
    let w = &rice.m.wallpaper;
    if w.file.is_some() { Some(name.to_string()) } else { w.installed.clone() }
}

fn plugin(widget: &str) -> &str { WIDGETS.iter().find(|(n, _)| *n == widget).map_or(widget, |(_, id)| id) }

/// Plasma's scripting language sets up the panels. Everything here is a checked number, a fixed word or a checked plugin id.
/// With `old`, the panels that are there go away, but pinned apps move over, and so do widgets that the rice before (whose panels
/// `old` lists) didn't place: the user added those.
pub fn panel_script(panels: &[Panel], old: Option<&[Panel]>) -> String {
    let mut list = Vec::new();
    for p in panels {
        let mut widgets: Vec<&str> = p.start.iter().map(|w| plugin(w)).collect();
        let spacer = plugin("spacer");
        if p.length == Length::Fill { widgets.push(spacer); }
        widgets.extend(p.middle.iter().map(|w| plugin(w)));
        if p.length == Length::Fill && !p.middle.is_empty() { widgets.push(spacer); }
        widgets.extend(p.end.iter().map(|w| plugin(w)));
        list.push(json!({
            "edge": match p.edge { Edge::Bottom => "bottom", Edge::Top => "top", Edge::Left => "left", Edge::Right => "right" },
            "size": p.size, "floating": p.floating,
            "length": match p.length { Length::Fill => "fill", Length::Fit => "fit" },
            "align": match p.align { Place::Start => "left", Place::Center => "center", Place::End => "right" },
            "hide": match p.hide { Hide::Never => "none", Hide::Auto => "autohide", Hide::Dodge => "dodgewindows" },
            "widgets": widgets,
        }));
    }
    let mut known: Vec<&str> = panels.iter().chain(old.unwrap_or_default())
        .flat_map(|p| p.start.iter().chain(&p.middle).chain(&p.end)).map(|w| plugin(w))
        .chain([
            "org.kde.plasma.panelspacer",
            // KDE's own versions of what a rice places. They are replaced, not kept twice.
            "org.kde.plasma.kickoff", "org.kde.plasma.kicker", "org.kde.plasma.kickerdash", "org.kde.plasma.icontasks", "org.kde.plasma.taskmanager",
        ]).collect();
    known.sort_unstable();
    known.dedup();
    include_str!("panels.js")
        .replace("@PANELS@", &serde_json::to_string(&list).unwrap_or_default())
        .replace("@KNOWN@", &serde_json::to_string(&known).unwrap_or_default())
        .replace("@REPLACE@", if old.is_some() { "true" } else { "false" })
}

fn ini(list: &[(&str, &str, &str, String)], nested: bool) -> String {
    let mut out = String::new();
    let mut last = ("", "");
    for (file, group, key, value) in list {
        if (*file, *group) != last {
            let _ = if nested { write!(out, "\n[{file}][{group}]\n") } else { write!(out, "\n[{group}]\n") };
            last = (file, group);
        }
        let _ = writeln!(out, "{key}={value}");
    }
    out.trim_start().to_string()
}

pub fn write(rice: &Rice, name: &str, out: &mut Out) -> Result<()> {
    let m: &Manifest = &rice.m;
    let (id, set) = (package(name), settings(rice, name));
    let dir = format!("plasma/look-and-feel/{id}");
    out.json(&format!("{dir}/metadata.json"), &json!({
        "KPackageStructure": "Plasma/LookAndFeel",
        "KPlugin": { "Id": id, "Name": m.name, "Description": m.description, "License": m.license, "Authors": [{ "Name": m.author }], "Version": "1" },
        "X-Saphirre-Rice": rice.id,
        "X-Plasma-APIVersion": "2",
    }))?;
    let picture = wallpaper(rice, name).map(|w| format!("\n[Wallpaper]\nImage={w}\n")).unwrap_or_default();
    out.put(&format!("{dir}/contents/defaults"), (ini(&set, true) + &picture).as_bytes())?;
    if let Some(file) = &m.wallpaper.file {
        let ext = file.rsplit('.').next().unwrap_or("png").to_lowercase();
        out.put(&format!("wallpapers/{name}/contents/images/3840x2160.{ext}"), &fs::read(rice.dir.join(file)).context("could not read the wallpaper")?)?;
        out.json(&format!("wallpapers/{name}/metadata.json"),
            &json!({ "KPlugin": { "Id": name, "Name": m.name, "License": m.license, "Authors": [{ "Name": m.author }] } }))?;
    }
    if !m.panels.is_empty() {
        out.put(&format!("{dir}/contents/layouts/{SHELL}-layout.js"), panel_script(&m.panels, None).as_bytes())?;
    }
    if rice.dir.join("preview.png").is_file() {
        let p = fs::read(rice.dir.join("preview.png"))?;
        out.put(&format!("{dir}/contents/previews/preview.png"), &p)?;
    }
    let c = &m.colors;
    out.put(&format!("{dir}/contents/splash/Splash.qml"), include_str!("splash.qml")
        .replace("@BASE@", &c.base.to_string()).replace("@LINE@", &c.line.to_string()).replace("@FOCUS@", &c.focus.to_string()).as_bytes())
}

/// System-wide defaults (/etc/xdg) that make `rice` the look of a new account.
pub fn defaults(rice: &Rice, name: &str, out: &mut Out) -> Result<()> {
    let mut set = settings(rice, name);
    set.push(("kdeglobals", "KDE", "LookAndFeelPackage", package(name)));
    set.push(("kwinrc", "Plugins", "blurEnabled", "false".into()));
    set.push(("kscreenlockerrc", "Greeter", "WallpaperPlugin", "org.kde.image".into()));
    set.push(("plasmashellrc", "Shell", "ShellPackage", SHELL.into()));
    set.push(("kded6rc", "Module-kded_plasma_welcome", "autoload", "false".into()));
    set.sort_by_key(|(f, g, ..)| (*f, *g));
    let mut files: Vec<&str> = set.iter().map(|(f, ..)| *f).collect();
    files.dedup();
    for file in files {
        let mine: Vec<_> = set.iter().filter(|(f, ..)| *f == file).cloned().collect();
        let mut text = ini(&mine, false);
        if file == "kdeglobals" { text += &("\n".to_string() + &color_groups(&rice.m.colors)); }
        if file == "kscreenlockerrc" && let Some(w) = wallpaper(rice, name) {
            let _ = write!(text, "\n[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///usr/share/wallpapers/{w}/\n");
        }
        out.put(file, text.as_bytes())?;
    }
    Ok(())
}
