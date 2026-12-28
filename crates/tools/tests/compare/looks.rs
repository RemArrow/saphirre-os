// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `plasma-apply-lookandfeel` with made-up global themes. Different on purpose, and not counted here:
//! - A folder that doesn't say who it is, and an empty name, change nothing. KDE's changes to Breeze then, and writes down a
//!   theme that nobody finds at the next login.
//! - A theme that is hidden from lists looks like itself. KDE's calls it by its name and takes everything from Breeze.
//! - The list has an order. KDE's has the one of the disk, and a theme without a name of its own is "metadata" there.
//! - If somebody's own copy of Breeze is broken, KDE's crashes with every other theme, too.
//! - A name counts as one also if there is a folder with this name where somebody stands, and a path can lead over links.
//! - An accent color that is none doesn't count. KDE's makes the colors "invalid" then, and buttons dark.
//! - A lock on a group is also one on the groups inside, and nothing is written into it. KDE's still writes some of it, where
//!   it doesn't count.
//! - People see on the other output why something was not written, and not that it worked, and a group that the system locks isn't
//!   locked in their file.
//! - If the name of the theme can't be written or is locked, nothing changes. KDE's changes everything else, and the next login
//!   brings the old theme back, but not what the user had.
//! - What the user had only goes away if the theme's could be written. The file that says whose settings those are comes last, so
//!   that the next login tries again.
//! - What is locked in the user's own files stays. KDE's takes it away.
//! - A package of another kind isn't a theme, and the layout only comes from a theme that is installed.
//! - Nobody else can read whose settings these are, as with the settings.
use super::themes::{PLACE, put, scheme};
use super::*;
use std::collections::BTreeSet;

const PACKAGES: &str = "plasma/look-and-feel";
const BREEZE: &str = "org.kde.breeze.desktop";
const NAMES: [&str; 7] = ["one", "org.test.two", "org.test.three.desktop", "Grün 🐾", "a b", ".hid", "One"];
const SCHEMES: [&str; 14] = ["Alpha", "alpha", "My Alpha", "foo's-bar", "Foos,bar", "BreezeDark", "breeze-dark", "Dark", "", "---", "ü", "aüb", "nothing", "a_b.c"];
const FILES: [&str; 14] = ["Alpha.colors", "MyAlpha.colors", "12-MyAlpha.colors", "FoosBar.colors", "aFoosBar.colors", "Alpha.COLORS", ".Alpha.colors", "AB.colors", "A_bC.colors", "x.txt", "Dark.colors", "0Dark.colors", "Ü.colors", ".colors"];
const FONT: &str = "Noto Sans,10,-1,5,50,0,0,0,0,0";

