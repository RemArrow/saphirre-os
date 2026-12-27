// SPDX-FileCopyrightText: 2007 Matthew Woehlke <mw_triad@users.sourceforge.net>
// SPDX-FileCopyrightText: 2005-2007 Fredrik Höglund <fredrik@kde.org>
// SPDX-FileCopyrightText: 2021 Dan Leinir Turthra Jensen <admin@leinir.dk>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `plasma-apply-colorscheme`, `plasma-apply-cursortheme`, `plasma-apply-desktoptheme` and `plasma-apply-wallpaperimage`:
//! how the desktop looks. Without a word that they know, the first three say what there is.
use crate::bus::{self, News};
use crate::options::{End, Given, HELP, Option as Choice, Tool, flag, with};
use crate::order;
use saphirre_kde::colors::{self, Color};
use saphirre_kde::config::{Config, own_place};
use saphirre_kde::mime::data_folders;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

/// The numbers of what has changed, for `KGlobalSettings`
const PALETTE: i32 = 0;
const POINTER: i32 = 5;
/// Not only for us: it tells old programs about the pointer, too.
const FOR_X11: &str = "/usr/lib/plasma-setup-xwayland";

/// All that Qt knows
const NAMES: &str = include_str!("colors");

const LIST: Choice = flag(&["list-themes"], "Show all the themes available on the system (and which is the current theme)");

pub const COLORS: Tool = Tool {
    name: "plasma-apply-colorscheme",
    about: "This tool allows you to set the color scheme for the current Plasma session, without accidentally setting it to one that is either not available, or which is already set.",
    options: &[
        HELP[0],
        HELP[1],
        flag(&["list-schemes", "l"], "Show all the color schemes available on the system (and which is the current theme)"),
        with(&["accent-color", "a"], "The name of the accent color you want to set. SVG color names (https://www.w3.org/TR/SVG11/types.html#ColorKeywords) and hex color codes are supported. Quote the hex code if there is possibility of shell expansion", "accentColor", "0"),
    ],
    words: &[["colorscheme", "The name of the color scheme you wish to set for your current Plasma session (passing a full path will only use the last part of the path)", "colorscheme"]],
    has_window: true,
    ..Tool::NONE
};

pub const POINTERS: Tool = Tool {
    name: "plasma-apply-cursortheme",
    about: "This tool allows you to set the mouse pointer theme for the current Plasma session, without accidentally setting it to one that is either not available, or which is already set.",
    options: &[HELP[0], HELP[1], LIST, with(&["size"], "Use a specific size, rather than the theme default size", "size", "")],
    words: &[["cursortheme", "The name of the pointer theme you wish to set for your current Plasma session (passing a full path will only use the last part of the path)", "cursortheme"]],
    has_window: true,
    ..Tool::NONE
};

pub const STYLES: Tool = Tool {
    name: "plasma-apply-desktoptheme",
    about: "This tool allows you to set the theme of the current Plasma session, without accidentally setting it to one that is either not available, or which is already set.",
    options: &[HELP[0], HELP[1], LIST],
    words: &[["themename", "The name of the theme you wish to set for your current Plasma session (passing a full path will only use the last part of the path)", "themename"]],
    has_window: true,
    ..Tool::NONE
};

pub const WALLPAPER: Tool = Tool {
    name: "plasma-apply-wallpaperimage",
    about: "This tool allows you to set an image as the wallpaper for the Plasma session.",
    options: &[HELP[0], HELP[1], with(&["f", "fill-mode"], "Specify the fill mode (e.g., stretch, preserveAspectCrop, etc.)", "fill-mode", "")],
    words: &[["imagefile", "An image file or an installed wallpaper kpackage that you wish to set as the wallpaper for your Plasma session", "imagefile"]],
    ..Tool::NONE
};

/// What people see of it, and what the settings call it
#[derive(Debug, PartialEq, Eq)]
struct Theme {
    title: String,
    name: String,
}

/// They say everything on the usual output, also what went wrong.
fn says(text: &str, code: u8) -> End { End { code, ..End::says(text) } }

fn no_such(what: &str, all: &[Theme]) -> End {
    let names: Vec<_> = all.iter().map(|t| &*t.name).collect();
    says(&format!("Could not find theme {what}. The theme should be one of the following options: {}", names.join(", ")), 255)
}

