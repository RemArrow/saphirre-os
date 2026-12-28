// SPDX-FileCopyrightText: 2011, 2012 David Edmundson <kde@davidedmundson.co.uk>
// SPDX-FileCopyrightText: 2013 Reza Fatahilah Shah <rshah0385@kireihana.com>
// SPDX-FileCopyrightText: 2019 Filip Fila <filipfila.kde@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Writes the settings of the login screen, for its page in the system settings. They say who gets in without a password,
//! and the wallpaper there is a program that sees every password. So only what the page offers gets through. Everything in
//! the home of the login screen happens with the rights of its own user, who has nothing to win there.
use crate::files::{Folder, Reader, is_name, is_readable_file, with_rights_of};
use crate::host::{Failure, Kind, Request, Work};
use roxmltree::{Document, ParsingOptions};
use saphirre_kde::config::{Config, INSIDE};
use saphirre_kde::qt::{Map, Value};
use saphirre_login::person::Person;
use saphirre_login::settings::Session;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::path::Path;
use std::time::{Duration, Instant};

pub const KIND: Kind = Kind { name: "org.kde.kcontrol.kcmplasmalogin", actions: &["save", "sync", "reset"], prepare };

const USER: &str = "plasmalogin";
const FILE: &str = "/etc/plasmalogin.conf";
/// Those that the page has. They have no rights in the home of the one who chooses them.
const PLUGINS: [&str; 7] =
    ["org.kde.color", "org.kde.image", "org.kde.tiled", "org.kde.haenau", "org.kde.potd", "org.kde.hunyango", "online.knowmad.shaderwallpaper"];
const PLUGIN_FOLDERS: [&str; 2] = ["/usr/local/share/plasma/wallpapers", "/usr/share/plasma/wallpapers"];
const PICTURES: &str = "/usr/share/wallpapers/";
/// The settings of the user that the login screen can have, too
const SHARED: [&str; 6] = ["kxkbrc", "kdeglobals", "plasmarc", "plasma-localerc", "kcminputrc", "kwinoutputconfig.json"];
const LONGEST_SETTINGS: usize = 1 << 20;
const LONGEST_VALUE: usize = 1 << 16;
/// A wallpaper can have one picture for each size of screens, but nobody may fill the disk with it.
const MOST_PICTURES: usize = 500;
const MOST_BYTES: u64 = 1 << 30;
/// For all pictures. Less than what a helper has in all, so that this one can go on.
const LONGEST: Duration = Duration::from_secs(90);
const FOR_ALL: u32 = 0o644;

fn wrong(why: String) -> Failure { Failure(-1, Some(why)) }

fn is_person(name: &str) -> bool {
    let range = Person::numbers(&fs::read_to_string("/etc/login.defs").unwrap_or_default());
    Person::find(name).is_ok_and(|p| p.can_log_in(range))
}

fn is_session(name: &str) -> bool { name.ends_with(".desktop") && Session::any(name).is_some() }

fn is_text(value: &str) -> bool { value.len() <= LONGEST_VALUE && !value.contains(char::is_control) }

/// The names of a plugin's settings, and what kind of value each one takes. Nothing for one that isn't there.
fn kinds(schema: &str) -> BTreeMap<String, String> {
    let options = ParsingOptions { allow_dtd: true, ..ParsingOptions::default() };
    let Ok(schema) = Document::parse_with_options(schema, options) else { return BTreeMap::new() };
    let entries = schema.descendants().filter(|n| n.has_tag_name("entry"));
    entries.filter_map(|e| Some((e.attribute("key").or_else(|| e.attribute("name"))?.into(), e.attribute("type")?.to_lowercase()))).collect()
}

fn is_color(value: &str) -> bool {
    let numbers: Vec<_> = value.split(',').map(str::parse::<u8>).collect();
    let hex = value.strip_prefix('#').is_some_and(|h| [3, 6, 8].contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit()));
    value == "invalid" || hex || ([3, 4].contains(&numbers.len()) && numbers.iter().all(Result::is_ok))
}