/// What a theme can say, with values that make sense and some that don't
const SAYS: [(&str, &str, &str, &[&str]); 24] = [
    ("kdeglobals", "KDE", "widgetStyle", &["Breeze", "breeze", "BREEZE", "Fusion", "windows", "Union", "union", "Oxygen", "", "kvantum-dark"]),
    ("kdeglobals", "General", "ColorScheme", &SCHEMES),
    ("kdeglobals", "Icons", "Theme", &["breeze", "breeze-dark", "", "Papirus ü"]),
    ("kdeglobals", "General", "font", &[FONT, "", "x"]),
    ("kdeglobals", "General", "fixed", &["Hack,10,-1,5,50,0,0,0,0,0", ""]),
    ("kdeglobals", "General", "smallestReadableFont", &[FONT, ""]),
    ("kdeglobals", "General", "toolBarFont", &[FONT]),
    ("kdeglobals", "General", "menuFont", &[FONT, "a\\tb"]),
    ("kdeglobals", "WM", "activeFont", &[FONT, ""]),
    ("plasmarc", "Theme", "name", &["default", "breeze-dark", "", " x "]),
    ("Wallpaper", "", "Image", &["Next", ""]),
    ("kcminputrc", "Mouse", "cursorTheme", &["breeze_cursors", "Breeze_Light", "", "$HOME/x"]),
    ("kcminputrc", "Mouse", "cursorSize", &["32"]),
    ("kwinrc", "WindowSwitcher", "LayoutName", &["thumbnail_grid", "", "x=y"]),
    ("kwinrc", "DesktopSwitcher", "LayoutName", &["org.kde.breeze.desktop"]),
    ("kwinrc", "Windows", "Placement", &["Centered", "Smart", ""]),
    ("kwinrc", "org.kde.kdecoration2", "library", &["org.kde.breeze", "org.kde.kwin.aurorae.v2", ""]),
    ("kwinrc", "org.kde.kdecoration2", "theme", &["Breeze", "__aurorae__svg__x", ""]),
    ("kwinrc", "org.kde.kdecoration2", "NoPlugin", &["true", "false", "No", "0", "", "maybe"]),
    ("kwinrc", "org.kde.kdecoration2", "BorderSize", &["None", "Tiny", "", "Huge"]),
    ("kwinrc", "org.kde.kdecoration2", "ButtonsOnLeft", &["X"]),
    ("ksplashrc", "KSplash", "Theme", &["org.kde.breeze.desktop", "None", "", "ä"]),
    ("ksplashrc", "KSplash", "Engine", &["none"]),
    ("kdeglobals", "General", "AccentColor", &["1,2,3"]),
];
const LAYOUT: [(&str, &str, &str, &[&str]); 4] = [
    ("kwinrc", "org.kde.kdecoration2", "ButtonsOnLeft", &["XIA", "", "M"]),
    ("kwinrc", "org.kde.kdecoration2", "ButtonsOnRight", &["", "HIAX"]),
    ("kwinrc", "Windows", "BorderlessMaximizedWindows", &["true", "false", "", "x"]),
    ("kdeglobals", "KDE", "widgetStyle", &["Fusion"]),
];
/// What can already be there, in the user's files, those of the last theme and the system's
const SETTINGS: [(&str, &str, &str, &[&str]); 27] = [
    ("kdeglobals", "KDE", "widgetStyle", &["Breeze", "Fusion"]),
    ("kdeglobals", "KDE", "LookAndFeelPackage", &["one", "org.kde.breeze.desktop", "a b"]),
    ("kdeglobals", "KDE", "AutomaticLookAndFeel", &["true", "false", "on"]),
    ("kdeglobals", "KDE", "contrast", &["4", "7"]),
    ("kdeglobals", "General", "ColorScheme", &["Alpha", "BreezeLight"]),
    ("kdeglobals", "General", "ColorSchemeHash", &["1"]),
    ("kdeglobals", "General", "AccentColor", &["9,200,30", "0,0,0,0", "#12f"]),
    ("kdeglobals", "General", "font", &["x"]),
    ("kdeglobals", "General", "fixed", &["x"]),
    ("kdeglobals", "General", "menuFont", &["x"]),
    ("kdeglobals", "Icons", "Theme", &["breeze", "x"]),
    ("kdeglobals", "WM", "activeFont", &["x"]),
    ("kdeglobals", "WM", "activeBlend", &["1,1,1"]),
    ("kdeglobals", "Colors:Header", "BackgroundNormal", &["1,2,3"]),
    ("kdeglobals", "Colors:Header][Inactive", "BackgroundNormal", &["1,2,3", "4,5,6"]),
    ("plasmarc", "Theme", "name", &["default", "x"]),
    ("kcminputrc", "Mouse", "cursorTheme", &["breeze_cursors", "x"]),
    ("kcminputrc", "Mouse", "cursorSize", &["24"]),
    ("kwinrc", "TabBox", "LayoutName", &["x"]),
    ("kwinrc", "Windows", "Placement", &["Smart", "Centered"]),
    ("kwinrc", "Windows", "BorderlessMaximizedWindows", &["true"]),
    ("kwinrc", "org.kde.kdecoration2", "library", &["org.kde.breeze", "x"]),
    ("kwinrc", "org.kde.kdecoration2", "theme", &["Breeze", "x"]),
    ("kwinrc", "org.kde.kdecoration2", "ButtonsOnLeft", &["M"]),
    ("kwinrc", "org.kde.kdecoration2", "BorderSize", &["Tiny"]),
    ("ksplashrc", "KSplash", "Theme", &["None"]),
    ("ksplashrc", "KSplash", "Engine", &["none"]),
];