/// Qt ignores hidden ones, unless it is asked for them, and small and capital letters.
fn names_in(folder: &Path, hidden: bool, fits: impl Fn(&Path) -> bool) -> Vec<String> {
    let all = fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| fits(&e.path()));
    let mut names: Vec<_> = all.map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| hidden || !n.starts_with('.')).collect();
    names.sort_by_cached_key(|n| (n.to_lowercase().encode_utf16().collect::<Vec<_>>(), n.clone()));
    names
}

fn file_of(path: &Path) -> Config { Config::at(&path.to_string_lossy(), PathBuf::new(), Vec::new(), false) }

/// The last part of a path
fn last(path: &str) -> &str { path.split('/').rfind(|p| !p.is_empty()).unwrap_or_default() }

/// All color schemes. A name ends at the first dot, so `My.Dark.colors` is only `My`.
fn schemes() -> Vec<Theme> {
    let folders: Vec<_> = data_folders().iter().map(|f| f.join("color-schemes")).collect();
    let mut files = Vec::new();
    for name in folders.iter().flat_map(|f| names_in(f, false, |p| p.to_string_lossy().to_lowercase().ends_with(".colors"))) {
        if !files.contains(&name) {
            files.push(name);
        }
    }
    let mut all: Vec<_> = files.iter().map(|file| {
        // If all of them are folders, there is still something in the list.
        let path = folders.iter().map(|f| f.join(file)).find(|p| p.is_file());
        let name = path.as_ref().map_or("", |_| file.split('.').next().unwrap_or_default());
        Theme { title: path.and_then(|p| file_of(&p).local("General", "Name")).unwrap_or_else(|| name.into()), name: name.into() }
    }).collect();
    all.sort_by_cached_key(|t| order::key(&t.title));
    all
}

pub fn colors(given: &Given) -> Result<End, End> {
    let mut settings = Config::open("kdeglobals");
    let now = settings.local("General", "ColorScheme").unwrap_or_else(|| "BreezeLight".into());
    if given.has("accent-color") {
        let text = given.value("accent-color").unwrap_or_default();
        let Some(accent) = color(text) else { return Err(says(&format!("Invalid accent color {text}"), 255)) };
        fade();
        let news = colors::apply_if_there(colors::find(&now).as_deref(), &mut settings, Some(accent));
        let complaint = save(given, settings, news, Some(PALETTE)).err().unwrap_or_default();
        return Ok(End { complaint, ..says(&format!("Successfully applied the accent color {text}"), 0) });
    }
    let Some(asked) = given.words.first() else {
        if !given.has("list-schemes") {
            return Err(given.help(0));
        }
        let mut text = String::from("You have the following color schemes on your system:");
        let (all, mut is_found) = (schemes(), false);
        for Theme { name, .. } in &all {
            let is_this = !is_found && *name == now;
            is_found |= is_this;
            text += &format!("\n * {name}{}", if is_this { " (current color scheme)" } else { "" });
        }
        return Ok(says(&text, 0));
    };
    let wanted = if asked.contains('/') { last(asked).strip_suffix(".colors") } else { Some(&**asked) };
    let Some(wanted) = wanted else { return Err(says(&format!("The file you attempted to set as your scheme, {asked}, could not be identified as a color scheme."), 255)) };
    if wanted == now {
        return Ok(says(&format!("The requested theme \"{wanted}\" is already set as the theme for the current Plasma session."), 0));
    } else if wanted.is_empty() {
        return Err(says("You have managed to pass an empty color scheme name, which isn't supported behavior.", 255));
    }
    let all = schemes();
    if all.iter().all(|t| t.name != wanted) {
        return Err(no_such(&format!("\"{wanted}\""), &all));
    }
    fade();
    let mut news = colors::apply_if_there(colors::find(wanted).as_deref(), &mut settings, None);
    news.extend(choose(&mut settings, "General", "ColorScheme", wanted, "BreezeLight"));
    let complaint = save(given, settings, news, Some(PALETTE)).err().unwrap_or_default();
    Ok(End { complaint, ..says(&format!("Successfully applied the color scheme {wanted} to your current Plasma session"), 0) })
}