/// The name of a file as addresses have it: `%20` is a space.
fn decoded(address: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut rest = address.bytes();
    while let Some(b) = rest.next() {
        let mut digit = || char::from(rest.next()?).to_digit(16);
        out.push(if b == b'%' { (digit()? * 16 + digit()?) as u8 } else { b });
    }
    String::from_utf8(out).ok()
}

/// A copy in the home of the login screen, or one of the pictures that everybody has
fn is_picture(value: &str, home: &Path) -> bool {
    let Some(path) = value.split('#').next().and_then(|v| decoded(v.strip_prefix("file://")?)) else { return value.is_empty() };
    let own = format!("{}/wallpapers/", home.display());
    let rest = path.strip_prefix(&own).or_else(|| path.strip_prefix(PICTURES));
    rest.is_some_and(|r| is_text(r) && r.trim_end_matches('/').split('/').all(is_name))
}

fn fits(kind: &str, value: &str) -> bool {
    match kind {
        "bool" => ["true", "false"].contains(&value),
        "int" | "enum" => value.parse::<i32>().is_ok(),
        "uint" => value.parse::<u32>().is_ok(),
        "color" => is_color(value),
        "string" | "stringlist" | "path" | "pathlist" | "url" | "urllist" => is_text(value),
        _ => false,
    }
}

/// Whether the page can write this
fn is_offered(group: &str, key: &str, value: &str, home: &Path) -> bool {
    match (&group.split(INSIDE).collect::<Vec<_>>()[..], key) {
        (["Autologin"], "User") | (["Greeter"], "PreselectedUser") => value.is_empty() || is_person(value),
        (["Autologin"], "Session") | (["Greeter"], "PreselectedSession") => value.is_empty() || is_session(value),
        (["Autologin"], "Relogin") | (["Greeter"], "ShowClock") => fits("bool", value),
        (["Greeter"], "WallpaperPluginId") => PLUGINS.contains(&value),
        (["Greeter", "Wallpaper", "org.kde.image", "General"], "Image") => is_picture(value, home),
        // Only for the page itself
        (["Greeter", "Wallpaper", "org.kde.image", "General"], "PreviewImage") => false,
        (["Greeter", "Wallpaper", plugin, "General"], _) if PLUGINS.contains(plugin) => {
            let schema = PLUGIN_FOLDERS.iter().find_map(|f| fs::read_to_string(format!("{f}/{plugin}/contents/config/main.xml")).ok()).unwrap_or_default();
            kinds(&schema).get(key).is_some_and(|k| fits(k, value))
        }
        _ => false,
    }
}

/// The page sends a whole file. What we have understood of it is written anew, so nothing else can be hidden in there.
fn settings(text: &str, home: &Path) -> Result<Vec<u8>, Failure> {
    if text.len() > LONGEST_SETTINGS {
        return Err("Nobody has so many settings".into());
    }
    let mut checked = Config::parse("");
    for (group, key, value) in Config::parse(text).all() {
        let value = value.filter(|v| is_offered(&group, &key, v, home));
        let value = value.ok_or_else(|| wrong(format!("The login screen can't have this setting: {key} in {}", group.replace(INSIDE, "/"))))?;
        checked.set(&group, &key, &value);
    }
    Ok(checked.written())
}

struct Picture {
    /// The folders that it is in, and then its own name
    place: Vec<String>,
    /// Nothing if the page couldn't read it
    file: Option<OwnedFd>,
}

/// A single picture, or a wallpaper with pictures for different screens
fn is_place(parts: &[&str]) -> bool {
    parts.iter().all(|p| is_name(p)) && matches!(parts, [_] | [_, "metadata.json"] | [_, "contents", "images" | "images_dark", _])
}