/// Some of these settings, one of them maybe in an odd way
fn some(r: &mut Random, all: &[(&str, &str, &str, &[&str])], is_theme: bool, chance: u64, locks: bool) -> BTreeMap<String, String> {
    let mut files = BTreeMap::<String, String>::new();
    for (file, group, key, values) in all {
        if r.below(10) >= chance {
            continue;
        }
        let option = match r.below(30) {
            0 => "[$e]",
            1 => "[de]",
            2 if locks => "[$i]",
            3 => "[$d]",
            _ => "",
        };
        let group = if is_theme && !group.is_empty() { format!("{file}][{group}") } else if is_theme { (*file).into() } else { (*group).into() };
        let lock = if locks && r.below(40) == 0 { "[$i]" } else { "" };
        let text = files.entry(if is_theme { String::new() } else { (*file).into() }).or_default();
        *text += &format!("[{group}]{lock}\n{key}{option}{}\n{}\n", if option == "[$d]" { String::new() } else { format!("={}", r.one(values)) }, r.one(&["", "", "", "# note\n", "no sign\n", "Other[$x]=1\n"]));
    }
    files
}

fn package(r: &mut Random, case: &mut Case, place: &str, name: &str) {
    let folder = format!("{place}/{PACKAGES}/{name}");
    let id = format!("\"Id\": \"{name}\"");
    let kind = "\"KPackageStructure\": \"Plasma/LookAndFeel\"";
    let titles = ["\"Name\": \"Alpha\"", "\"Name\": \"\"", "\"Name\": \"Ünder\", \"Name[de]\": \"Über\"", "\"X\": 1"];
    let about = match r.below(24) {
        0 => String::new(),
        1 => "{".into(),
        2 => format!("{{{kind}, \"KPlugin\": {{\"Name\": \"x\"}}}}"),
        3 => format!("{{{kind}, \"KPlugin\": {{\"Id\": \"other\"}}}}"),
        4 => format!("{{\"KPlugin\": {{{id}}}}}"),
        5 => format!("{{\"KPackageStructure\": \"Plasma/Applet\", \"KPlugin\": {{{id}}}}}"),
        6 => format!("{{{kind}, \"KPlugin\": {{{id}, \"Hidden\": true}}}}"),
        _ => format!("{{{kind}, \"KPlugin\": {{{id}, {}}}}}", r.one(&titles)),
    };
    if r.below(30) != 0 {
        put(case, format!("{folder}/metadata.json"), about);
    }
    case.files.push((format!("{folder}/contents"), What::Folder, 0o755));
    if r.below(8) != 0 {
        let chance = r.one(&[1, 3, 6, 10]);
        let text = some(r, &SAYS, true, chance, false).remove("").unwrap_or_default();
        match r.below(30) {
            0 => case.files.push((format!("{folder}/contents/defaults"), What::Folder, 0o755)),
            1 => case.files.push((format!("{folder}/contents/defaults"), What::Link("/etc/xdg/kdeglobals".into()), 0)),
            2 => {
                put(case, format!("{folder}/contents/real"), text);
                case.files.push((format!("{folder}/contents/defaults"), What::Link("real".into()), 0));
            }
            _ => put(case, format!("{folder}/contents/defaults"), text),
        }
    }
    if r.below(2) == 0 {
        let text = some(r, &LAYOUT, true, 5, false).remove("").unwrap_or_default();
        put(case, format!("{folder}/contents/layouts/defaults"), text);
    }
    if r.below(3) == 0 {
        let text = if r.below(12) == 0 { String::new() } else { scheme(r) };
        put(case, format!("{folder}/contents/colors"), text);
    }
    if r.below(3) == 0 {
        put(case, format!("{folder}/contents/splash/Splash.qml"), String::new());
    }
    if r.below(20) == 0 {
        put(case, format!("{folder}/contents/deep/er/metadata.json"), format!("{{{kind}, \"KPlugin\": {{\"Id\": \"deeper\"}}}}"));
    }
}