/// As Qt reads it: a name from the web, or a number with one to four digits for each part
fn color(text: &str) -> Option<Color> {
    let Some(hex) = text.strip_prefix('#') else {
        let name = text.replace([' ', '\t'], "").to_lowercase();
        let number = NAMES.lines().find_map(|l| l.strip_prefix(&*name)?.strip_prefix(' '))?;
        return Some(Color::argb(u32::from_str_radix(number, 16).ok()?));
    };
    let digits: Vec<u16> = hex.chars().map(|c| Some(c.to_digit(16)? as u16)).collect::<Option<_>>()?;
    let part = |digits: &[u16]| match digits {
        [a] => a * 0x1111,
        [a, b] => (a << 4 | b) * 0x101,
        [a, b, c] => (a << 8 | b << 4 | c) << 4 | a,
        _ => digits.iter().fold(0, |all, d| all << 4 | d),
    };
    let size = match digits.len() {
        8 => 2,
        n @ (3 | 6 | 9 | 12) => n / 3,
        _ => return None,
    };
    let all: Vec<_> = digits.chunks(size).map(part).collect();
    match *all {
        [r, g, b] => Some(Color::deep([r, g, b, 0xffff])),
        [a, r, g, b] => Some(Color::deep([r, g, b, a])),
        _ => None,
    }
}

/// The compositor goes slowly from the old colors to the new ones. It has to know before the first program changes.
fn fade() { let _ = bus::ask("org.kde.KWin", "/org/kde/KWin/BlendChanges", "org.kde.KWin.BlendChanges", "start", &300i32); }

/// Returns what is new.
fn choose(settings: &mut Config, group: &str, key: &str, name: &str, built_in: &str) -> Vec<(String, String)> {
    let old = settings.changed().len();
    settings.set_unless(group, key, &name.to_owned(), built_in.into());
    if settings.changed().len() > old { vec![(group.into(), key.into())] } else { Vec::new() }
}

/// Writes the settings, and tells everybody who is there. `more` is for old programs, and for those that want to hear about
/// everything at once. Why nothing was written is for people: KDE's doesn't say it.
fn save(given: &Given, mut settings: Config, news: Vec<(String, String)>, more: Option<i32>) -> Result<(), String> {
    settings.save().map_err(|e| format!("{}: {e:#}\n", given.name()))?;
    let mut all = News::new();
    news.into_iter().for_each(|(group, key)| all.entry(group).or_default().push(key.into_bytes()));
    let _ = bus::changed(&settings.bus_path(), &all);
    let _ = more.map(|what| bus::tell("/KGlobalSettings", "org.kde.KGlobalSettings", "notifyChange", &(what, 0i32)));
    Ok(())
}

/// All folders with pictures for the pointer, as X11 looks for them
fn pointers(now: &str) -> Vec<Theme> {
    let home = env::var("HOME").unwrap_or_default();
    let folders = env::var("XCURSOR_PATH").unwrap_or_else(|_| "~/.icons:/usr/share/icons:/usr/share/pixmaps:/usr/X11R6/lib/X11/icons".into());
    let (mut all, mut usual) = (Vec::<Theme>::new(), None);
    let mut seen = Vec::new();
    for folder in folders.split(':').filter(|f| !f.is_empty()) {
        // The second time, the one that others stand for would look like a theme of its own.
        if seen.contains(&folder) {
            continue;
        }
        seen.push(folder);
        let folder = folder.strip_prefix("~/").map_or_else(|| folder.into(), |f| Path::new(&home).join(f));
        for name in names_in(&folder, false, Path::is_dir) {
            let path = folder.join(&name);
            let (is_known, has_index, has_pictures) = (all.iter().any(|t| t.name == name), path.join("index.theme").exists(), path.join("cursors").exists());
            if is_known || name == "default" && usual.is_none() && is_only_a_name(&path, &mut usual) || !(has_index && has_pictures || name == now || name == "default") {
                continue;
            }
            let about = file_of(&path.join("index.theme"));
            if !about.get("Icon Theme", "Hidden", false) {
                all.push(Theme { title: about.local("Icon Theme", "Name").unwrap_or_else(|| name.clone()), name });
            }
        }
    }
    all
}

