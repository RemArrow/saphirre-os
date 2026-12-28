// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `plasma-apply-colorscheme`, `plasma-apply-cursortheme`, `plasma-apply-desktoptheme` and `plasma-apply-wallpaperimage`.
//! Different on purpose, and not counted here:
//! - The help and the complaints about options are in English like everything else that these tools say. In KDE's, Qt
//!   translates its own part.
//! - A path without a name in it, like `/`, crashes KDE's.
//! - With more than 16 themes, those with the same title have no certain order in KDE's.
//! - With an accent color, KDE's tells old programs about the new colors before it writes them.
//! - People see on the other output why nothing was written, and not that it worked, and a group that the system locks isn't
//!   locked in their file. If the name of the theme is locked, nothing changes. KDE's still changes the colors then.
//! - A scheme without a file changes nothing. KDE's takes all colors away, also when it only gets an accent color.
use super::*;

pub const PLACE: &str = "home/.local/share";
const NAMES: [&str; 12] = ["Alpha", "beta", "Beta", "My.Dark", "Ünder", "a b", "a-b", "Zeta10", "Zeta9", "éclair", ".hidden", "x\"y"];
const TITLES: [&str; 14] = ["Alpha", "beta", "BETA", "Über", "uber", "a b", "a_b", "Zeta", "10", "9", "é", "ea", "", "Straße"];
const COLORS: [&str; 12] = [
    "BackgroundNormal", "BackgroundAlternate", "ForegroundNormal", "ForegroundInactive", "ForegroundActive", "ForegroundLink", "ForegroundVisited", "ForegroundNegative", "ForegroundNeutral",
    "ForegroundPositive", "DecorationFocus", "DecorationHover",
];

fn color(r: &mut Random) -> String { [0; 3].map(|_| r.below(256).to_string()).join(",") }

/// What people see of a theme
fn title(r: &mut Random) -> String {
    let mut text = String::new();
    for language in ["", "[de]", "[de_AT]", "[fr]"] {
        if r.below(3) != 0 {
            text += &format!("Name{language}={}\n", r.one(&TITLES));
        }
    }
    text
}

pub fn scheme(r: &mut Random) -> String {
    let mut text = format!("[General]\n{}", title(r));
    if r.below(3) == 0 {
        text += &format!("{}={}\n", r.one(&["TitlebarIsAccentColored", "accentActiveTitlebar"]), r.below(4) > 0);
    }
    if r.below(3) == 0 {
        text += &format!("TintFactor={}\n", r.one(&["0", "0.15", "0.5", "1", "0.73"]));
    }
    let sets = ["View", "Window", "Button", "Selection", "Tooltip", "Complementary", "Header"].map(|s| format!("Colors:{s}"));
    let inactive = sets.iter().filter(|_| r.below(2) == 0).map(|s| format!("{s}][Inactive")).collect::<Vec<_>>();
    for set in sets.iter().chain(&inactive) {
        if r.below(10) == 0 {
            continue;
        }
        text += &format!("\n[{set}]\n");
        for key in COLORS {
            if r.below(12) > 0 {
                text += &format!("{key}={}\n", color(r));
            }
        }
    }
    for (group, keys) in [
        ("ColorEffects:Inactive", ["Enable=true", "ChangeSelectionColor=false", "IntensityEffect=2", "IntensityAmount=0.1", "ColorAmount=-0.9", "Color=112,111,110"]),
        ("ColorEffects:Disabled", ["Enable=", "ColorEffect=3", "ContrastEffect=1", "ContrastAmount=0.65", "ColorAmount=0.2", "Color=1,2,3"]),
        ("WM", ["activeBackground=1,2,3", "activeForeground=9,8,7", "inactiveBackground=4,4,4", "inactiveForeground=77,3,250", "activeBlend=1,1,1", "inactiveBlend=255,0,3"]),
        ("KDE", ["contrast=4", "contrast=7", "frameContrast=0.2", "frameContrast=0.35", "other=1", "frameContrast=1"]),
    ] {
        text += &format!("\n[{group}]\n");
        keys.iter().filter(|_| r.below(2) == 0).for_each(|key| text += &format!("{key}\n"));
    }
    text
}

pub fn put(case: &mut Case, name: String, text: String) { case.files.push((name, What::File(text.into()), 0o644)); }