fn make(r: &mut Random, folder: &str) -> (&'static str, Case) {
    let mut case = Case { is_somebody: r.below(6) == 0, has_desktop: r.below(4) != 0, ..Case::default() };
    for place in [PLACE, "more/share"] {
        for name in NAMES.iter().filter(|_| r.below(4) == 0).collect::<Vec<_>>() {
            package(r, &mut case, place, name);
        }
        for name in FILES.iter().filter(|_| r.below(3) == 0).collect::<Vec<_>>() {
            let text = scheme(r);
            put(&mut case, format!("{place}/color-schemes/{name}"), text);
        }
    }
    if r.below(30) == 0 {
        package(r, &mut case, PLACE, BREEZE);
    }
    for (place, chance) in [("config", 4), ("config/kdedefaults", 5), ("system", 2), ("more", 1)] {
        for (file, text) in some(r, &SETTINGS, false, chance, place != "config/kdedefaults") {
            let mode = if place == "config" { r.one(&[0o600, 0o600, 0o600, 0o600, 0o644, 0o444]) } else { 0o644 };
            case.files.push((format!("{place}/{file}"), What::File(text.into()), mode));
        }
    }
    if case.is_somebody && r.below(6) == 0 {
        case.files.push((r.one(&["config", "config/kdedefaults"]).into(), What::Folder, 0o555));
    }
    case.variables = vec![("XDG_DATA_DIRS".into(), format!("{folder}/more/share:/usr/share").into())];
    if r.below(3) != 0 {
        // As in a real session
        case.variables.push(("XDG_CONFIG_DIRS".into(), format!("{folder}/config/kdedefaults:{folder}/system:{folder}/more").into()));
    }
    if r.below(4) == 0 {
        case.variables.push(("LANG".into(), "de_DE.UTF-8".into()));
    }
    let known: Vec<String> = case.files.iter().filter_map(|(name, ..)| Some(name.strip_suffix("/contents")?.rsplit_once('/')?.1.to_owned())).collect();
    let name = match r.below(12) {
        0 => r.one(&["nothing", "", "/", "..", "deeper", "org.kde.breezedark.desktop", BREEZE]).to_owned(),
        1 | 2 => format!("{folder}/{}", r.one(&["home", "home/.local/share/plasma/look-and-feel/one", "more/share/plasma/look-and-feel/a b", "home/.local/share/plasma/look-and-feel/org.test.two", "home/nothing"])),
        _ if known.is_empty() => "org.kde.breezetwilight.desktop".into(),
        _ => r.one(&known),
    };
    let mut all = Vec::new();
    if r.below(25) != 0 {
        all.push(match r.below(3) {
            0 => words(&["--apply", &name]),
            1 => words(&["-a", &name]),
            _ => words(&[&format!("--apply={name}")]),
        });
    }
    for (word, chance) in [("--resetLayout", 3), ("--keep-auto", 4), ("-k", 8), ("--list", 12), ("-l", 30)] {
        if r.below(chance) == 0 {
            all.push(words(&[word]));
        }
    }
    if r.below(30) == 0 {
        all.push(words(r.one(&[&["-h"] as &[&str], &["--help-all"], &["-v"], &["--author"], &["--license"], &["--desktopfile", "x"], &["--desktopfile"], &["--foo"], &["-platform", "offscreen"], &["more"], &["--list=1"]])));
    }
    for at in (1..all.len()).rev() {
        all.swap(at, r.below(at as u64 + 1) as usize);
    }
    case.arguments = all.concat();
    ("plasma-apply-lookandfeel", case)
}