/// Whether the folder "default" stands for another theme, which it says then.
fn is_only_a_name(folder: &Path, usual: &mut Option<String>) -> bool {
    if folder.is_symlink() {
        *usual = fs::read_link(folder).ok().map(|to| folder.with_file_name(to)).filter(|to| to.is_dir()).and_then(|to| Some(to.file_name()?.to_string_lossy().into_owned()));
        return true;
    }
    let has_pictures = !names_in(&folder.join("cursors"), false, Path::is_file).is_empty();
    *usual = if has_pictures { Some("default".into()) } else { file_of(&folder.join("index.theme")).local("Icon Theme", "Inherits").filter(|i| !i.is_empty()).and_then(|i| Some(i.split(',').next()?.to_owned())) };
    !has_pictures
}

pub fn pointer(given: &Given) -> Result<End, End> {
    let mut settings = Config::open("kcminputrc");
    let now = settings.local("Mouse", "cursorTheme").unwrap_or_else(|| "default".into());
    let all = pointers(&now);
    let Some(asked) = given.words.first() else {
        if !given.has("list-themes") {
            return Err(given.help(0));
        }
        let mut text = String::from("You have the following mouse pointer themes on your system:");
        for Theme { title, name } in &all {
            text += &format!("\n * {title} [{name}]{}", if *name == now { " (Current theme for this Plasma session)" } else { "" });
        }
        return Ok(says(&text, 0));
    };
    // The window for new themes says "all in this folder" with a star.
    let wanted = if asked.contains('/') { asked.split('/').rfind(|p| !["", "*"].contains(p)).unwrap_or_default() } else { asked };
    if wanted == now {
        return Ok(says(&format!("The requested theme “{wanted}” is already set as the theme for the current Plasma session."), 0));
    }
    let Some(theme) = all.iter().find(|t| t.name == wanted) else { return Err(no_such(&format!("“{wanted}”"), &all)) };
    let news = choose(&mut settings, "Mouse", "cursorTheme", &theme.name, "default");
    save(given, settings, news, Some(POINTER)).map_err(|complaint| End { complaint, ..says("You have to restart the Plasma session for your newly applied mouse pointer theme to display correctly.", 255) })?;
    // It goes on without us.
    let _ = Command::new(FOR_X11).stdin(Stdio::null()).spawn();
    Ok(says(&format!("Successfully applied the mouse pointer theme {} to your current Plasma session", theme.title), 0))
}

/// All styles for the desktop
fn styles() -> Vec<Theme> {
    let mut all = Vec::<Theme>::new();
    for folder in data_folders().iter().map(|f| f.join("plasma/desktoptheme")) {
        for name in names_in(&folder, true, Path::is_dir) {
            let (new, old) = (folder.join(&name).join("metadata.json"), folder.join(&name).join("metadata.desktop"));
            let title = if new.exists() {
                title(&fs::read(new).unwrap_or_default())
            } else if old.exists() {
                let about = file_of(&old);
                if about.get("Desktop Entry", "NoDisplay", false) {
                    continue;
                }
                about.local("Desktop Entry", "Name").filter(|n| !n.is_empty()).unwrap_or_else(|| name.clone())
            } else {
                continue;
            };
            if all.iter().all(|t| t.name != name) {
                all.push(Theme { title, name });
            }
        }
    }
    all.sort_by_cached_key(|t| order::key(&t.title));
    all
}

/// The name in the user's language
fn title(about: &[u8]) -> String {
    let about: Value = serde_json::from_slice(about).unwrap_or_default();
    let place = own_place();
    let find = |key: String| about.get("KPlugin")?.get(key).map(|n| n.as_str().unwrap_or_default().to_owned());
    [place, place.split('_').next().unwrap_or_default()].into_iter().find_map(|l| find(format!("Name[{l}]"))).or_else(|| find("Name".into())).unwrap_or_default()
}