fn pictures(arguments: &Map, files: &mut HashMap<String, OwnedFd>) -> Result<Vec<Picture>, Failure> {
    let names = match arguments.get("wallpapers") {
        None => &[][..],
        Some(Value::List(names)) if names.len() <= MOST_PICTURES => names,
        Some(_) => return Err("There is something wrong with the list of pictures".into()),
    };
    if names.iter().collect::<BTreeSet<_>>().len() != names.len() {
        return Err("The same picture twice".into());
    }
    let mut size = 0u64;
    names.iter().map(|name| {
        let place: Vec<_> = name.split('/').collect();
        if !is_place(&place) {
            return Err(wrong(format!("No picture can be called {name:?}")));
        }
        let file = files.remove(&format!("_fd_{name}"));
        if let Some(file) = &file {
            size = size.saturating_add(rustix::fs::fstat(file).map_or(0, |s| s.st_size.cast_unsigned()));
            if !is_readable_file(file) || size > MOST_BYTES {
                return Err(wrong(format!("Nobody can read the picture {name:?}, or it is too large")));
            }
        }
        Ok(Picture { place: place.into_iter().map(str::to_owned).collect(), file })
    }).collect()
}

/// All new pictures, and then all at once in place of the old ones
fn replace_pictures(who: &Person, pictures: Vec<Picture>) -> io::Result<()> {
    const NOW: &str = "wallpapers";
    const NEW: &str = "wallpapers.new";
    let home = Folder::open(&who.home)?;
    // The page can't look into this home, so it has no file for a picture that has been here since the last time.
    if !pictures.is_empty() && pictures.iter().all(|p| p.file.is_none()) {
        let now = home.inside(NOW)?;
        return if pictures.iter().all(|p| p.place.len() > 1 || now.has(&p.place[0])) { Ok(()) } else { Err(io::Error::other("nobody can read the picture")) };
    }
    home.remove(NEW)?;
    let made = (|| {
        let new = home.make(NEW)?;
        let (mut left, until) = (MOST_BYTES, Instant::now() + LONGEST);
        for Picture { place, file } in pictures {
            let Some((name, folders)) = place.split_last() else { continue };
            let mut folder = None;
            for f in folders {
                folder = Some(folder.as_ref().unwrap_or(&new).make(f)?);
            }
            let mut copied = folder.as_ref().unwrap_or(&new).create(name, FOR_ALL)?;
            // Wallpapers without a description have an empty one here, as with KDE's.
            if let Some(file) = file {
                Reader::new(who, file, until)?.copy(&mut copied, &mut left)?;
            }
            copied.sync_all()?;
        }
        home.swap(NEW, NOW)
    })();
    // The old ones, or half of the new ones
    let removed = home.remove(NEW);
    made.and(removed)
}

fn replace_settings(bytes: &[u8]) -> io::Result<()> {
    // Some people keep their settings somewhere else.
    let file = fs::canonicalize(FILE).unwrap_or_else(|_| FILE.into());
    let (folder, name) = file.parent().zip(file.file_name().and_then(|n| n.to_str())).ok_or(io::ErrorKind::InvalidFilename)?;
    Folder::open(folder)?.write(name, FOR_ALL, bytes)
}

/// What programs have kept for the old look
fn forget(home: &Folder) -> io::Result<()> { home.remove(".cache") }

/// Those that the user has. The login screen loses those that the user doesn't have.
fn share(home: &Path, arguments: &BTreeMap<&str, Option<String>>) -> io::Result<()> {
    let home = Folder::open(home)?;
    forget(&home)?;
    let settings = home.make(".config")?;
    let fonts = settings.make("fontconfig")?;
    for (name, text) in arguments {
        let (folder, name) = name.strip_prefix("fontconfig/").map_or((&settings, *name), |n| (&fonts, n));
        match text {
            Some(text) => folder.write(name, FOR_ALL, text.as_bytes())?,
            None => folder.remove(name)?,
        }
    }
    Ok(())
}