/// What the theme that somebody wants says about itself, by its name or by its path
fn about(case: &Case) -> String {
    let all: Vec<_> = case.arguments.iter().map(|a| a.to_string_lossy()).collect();
    let after = |(at, word): (usize, &std::borrow::Cow<str>)| word.strip_prefix("--apply=").map(str::to_owned).or_else(|| ["-a", "--apply"].contains(&&**word).then(|| all.get(at + 1).map(ToString::to_string)).flatten());
    let Some(name) = all.iter().enumerate().find_map(after).filter(|n| !n.is_empty()) else { return String::new() };
    let places = [PLACE, "more/share"].map(|p| format!("{p}/{PACKAGES}/{name}/"));
    let place = places.iter().find(|p| case.files.iter().any(|(f, ..)| f.starts_with(&**p))).cloned();
    let place = place.unwrap_or_else(|| name.splitn(4, '/').nth(3).unwrap_or_default().to_owned() + "/");
    case.files.iter().find_map(|(f, what, _)| if let What::File(text) = what && *f == format!("{place}metadata.json") { Some(String::from_utf8_lossy(text).into_owned()) } else { None }).unwrap_or_default()
}

/// What the user has in a group that is locked doesn't count, and in those inside.
fn forget_locked(case: &Case, seen: &mut [Seen; 2]) {
    let texts = case.files.iter().filter_map(|(_, what, _)| if let What::File(text) = what { Some(String::from_utf8_lossy(text)) } else { None });
    let locked: Vec<_> = texts.flat_map(|t| t.lines().filter_map(|l| Some(l.strip_prefix('[')?.strip_suffix("][$i]")?.to_owned())).collect::<Vec<_>>()).collect();
    if locked.is_empty() {
        return;
    }
    let is_locked = |group: &str| locked.iter().any(|l| group.strip_prefix(&**l).is_some_and(|rest| rest.is_empty() || rest.starts_with(']')));
    for seen in seen {
        for (_, (_, bytes)) in seen.files.iter_mut().filter(|(name, _)| name.starts_with("config/")) {
            let text = "\n".to_owned() + &String::from_utf8_lossy(bytes);
            let groups = text.split("\n[").map(str::trim).filter(|g| !g.lines().next().is_some_and(|l| is_locked(l.trim_end_matches(']'))));
            *bytes = groups.collect::<Vec<_>>().join("\n[").into_bytes();
        }
        seen.said.retain_mut(|line| {
            let Some((start, groups)) = line.split_once("ConfigChanged ") else { return true };
            let kept: Vec<_> = groups.trim_end_matches(']').split("], ").filter(|g| !g.split('"').nth(1).is_some_and(|name| is_locked(&name.replace("\\u{1d}", "][")))).collect();
            let is_news = !kept.is_empty();
            *line = format!("{start}ConfigChanged {}", kept.join("], "));
            is_news
        });
    }
}

/// What can be changed in a settings file: groups, keys and values
fn free_ones(case: &Case, name: &str, text: &[u8]) -> BTreeSet<(String, String)> {
    let lines = |text: &[u8]| {
        let (mut group, mut all) = (String::new(), Vec::new());
        for line in String::from_utf8_lossy(text).lines() {
            if line.starts_with('[') {
                group = line.replace("[$i]", "");
            }
            all.push((group.clone(), line.trim().to_owned()));
        }
        all
    };
    let old = lines(before(case, name).map_or(b"", |b| b));
    let is_locked = |group: &str, key: &str| old.iter().any(|(g, line)| g == group && (line.starts_with('[') && line.ends_with("[$i]") || line.split_once("[$i]=").is_some_and(|(k, _)| k == key)));
    let keys = lines(text).into_iter().filter(|(_, line)| !line.starts_with(['[', '#'])).filter_map(|(group, line)| Some((group, line.split_once('=').map(|(key, value)| (key.split("[$").next().unwrap_or(key).to_owned(), value.to_owned()))?)));
    keys.filter(|(group, (key, _))| !is_locked(group, key)).map(|(group, (key, value))| (group, format!("{key}={value}"))).collect()
}