pub fn style(given: &Given) -> Result<End, End> {
    let mut settings = Config::open("plasmarc");
    let now = settings.local("Theme", "name").unwrap_or_else(|| "default".into());
    let Some(asked) = given.words.first() else {
        if !given.has("list-themes") {
            return Err(given.help(0));
        }
        let mut text = String::from("You have the following Plasma themes on your system:");
        for Theme { name, .. } in styles() {
            text += &format!("\n * {name}{}", if name == now { " (current theme for this Plasma session)" } else { "" });
        }
        return Ok(says(&text, 0));
    };
    let wanted = if asked.contains('/') { last(asked) } else { asked };
    if wanted == now {
        return Ok(says(&format!("The requested theme \"{wanted}\" is already set as the theme for the current Plasma session."), 0));
    }
    let all = styles();
    if all.iter().all(|t| t.name != wanted) {
        return Err(no_such(&format!("\"{wanted}\""), &all));
    }
    let news = choose(&mut settings, "Theme", "name", wanted, "default");
    let complaint = save(given, settings, news, None).err().unwrap_or_default();
    Ok(End { complaint, ..says(&format!("The current Plasma session's theme has been set to {wanted}"), 0) })
}

pub fn wallpaper(given: &Given) -> Result<End, End> {
    let Some(file) = given.words.first() else { return Err(given.help(0)) };
    // It ends up in a small program for the desktop.
    if file.contains('\'') {
        return Err(says(&format!("There is a stray single quote in the filename of this wallpaper (') - please contact the author of the wallpaper to fix this, or rename the file yourself: {file}"), 1));
    }
    let path = Path::new(file);
    let is_package = !path.is_file() && ["metadata.desktop", "metadata.json"].iter().any(|m| path.join(m).exists());
    if !path.is_file() && !is_package {
        return Err(says(&format!("The file passed to be set as wallpaper does not exist, or we cannot identify it as a wallpaper: {file}"), 1));
    }
    let mode = match given.value("fill-mode") {
        None => String::new(),
        Some(name) => {
            let number = match name {
                "stretch" => 0,
                "preserveAspectFit" => 1,
                "preserveAspectCrop" => 2,
                "pad" => 6,
                _ => return Err(says(&format!("Invalid fill mode specified: {name}"), 1)),
            };
            format!("d.writeConfig('FillMode', {number});")
        }
    };
    let script = format!("for (var key in desktops()) {{var d = desktops()[key];d.wallpaperPlugin = 'org.kde.image';d.currentConfigGroup = ['Wallpaper', 'org.kde.image', 'General'];d.writeConfig('Image', 'file://{file}');{mode}}}");
    match bus::ask("org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell", "evaluateScript", &script) {
        Err(e) => Err(says(&format!("An error occurred while attempting to set the Plasma wallpaper:\n{}", e.text), 1)),
        Ok(()) if is_package => Ok(says(&format!("Successfully set the wallpaper for all desktops to the KPackage based {file}"), 0)),
        Ok(()) => Ok(says(&format!("Successfully set the wallpaper for all desktops to the image {file}"), 0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents() {
        for (text, expected) in [
            ("Dark Green", [0, 0x6464, 0, 0xffff]),
            ("transparent", [0; 4]),
            ("#f00", [0xffff, 0, 0, 0xffff]),
            ("#123456", [0x1212, 0x3434, 0x5656, 0xffff]),
            ("#80123456", [0x1212, 0x3434, 0x5656, 0x8080]),
            ("#123456789", [0x1231, 0x4564, 0x7897, 0xffff]),
            ("#1234567890ab", [0x1234, 0x5678, 0x90ab, 0xffff]),
        ] {
            assert_eq!(color(text), Some(Color::deep(expected)), "{text}");
        }
        assert!(["", "#", "#12", "#ggg", "#ä12", "1,2,3", "nothing", "red 1", "dark"].iter().all(|t| color(t).is_none()));
    }

    #[test]
    fn paths() { assert_eq!(["/a/b.colors", "a//", "/", "x"].map(last), ["b.colors", "a", "", "x"]); }

    #[test]
    fn names() {
        assert_eq!(title(br#"{"KPlugin": {"Name": "Sea", "Name[xx]": "no"}}"#), "Sea");
        assert_eq!([&b"{"[..], b"[]", br#"{"KPlugin": {"Name": 1}}"#].map(title), ["", "", ""]);
    }
}