/// With settings of the user and of the system, for the same key
fn world(r: &mut Random, folder: &str, file: &str, group: &str, key: &str, more: &[&str]) -> Case {
    let mut case = Case { is_somebody: r.below(6) == 0, ..Case::default() };
    let values: Vec<_> = NAMES.iter().chain(more).copied().collect();
    for (place, chance) in [("config", 3), ("system", 2), ("more", 1)] {
        if r.below(4) < chance {
            let lock = if place != "config" && r.below(8) == 0 { r.one(&["[$i]", "[$i]"]) } else { "" };
            let mode = if place == "config" && r.below(6) == 0 { 0o444 } else { 0o600 };
            let (name, value, other) = (format!("{place}/{file}"), r.one(&values), r.one(&["", "Other=1\n", "ColorSchemeHash=1\nAccentColor=9,200,30\n", "AccentColor=0,0,0,0\n"]));
            let text = if r.below(5) == 0 { format!("[{group}]{lock}\n{other}") } else { format!("[{group}]\n{key}{lock}={value}\n{other}") };
            let more = r.one(&["", "", "\n[KDE]\ncontrast=4\nframeContrast=0.35\n", "\n[Colors:Header]\nBackgroundNormal=1,2,3\nOdd=1\n\n[Colors:Header][Inactive]\nBackgroundNormal=3,4,5\nForegroundLink=1,1,1\n\n[WM]\nactiveBlend=1,1,1\nactiveFont=x\n"]);
            case.files.push((name, What::File((text + more).into()), if place == "config" { mode } else { 0o644 }));
        }
    }
    case.variables = vec![("XDG_DATA_DIRS".into(), format!("{folder}/more/share{}", r.one(&["", ":/usr/share"])).into())];
    let languages = [("LANG", "de_DE.UTF-8"), ("LANG", "de_AT.UTF-8"), ("LANG", "fr_FR.UTF-8"), ("LC_COLLATE", "de_DE.UTF-8"), ("LANGUAGE", "de"), ("LC_ALL", "C")];
    if r.below(2) == 0 {
        let (name, value) = r.one(&languages);
        case.variables.push((name.into(), value.into()));
    }
    case
}

fn wanted(r: &mut Random, more: &[&str]) -> String {
    let all: Vec<_> = NAMES.iter().chain(more).chain(&["nothing", ""]).copied().collect();
    let name = r.one(&all);
    match r.below(10) {
        0 => format!("/some/where/{name}"),
        1 => format!("/some/where/{name}.colors"),
        2 => format!("/some/{name}/*"),
        3 => format!("{name}//"),
        _ => name.into(),
    }
}

fn finish(r: &mut Random, case: &mut Case, name: &str, list: &str) {
    let mut all: Vec<Vec<OsString>> = case.arguments.drain(..).map(|a| vec![a]).collect();
    if r.below(4) == 0 || all.is_empty() && r.below(5) != 0 {
        all.push(words(&[list]));
    }
    if r.below(25) == 0 {
        let odd: &[&str] = r.one(&[&["-h"] as &[&str], &["--help-all"], &["--foo"], &["-platform", "offscreen"], &["--qwindowtitle", "x"], &["-reverse"], &["--version"], &["more"]]);
        all.push(words(odd));
    }
    if name == "plasma-apply-cursortheme" && r.below(4) == 0 {
        all.push(words(&["--size", "48"]));
    }
    for at in (1..all.len()).rev() {
        all.swap(at, r.below(at as u64 + 1) as usize);
    }
    case.arguments = all.concat();
}