/// If ours finds nothing in a file that it may change, it leaves the file alone. KDE's writes it again.
fn forget_untouched(case: &Case, [theirs, mine]: &mut [Seen; 2]) {
    for (name, (_, bytes)) in mine.files.iter().filter(|(name, (_, bytes))| name.starts_with("config/") && before(case, name) == Some(bytes) && bytes.windows(4).any(|w| w == b"[$i]")) {
        if theirs.files.get(name).is_some_and(|(_, other)| free_ones(case, name, other) == free_ones(case, name, bytes)) {
            theirs.files.insert(name.clone(), mine.files[name].clone());
        }
    }
}

/// Keys that the user has locked stay with ours, and nobody hears about them.
fn forget_kept(case: &Case, seen: &mut [Seen; 2]) {
    for (name, what, _) in &case.files {
        let (Some(file), What::File(text)) = (name.strip_prefix("config/"), what) else { continue };
        let text = String::from_utf8_lossy(text);
        let mut group = "";
        for line in text.lines() {
            if line.starts_with('[') {
                group = line.trim_end_matches("[$i]");
            }
            let Some((key, _)) = line.split_once("[$i]=") else { continue };
            for seen in &mut *seen {
                if let Some((_, bytes)) = seen.files.get_mut(name) {
                    let (now, mut is_here) = (String::from_utf8_lossy(bytes).into_owned(), false);
                    let is_other = |line: &&str| {
                        if line.starts_with('[') {
                            is_here = *line == group;
                        }
                        !is_here || !line.starts_with(&format!("{key}[$i]="))
                    };
                    // A group with nothing else in it goes, too.
                    *bytes = without_empty(&now.lines().filter(is_other).collect::<Vec<_>>().join("\n")).into_bytes();
                }
                let place = format!("{:?} [", group.trim_matches(['[', ']']).replace("][", "\u{1d}"));
                seen.said.retain_mut(|line| {
                    if !line.contains(&format!(" /{file} ")) || !line.contains("ConfigChanged") {
                        return true;
                    }
                    let Some(at) = line.find(&place).map(|at| at + place.len()) else { return true };
                    let end = line[at..].find(']').map_or(line.len(), |end| at + end);
                    let keys: Vec<_> = line[at..end].split(", ").filter(|k| *k != format!("{key:?}")).map(str::to_owned).collect();
                    if !keys.is_empty() {
                        line.replace_range(at..end, &keys.join(", "));
                        return true;
                    }
                    let start = at - place.len();
                    line.replace_range(start..(end + 1).min(line.len()), "");
                    *line = line.replace("ConfigChanged , ", "ConfigChanged ").replace(", , ", ", ").trim_end_matches(", ").to_owned();
                    !line.ends_with("ConfigChanged ")
                });
            }
        }
    }
}