fn prepare(Request { action, mut arguments, mut files, .. }: Request) -> Result<Work, Failure> {
    let who = Person::find(USER).map_err(|e| wrong(format!("The login screen has no user of its own: {e}")))?;
    let failed = |e: io::Error| wrong(format!("Can't change the login screen: {e}"));
    match action {
        "save" => {
            let Some(Value::Text(text)) = arguments.get("config") else { return Err("There are no settings".into()) };
            let settings = settings(text, &who.home)?;
            let pictures = pictures(&arguments, &mut files)?;
            Ok(Box::new(move || {
                with_rights_of(&who, || replace_pictures(&who, pictures)).map_err(failed)?;
                replace_settings(&settings).map_err(failed)
            }))
        }
        "sync" => {
            let all = SHARED.into_iter().chain(["fontconfig/fonts.conf"]).map(|name| match arguments.remove(name) {
                None => Ok((name, None)),
                Some(Value::Text(text)) => Ok((name, Some(text))),
                Some(_) => Err(wrong(format!("{name} is no text"))),
            }).collect::<Result<BTreeMap<_, _>, _>>()?;
            Ok(Box::new(move || with_rights_of(&who, || share(&who.home, &all)).map_err(failed)))
        }
        _ => Ok(Box::new(move || {
            with_rights_of(&who, || {
                let home = Folder::open(&who.home)?;
                forget(&home)?;
                home.remove(".config")
            }).map_err(failed)
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    const HOME: &str = "/var/lib/plasmalogin";

    fn written(text: &str) -> Option<String> { settings(text, Path::new(HOME)).ok().map(|b| String::from_utf8(b).unwrap()) }

    #[test]
    fn what_the_page_writes() {
        let text = "[Greeter]\nPreselectedUser=\nShowClock=false\nWallpaperPluginId=org.kde.color\n";
        assert_eq!(written(text).as_deref(), Some(text));
        assert_eq!(written("").as_deref(), Some(""));
        assert_eq!(written("# nothing\n\n[Greeter]\n").as_deref(), Some(""));
        // What comes later counts, and only that is written.
        assert_eq!(written("[Greeter]\nShowClock=true\n[Greeter]\n ShowClock = false").as_deref(), Some("[Greeter]\nShowClock=false\n"));
    }

    #[test]
    fn nothing_else() {
        for text in [
            "a=b", "[General]\nNamespaces=/tmp/evil", "[Users]\nDefaultPath=/tmp", "[X11]\nSessionLogFile=../../x", "[Wayland]\nSessionLogFile=x",
            "[Autologin][seat0]\nUser=root", "[Autologin]\nUser=root", "[Autologin]\nUser=nobody-has-this-name", "[Autologin]\nUser=a\\nb",
            "[Autologin]\nSession=../../../tmp/evil.desktop", "[Autologin]\nSession=/tmp/evil.desktop", "[Autologin]\nRelogin=maybe", "[Autologin]\nRelogin=",
            "[Greeter]\nWallpaperPluginId=/tmp/evil", "[Greeter]\nWallpaperPluginId=org.kde.slideshow", "[Greeter]\nWallpaperPluginId=",
            "[Greeter]\nShowClock[$i]=true", "[Greeter]\nShowClock[$e]=true", "[Greeter]\nShowClock[$d]", "[Greeter]\nShowClock[de]=true", "[Greeter][$i]\nShowClock=true", "[$i]\n[Greeter]\nShowClock=true",
            "[Greeter][Wallpaper][../../../tmp][General]\nImage=", "[Greeter][Wallpaper][org.kde.image]\nImage=", "[Greeter][Wallpaper][org.kde.image][Other]\nImage=",
            "[Greeter][Wallpaper][org.kde.image][General]\nPreviewImage=x", "[Greeter][Wallpaper][org.kde.image][General]\nImage=http://example.com/x.png",
            "[Greeter]\nOther=1", "[greeter]\nShowClock=true", "[Greeter]\nShowClock\\x00=true",
        ] {
            assert_eq!(written(text), None, "{text}");
        }
        assert!(written(&format!("#{}", "x".repeat(LONGEST_SETTINGS))).is_none());
    }

    #[test]
    fn pictures_of_the_login_screen() {
        let fine = |v: &str| is_picture(v, Path::new(HOME));
        for value in ["", "file:///var/lib/plasmalogin/wallpapers/a%20b.png", "file:///var/lib/plasmalogin/wallpapers/Next#dark", "file:///usr/share/wallpapers/Saphirre/", "file:///var/lib/plasmalogin/wallpapers/%C3%A4.png"] {
            assert!(fine(value), "{value}");
        }
        for value in ["/etc/passwd", "file:///etc/passwd", "file:///usr/share/wallpapers/../../../etc/passwd", "file:///usr/share/wallpapers/%2e%2e/x", "file:///var/lib/plasmalogin/wallpapers/", "file:///var/lib/plasmalogin/.config/x", "file:///usr/share/wallpapers/a%0ab", "file:///usr/share/wallpapers/%4", "file:///usr/share/wallpapers/%ff", "https://x", "file://host/usr/share/wallpapers/x"] {
            assert!(!fine(value), "{value}");
        }
    }

    #[test]
    fn kinds_of_values() {
        let schema = r#"<?xml version="1.0"?><kcfg><group name="General"><entry name="Blur" type="Bool"><default>false</default></entry><entry name="a" key="Color" type="Color"/></group></kcfg>"#;
        assert_eq!(kinds(schema), [("Blur", "bool"), ("Color", "color")].map(|(k, v)| (k.into(), v.into())).into());
        assert!(kinds("<entry name='a' type='b'").is_empty() && kinds("").is_empty());
        assert!(["1,2,3", "0,0,0,255", "invalid", "#fff", "#11223344"].into_iter().all(is_color));
        assert!(["", "1,2", "1,2,256", "1,2,3,4,5", "#xyz", "red", "1,2,-3"].into_iter().all(|c| !is_color(c)));
        assert!(fits("int", "-5") && !fits("uint", "-5") && !fits("int", "") && !fits("int", "1x") && !fits("password", "x"));
        assert!(fits("string", "a b") && !fits("string", "a\nb") && !fits("string", &"x".repeat(LONGEST_VALUE + 1)));
    }

    #[test]
    fn places_of_pictures() {
        for place in ["a.png", "a..b.png", "Next/metadata.json", "Next/contents/images/1x1.png", "Next/contents/images_dark/1x1.png"] {
            assert!(is_place(&place.split('/').collect::<Vec<_>>()), "{place}");
        }
        for place in ["", "/a", "a/", "..", "../a", "a/b", "a/../b", "a/contents/images", "a/contents/other/b", "a/contents/images/..", "a/contents/images/b/c", "a\0"] {
            assert!(!is_place(&place.split('/').collect::<Vec<_>>()), "{place}");
        }
    }

    #[test]
    fn lists_of_pictures() {
        let list = |names: &[&str]| Map::from([("wallpapers".into(), Value::List(names.iter().map(|n| (*n).into()).collect()))]);
        let of = |map: &Map, files: &[(&str, &str)]| {
            let mut files = files.iter().map(|(n, f)| ((*n).into(), File::open(f).unwrap().into())).collect();
            pictures(map, &mut files).map(|p| p.iter().map(|p| p.file.is_some()).collect::<Vec<_>>()).ok()
        };
        assert_eq!(of(&Map::new(), &[]), Some(vec![]));
        assert_eq!(of(&list(&["a", "b"]), &[("_fd_a", "/etc/passwd"), ("_fd_c", "/etc/passwd")]), Some(vec![true, false]));
        assert_eq!(of(&list(&["a", "a"]), &[]), None);
        assert_eq!(of(&list(&["a"]), &[("_fd_a", "/dev/null")]), None);
        assert_eq!(of(&list(&["a"]), &[("_fd_a", "/etc")]), None);
        assert_eq!(of(&Map::from([("wallpapers".into(), Value::Text("a".into()))]), &[]), None);
        let many: Vec<_> = (0..=MOST_PICTURES).map(|i| i.to_string()).collect();
        assert_eq!(of(&list(&many.iter().map(|n| &**n).collect::<Vec<_>>()), &[]), None);
    }
}