fn make(r: &mut Random, folder: &str) -> (&'static str, Case) {
    let (mut case, name);
    match r.below(10) {
        0..=4 => {
            name = "plasma-apply-colorscheme";
            let more = ["BreezeDark", "BreezeLight", "My"];
            case = world(r, folder, "kdeglobals", "General", "ColorScheme", &more);
            for place in [PLACE, "more/share"] {
                for name in NAMES.iter().filter(|_| r.below(3) == 0).collect::<Vec<_>>() {
                    let text = scheme(r);
                    let end = r.one(&["colors", "colors", "colors", "colors", "COLORS", "txt"]);
                    put(&mut case, format!("{place}/color-schemes/{name}.{end}"), text);
                }
            }
            if r.below(4) == 0 {
                let accent = r.one(&["red", "Dark Green", "#fff", "#123456", "#80123456", "#123456789", "#123456789abc", "nothing", "", "transparent", "1,2,3", "#12"]);
                let word = r.one(&["-a", "--accent-color"]);
                case.arguments = words(&[&format!("{word}{accent}")]);
                if word == "--accent-color" {
                    case.arguments = words(&[&format!("{word}={accent}")]);
                }
            } else if r.below(4) != 0 {
                case.arguments = words(&[&wanted(r, &more)]);
            }
            let list = r.one(&["-l", "--list-schemes"]);
            finish(r, &mut case, name, list);
        }
        5 | 6 => {
            name = "plasma-apply-cursortheme";
            let more = ["default", "breeze_cursors", "Breeze_Light"];
            case = world(r, folder, "kcminputrc", "Mouse", "cursorTheme", &more);
            for place in ["home/.icons", "more/icons"] {
                for name in NAMES.iter().chain(&["default", "default"]).filter(|_| r.below(3) == 0).collect::<Vec<_>>() {
                    if *name == "default" && r.below(3) == 0 {
                        case.files.push((format!("{place}/default"), What::Link(r.one(&NAMES).into()), 0));
                        break;
                    }
                    if r.below(4) != 0 {
                        let text = format!("[Icon Theme]\n{}{}", title(r), r.one(&["", "Hidden=true\n", "Inherits=Alpha\n", "Inherits=Zeta9,beta\n", "Inherits=\n"]));
                        put(&mut case, format!("{place}/{name}/index.theme"), text);
                    }
                    match r.below(5) {
                        0 => case.files.push((format!("{place}/{name}/cursors"), What::Folder, 0o755)),
                        1 => {}
                        _ => put(&mut case, format!("{place}/{name}/cursors/left_ptr"), "Xcur".into()),
                    }
                    if *name == "default" {
                        break;
                    }
                }
            }
            if r.below(2) == 0 {
                case.variables.push(("XCURSOR_PATH".into(), r.one(&["~/.icons:FOLDER/more/icons", "FOLDER/more/icons::~/.icons:/usr/share/icons", "/nothing:~/.icons:~/.icons", ""]).replace("FOLDER", folder).into()));
            }
            if r.below(4) != 0 {
                case.arguments = words(&[&wanted(r, &more)]);
            }
            finish(r, &mut case, name, "--list-themes");
        }
        7 | 8 => {
            name = "plasma-apply-desktoptheme";
            let more = ["default", "breeze-dark"];
            case = world(r, folder, "plasmarc", "Theme", "name", &more);
            for place in [PLACE, "more/share"] {
                for name in NAMES.iter().chain(&["default"]).filter(|_| r.below(3) == 0).collect::<Vec<_>>() {
                    let place = format!("{place}/plasma/desktoptheme/{name}");
                    let names: Vec<_> = title(r).lines().filter_map(|l| l.split_once('=')).map(|(k, v)| format!("\"{k}\": \"{v}\"")).collect();
                    match r.below(8) {
                        0 => case.files.push((place, What::Folder, 0o755)),
                        1 => put(&mut case, format!("{place}/metadata.json"), r.one(&["", "{", "[]", "{\"KPlugin\": 1}", "{\"KPlugin\": {\"Name\": 1}}"]).into()),
                        2..5 => put(&mut case, format!("{place}/metadata.json"), format!("{{\"KPlugin\": {{{}}}}}", names.join(", "))),
                        _ => {
                            let text = format!("[Desktop Entry]\n{}{}", title(r), r.one(&["", "", "NoDisplay=true\n", "Hidden=true\n"]));
                            put(&mut case, format!("{place}/metadata.desktop"), text);
                        }
                    }
                }
            }
            if r.below(4) != 0 {
                case.arguments = words(&[&wanted(r, &more)]);
            }
            finish(r, &mut case, name, "--list-themes");
        }
        _ => {
            name = "plasma-apply-wallpaperimage";
            case = Case { files: vec![("home/pack/metadata.json".into(), What::File(Vec::new()), 0o644), ("home/old/metadata.desktop".into(), What::Folder, 0o755), ("home/link".into(), What::Link("a b.png".into()), 0)], ..Case::default() };
            ["a b.png", "it's.png", "ü\"\\.png"].iter().for_each(|name| put(&mut case, format!("home/{name}"), String::new()));
            let file = r.one(&["a b.png", "it's.png", "it's not", "ü\"\\.png", "pack", "pack/", "old", "link", "nothing", "", "HOME/a b.png", ".", "/dev/null"]).replace("HOME", &format!("{folder}/home"));
            if r.below(10) != 0 {
                case.arguments = words(&[&file]);
            }
            let mode = r.one(&["--fill-mode=stretch", "-fpad", "-f=preserveAspectFit", "--fill-mode=preserveAspectCrop", "--fill-mode=bad", "--fill-mode=", "-h"]);
            if r.below(2) == 0 {
                finish(r, &mut case, name, mode);
            }
        }
    }
    (name, case)
}