fn settle(case: &Case, seen: &mut [Seen; 2]) {
    let is_refused = ["the theme may not be changed", "/config/kdeglobals may not be changed", "/config/kdeglobals: ", "/config/kdedefaults: ", "its layout can't be used"].iter().any(|w| seen[1].complaints.iter().any(|c| c.contains(w)));
    // Without the theme's own values, the user's have to be there still. The name of the theme and the colors are in the first one.
    let kept: Vec<_> = ["kwinrc", "plasmarc", "kcminputrc", "ksplashrc", "kdeglobals"].into_iter().filter(|name| {
        let place = format!("config/{name}");
        seen[1].complaints.iter().any(|c| c.contains(&format!("/kdedefaults/{name}"))) && (*name == "kdeglobals" || before(case, &place) == seen[1].files.get(&place).map(|(_, bytes)| bytes))
    }).collect();
    if seen[1].code == Some(1) && is_refused && is_as_before(case, &seen[1]) {
        seen[1].complaints.clear();
        seen[0] = seen[1].clone();
    }
    forget_untouched(case, seen);
    themes::settle_words(case, seen);
    forget_locks(case, seen);
    forget_locked(case, seen);
    forget_kept(case, seen);
    let has = |words: &[&str]| case.arguments.iter().any(|a| words.iter().any(|w| a == w));
    let [theirs, mine] = seen;
    let changed_nothing = mine.said.is_empty() && mine.code == Some(1) && mine.out.starts_with(b"Unable to find");
    for seen in [&mut *theirs, &mut *mine] {
        seen.files.retain(|name, _| !name.starts_with("home/.cache") && !name.ends_with(".lock"));
        seen.complaints.retain(|c| ["xrdb", "xcb_connect", "QFSFileEngine", "does not match requested format", "QIODevice::write"].iter().all(|n| !c.contains(n)));
        if let Some(name) = seen.out.strip_prefix(b"Unable to find the theme named ").map(|n| n.trim_ascii_end()) {
            seen.out = String::from_utf8_lossy(name).trim_end_matches('/').into();
        }
        if has(&["-l", "--list"]) {
            let mut all: Vec<_> = seen.out.split(|b| *b == b'\n').filter(|l| *l != b"metadata").map(<[u8]>::to_vec).collect();
            all.sort();
            seen.out = all.join(&b'\n');
        }
    }
    for seen in [&mut *theirs, &mut *mine] {
        seen.files.entry("config/kdedefaults/package".into()).and_modify(|(mode, _)| *mode = 0);
    }
    // It could write everything else.
    let complaint = mine.complaints.iter().find(|c| c.starts_with("plasma-apply-lookandfeel: ") && ["may not", "can't", "denied"].iter().any(|w| c.contains(w)));
    if complaint.is_some() && mine.code == Some(1) {
        mine.complaints.clear();
        (mine.code, mine.out) = (theirs.code, theirs.out.clone());
        for name in kept {
            for name in [format!("config/{name}"), "config/kdedefaults/package".into()] {
                match mine.files.get(&name) {
                    Some(file) => _ = theirs.files.insert(name, file.clone()),
                    None => _ = theirs.files.remove(&name),
                }
            }
            [&mut *theirs, &mut *mine].into_iter().for_each(|s| s.said.retain(|line| !line.contains(&format!(" /{name} "))));
        }
    }
    let about = about(case);
    let has_id = about.contains("\"Id\"");
    let own_breeze = format!("{PLACE}/{PACKAGES}/{BREEZE}/");
    let is_breeze_broken = case.files.iter().any(|(f, ..)| f.starts_with(&own_breeze))
        && !case.files.iter().any(|(f, w, _)| *f == format!("{own_breeze}metadata.json") && matches!(w, What::File(t) if String::from_utf8_lossy(t).contains(&format!("\"Id\": \"{BREEZE}\""))));
    if theirs.code == Some(0) && changed_nothing && (!has_id || about.contains("Plasma/Applet")) || theirs.code.is_none() && is_breeze_broken || about.contains("\"Hidden\": true") {
        *theirs = mine.clone();
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn looks() -> Result<()> { compare(300, make, settle) }

#[test]
#[ignore = "needs KDE's program"]
fn looks_cost() -> Result<()> {
    for arguments in [&["--list"] as &[&str], &["--apply", "org.saphirre.rice-emerald"], &["--resetLayout", "--apply", "org.kde.breezedark.desktop"]] {
        println!("{arguments:?}");
        cost("plasma-apply-lookandfeel", &Case { arguments: words(arguments), has_desktop: true, ..Case::default() })?;
    }
    Ok(())
}