/// Qt translates what it says itself, and has a lot to say to the desktop about itself. Only what the tools say is about them.
pub fn settle_words(case: &Case, seen: &mut [Seen; 2]) {
    let [theirs, mine] = seen;
    let is_german = case.variables.iter().any(|(n, v)| n == "LANGUAGE" || n == "LANG" && v != "C.UTF-8");
    if is_german && (mine.out.starts_with(b"Usage: ") || mine.complaints.iter().any(|c| c.contains(" option ") || c.contains("Missing value") || c.contains("Unexpected value"))) {
        *theirs = mine.clone();
    }
    seen.iter_mut().for_each(|s| s.said.retain(|s| is_about_us(s)));
}

fn settle(case: &Case, seen: &mut [Seen; 2]) {
    let mine = &mut seen[1];
    let is_refused = ["ColorScheme", "cursorTheme", "name"].iter().any(|key| mine.complaints.iter().any(|c| c.ends_with(&format!(": {key} may not be changed"))));
    if is_as_before(case, mine) && (is_refused && has_lock(case) && mine.code == Some(1) || mine.out.starts_with(b"The color scheme ") && mine.code == Some(255)) {
        mine.complaints.clear();
        seen[0] = seen[1].clone();
    }
    forget_locks(case, seen);
    settle_words(case, seen);
    let [theirs, mine] = seen;
    let sorted = |out: &[u8]| {
        let mut all: Vec<_> = String::from_utf8_lossy(out).split(['\n', ',', ':']).map(|p| p.trim().to_owned()).collect();
        all.sort();
        all
    };
    if sorted(&theirs.out).len() > 18 && sorted(&theirs.out) == sorted(&mine.out) {
        theirs.out.clone_from(&mine.out);
    }
    for seen in [&mut *theirs, &mut *mine] {
        if case.arguments.iter().any(|a| a.as_bytes().starts_with(b"-a") || a.as_bytes().starts_with(b"--accent-color")) {
            seen.said.sort();
        }
        // Qt keeps pictures and other things for the next time.
        seen.files.retain(|name, _| !name.starts_with("home/.cache") && !name.ends_with(".lock"));
        seen.complaints.retain(|c| ["xrdb", "xcb_connect", "QFSFileEngine"].iter().all(|n| !c.contains(n)));
    }
    if mine.complaints.iter().any(|c| c.starts_with("plasma-apply-") && (c.contains("can't") || c.contains("may not"))) && mine.code != Some(0) {
        if mine.out.is_empty() {
            (mine.out, mine.code) = (theirs.out.clone(), theirs.code);
        }
        mine.complaints.clear();
        theirs.said.retain(|s| !s.contains("notify"));
        mine.said.retain(|s| !s.contains("notify"));
    }
    // Crashed: ours says something instead.
    if theirs.code.is_none() && case.arguments.iter().any(|a| a.as_bytes().split(|b| *b == b'/').all(|p| p.is_empty() || p == b"*")) {
        *theirs = mine.clone();
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn themes() -> Result<()> { compare(160, make, settle) }

#[test]
#[ignore = "needs KDE's program"]
fn themes_cost() -> Result<()> {
    for (name, word) in [("plasma-apply-colorscheme", "--list-schemes"), ("plasma-apply-colorscheme", "BreezeDark"), ("plasma-apply-cursortheme", "--list-themes"), ("plasma-apply-desktoptheme", "--list-themes"), ("plasma-apply-wallpaperimage", "/dev/zero")] {
        cost(name, &Case { arguments: words(&[word]), ..Case::default() })?;
    }
    Ok(())
}
