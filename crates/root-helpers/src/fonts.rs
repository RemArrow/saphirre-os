// SPDX-FileCopyrightText: 2003-2010 Craig Drummond <craig@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fonts for everybody on this computer, for the page in the system settings. A program with the rights of the one at the
//! page finds out what is a font and what is in it, and only asks us for what it can't do itself: put fonts into the
//! system's folders, take them out again, and hide them. So we touch nothing but files in these folders, and files of the
//! one who asks with no other rights than theirs. And we never look into a font. It can come from anywhere, and the
//! libraries for that have had many mistakes.
use crate::files::{Errand, Folder, REMOVE, Reader, WRITE, is_name};
use crate::host::{Failure, Kind, Request, Work};
use roxmltree::{Document, Node, ParsingOptions};
use saphirre_kde::qt::Value;
use saphirre_login::person::Person;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs::Permissions;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

pub const KIND: Kind = Kind { name: "org.kde.fontinst", actions: &["manage"], prepare };

/// Where new ones go
const NEW: &str = "/usr/local/share/fonts";
const ALL: [&str; 2] = [NEW, "/usr/share/fonts"];
/// Hidden fonts have a dot in front of their names, and the page finds them in a list. Newer versions of fontconfig show
/// programs such files all the same, with KDE's helper as with ours.
const LIST: [&str; 2] = ["/etc/fonts", "disabledfonts.xml"];
const FOR_ALL: u32 = 0o644;
/// One font is a file or a few.
const MOST_FILES: usize = 500;
const MOST_BYTES: u64 = 1 << 30;
const LONGEST_NAME: usize = 1000;
/// Less than what a helper has in all, so that this one can go on.
const LONGEST: Duration = Duration::from_secs(90);

/// KDE's numbers for what went wrong
const UNSUPPORTED: i32 = 108;
const MISSING: i32 = 111;
const DENIED: i32 = 116;

fn wrong(why: String) -> Failure { Failure(-1, Some(why)) }

fn failed(e: io::Error) -> Failure { Failure(DENIED, Some(format!("Can't change the fonts: {e}"))) }

fn is_hidden(name: &str) -> bool { name.starts_with('.') }

/// A file in one of the system's folders for fonts
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    top: &'static str,
    folders: Vec<String>,
    name: String,
}

impl Place {
    fn read(path: &str) -> Option<Self> {
        let (top, rest) = ALL.into_iter().find_map(|top| Some((top, path.strip_prefix(top)?.strip_prefix('/')?)))?;
        let mut folders: Vec<String> = rest.split('/').map(str::to_owned).collect();
        let fits = folders.iter().all(|f| is_name(f) && !f.contains(char::is_control));
        let name = folders.pop()?;
        fits.then_some(Self { top, folders, name })
    }

    /// Where a file with this name goes when it is new: the first letter is its folder.
    fn for_new(name: &str) -> io::Result<Self> {
        let name = without_odd_signs(name);
        let letter = name.chars().next().and_then(|c| c.to_lowercase().next()).unwrap_or('.');
        Self::read(&format!("{NEW}/{letter}/{name}")).filter(|_| !is_hidden(&name)).ok_or_else(|| io::ErrorKind::InvalidFilename.into())
    }

    fn path(&self) -> String { [&[self.top.to_owned()][..], &self.folders, std::slice::from_ref(&self.name)].concat().join("/") }

    fn called(&self, name: &str) -> Self { Self { name: name.into(), ..self.clone() } }

    /// Where the sizes of the font belong that goes here. They keep their ending.
    fn for_sizes(&self, old: &str) -> Self {
        let stem = self.name.rsplit_once('.').map_or(&*self.name, |n| n.0);
        self.called(&format!("{stem}.{}", old.rsplit('.').next().unwrap_or_default()))
    }

    fn folder(&self) -> io::Result<Folder> { self.folders.iter().try_fold(Folder::open(Path::new(self.top))?, |folder, name| folder.inside(name)) }

    /// Puts a file of somebody here. Says which folders are new.
    fn fill(&self, from: Reader, left: &mut u64) -> io::Result<Made> {
        let (above, top) = self.top.rsplit_once('/').ok_or(io::ErrorKind::InvalidFilename)?;
        let (mut folder, mut made) = (Folder::open(Path::new(above))?, Made::default());
        for name in [top].into_iter().chain(self.folders.iter().map(|f| &**f)) {
            let is_new = !folder.has(name);
            let inside = folder.make(name)?;
            if is_new {
                made.0.push((folder, name.to_owned()));
            }
            folder = inside;
        }
        match folder.add(&self.name, FOR_ALL, |to| from.copy(to, left)) {
            Ok(()) => Ok(made),
            Err(e) => {
                made.undo();
                Err(e)
            }
        }
    }
}

/// New folders, and what they are in
#[derive(Default)]
struct Made(Vec<(Folder, String)>);

impl Made {
    /// Those with something in them stay.
    fn undo(self) {
        for (folder, name) in self.0.iter().rev() {
            let _ = folder.remove_empty(name);
        }
    }
}

/// Some old programs can't have these in the names of fonts.
fn without_odd_signs(name: &str) -> String {
    let name = name.replace(['-', ' ', ':', ';', '/', '~'], "_");
    match name.rsplit_once('.') {
        Some((stem, ending)) => format!("{stem}.{}", ending.to_lowercase()),
        None => name,
    }
}

/// An old kind of font has the sizes of its letters in one or two files of their own. The names that they can have, first
/// for the one and then for the other.
fn sizes_of(name: &str) -> Vec<[String; 3]> {
    let stem = match name.rsplit_once('.') {
        None => name,
        Some((stem, ending)) if ["pfa", "pfb"].contains(&&*ending.to_lowercase()) => stem,
        Some(_) => return Vec::new(),
    };
    [["afm", "AFM", "Afm"], ["pfm", "PFM", "Pfm"]].map(|all| all.map(|ending| format!("{stem}.{ending}"))).into()
}

/// A font, and what belongs to it
fn with_sizes(folder: &Folder, name: &str) -> Vec<String> {
    let sizes = sizes_of(name).into_iter().filter_map(|all| all.into_iter().find(|n| folder.has_file(n)));
    [name.to_owned()].into_iter().chain(sizes).collect()
}

fn undo(who: &Person, paths: &[String]) {
    if !paths.is_empty() {
        let until = Instant::now() + Duration::from_secs(5);
        let _ = Errand::new(who, [REMOVE].into_iter().chain(paths.iter().map(|p| &**p)), None, until).and_then(Errand::end);
    }
}

/// A copy for everybody
fn install(who: &Person, file: &str, place: &Place) -> io::Result<()> { place.fill(Reader::of(who, file, Instant::now() + LONGEST)?, &mut { MOST_BYTES }).map(drop) }

/// Fonts of a person become fonts for everybody. Only when all are there, the old ones go.
fn move_in(who: &Person, files: &[(String, String)]) -> io::Result<()> {
    let (until, mut left) = (Instant::now() + LONGEST, MOST_BYTES);
    let (mut old, mut new) = (Vec::new(), Vec::new());
    let mut bring = |folder: &str, name: &str, place: Place| -> io::Result<()> {
        let path = format!("{folder}/{name}");
        let made = place.fill(Reader::of(who, &path, until)?, &mut left)?;
        old.push(path);
        new.push((place, made));
        Ok(())
    };
    let brought = files.iter().try_for_each(|(folder, name)| {
        let place = Place::for_new(name)?;
        bring(folder, name, place.clone())?;
        // We can't look into this folder, so we try.
        for names in sizes_of(name) {
            let _ = names.iter().any(|n| bring(folder, n, place.for_sizes(n)).is_ok());
        }
        Ok(())
    });
    if let Err(e) = brought {
        for (place, made) in new.into_iter().rev() {
            let _ = place.folder().and_then(|f| f.unlink(&place.name));
            made.undo();
        }
        return Err(e);
    }
    // If this doesn't work, there are two of them, and nothing is lost.
    Errand::new(who, [REMOVE].into_iter().chain(old.iter().map(|p| &**p)), None, until)?.end()
}

/// Fonts for everybody become fonts of a person, in this folder.
fn move_out(who: &Person, places: &[Place], to: &str) -> io::Result<()> {
    let until = Instant::now() + LONGEST;
    let (mut old, mut new) = (Vec::new(), Vec::new());
    let brought = places.iter().try_for_each(|place| {
        let (folder, font) = (place.folder()?, Place::for_new(&place.name)?);
        for name in with_sizes(&folder, &place.name) {
            let Place { folders, name: changed, .. } = if name == place.name { font.clone() } else { font.for_sizes(&name) };
            let to = format!("{}/{}", to.trim_end_matches('/'), folders.join("/"));
            Errand::new(who, [WRITE, &to, &changed], Some(folder.file(&name)?.into()), until)?.end()?;
            new.push(format!("{to}/{changed}"));
            old.push(place.called(&name));
        }
        Ok(())
    });
    if let Err(e) = brought {
        undo(who, &new);
        return Err(e);
    }
    old.iter().try_for_each(|place| place.folder()?.unlink(&place.name))
}

fn uninstall(places: &[Place]) -> io::Result<()> {
    // All or nothing, as far as we can know that before
    let folders = places.iter().map(Place::folder).collect::<io::Result<Vec<_>>>()?;
    for (place, folder) in places.iter().zip(folders) {
        for name in with_sizes(&folder, &place.name).iter().filter(|n| folder.has_file(n)) {
            folder.unlink(name)?;
        }
    }
    Ok(())
}

fn remove(place: &Place) -> Result<(), Failure> {
    let folder = place.folder().map_err(|e| if e.kind() == io::ErrorKind::NotFound { Failure(MISSING, None) } else { failed(e) })?;
    if folder.has_file(&place.name) { folder.unlink(&place.name).map_err(failed) } else { Err(Failure(MISSING, None)) }
}

/// What the list calls the scripts that a font has. KDE's programs have two names for some.
const SCRIPTS: [&str; 36] = [
    "Qt-Kannada", "Qt-Malayalam", "Qt-Myanmar", "Qt-Ogham", "Qt-Runic", "Qt-Sinhala", "Qt-Telugu", "ar", "bn", "bo", "div", "el", "en", "gu", "he", "hi", "hy", "ja", "ka",
    "km", "kn", "ko", "lo", "ml", "my", "or", "pa", "ru", "si", "syr", "ta", "te", "th", "vi", "zh-cn", "zh-tw",
];
const SAME: [(&str, &str); 5] = [("Qt-Kannada", "kn"), ("Qt-Malayalam", "ml"), ("Qt-Myanmar", "my"), ("Qt-Sinhala", "si"), ("Qt-Telugu", "te")];

/// How thick, wide and slanted. 255 if nobody knows.
type Look = [u8; 3];

#[derive(Clone, Debug, PartialEq)]
struct File {
    path: String,
    foundry: String,
    /// One file can have several fonts.
    face: i32,
}

#[derive(Clone, Debug, PartialEq)]
struct Style {
    is_scalable: bool,
    scripts: BTreeSet<&'static str>,
    files: Vec<File>,
}

impl File {
    fn is_same(&self, other: &Self) -> bool { self.path == other.path && self.face.max(1) == other.face.max(1) }
}

fn read_font(font: Node) -> (Look, Style) {
    let look = ["weight", "width", "slant"].map(|name| font.attribute(name).and_then(|v| v.trim().parse::<i32>().ok()).map_or(255, |n| n as u8));
    let named: BTreeSet<_> = font.attribute("langs").unwrap_or_default().split(',').collect();
    let has = |script: &str| named.contains(script) || SAME.iter().any(|(a, b)| (script == *a && named.contains(b)) || (script == *b && named.contains(a)));
    let mut files: Vec<File> = Vec::new();
    let nodes = if font.has_attribute("path") { vec![font] } else { font.children().filter(|n| n.has_tag_name("file")).collect() };
    for node in nodes {
        let text = |name| node.attribute(name).unwrap_or_default().to_owned();
        let file = File { path: text("path"), foundry: text("foundry"), face: text("face").parse().unwrap_or(0) };
        if !file.path.is_empty() && !files.iter().any(|f| f.is_same(&file)) {
            files.push(file);
        }
    }
    (look, Style { is_scalable: font.attribute("scalable") != Some("false"), scripts: SCRIPTS.into_iter().filter(|s| has(s)).collect(), files })
}

fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '<' => out += "&lt;",
            '"' => out += "&quot;",
            '&' => out += "&amp;",
            '>' if out.ends_with("]]") => out += "&gt;",
            c if c.is_control() => _ = write!(out, "&#x{:x};", c as u32),
            c => out.push(c),
        }
    }
    out
}

/// The hidden fonts, by family and look
#[derive(Debug, Default, PartialEq)]
struct Hidden(BTreeMap<(String, Look), Style>);

impl Hidden {
    /// KDE's program without rights reads this list, too.
    fn read(text: &str) -> Self {
        let mut all = Self::default();
        let Ok(list) = Document::parse(text) else { return all };
        for font in list.root_element().children().filter(|n| n.has_tag_name("font")) {
            let family = font.attribute("name").or_else(|| font.attribute("family")).unwrap_or_default();
            let (look, mut style) = read_font(font);
            if family.is_empty() || style.files.is_empty() {
                continue;
            }
            let there = all.0.entry((family.into(), look)).or_insert_with(|| Style { files: Vec::new(), ..style.clone() });
            style.files.retain(|f| !there.files.iter().any(|t| t.is_same(f)));
            there.files.append(&mut style.files);
        }
        all
    }

    fn written(&self) -> String {
        let mut out = String::from("<disabledfonts>\n");
        for ((family, look), style) in &self.0 {
            let files: Vec<_> = style.files.iter().filter(|f| is_hidden(f.path.rsplit('/').next().unwrap_or_default())).map(|f| {
                let foundry = if ["", "unknown"].contains(&&*f.foundry) { String::new() } else { format!(" foundry=\"{}\"", escaped(&f.foundry)) };
                let face = if f.face > 0 { format!(" face=\"{}\"", f.face) } else { String::new() };
                format!("path=\"{}\"{foundry}{face}", escaped(&f.path))
            }).collect();
            if files.is_empty() {
                continue;
            }
            _ = write!(out, "  <font family=\"{}\" ", escaped(family));
            for (name, value) in ["weight", "width", "slant"].iter().zip(look).filter(|(_, v)| **v != 255) {
                _ = write!(out, "{name}=\"{value}\" ");
            }
            if !style.is_scalable {
                out += "scalable=\"false\" ";
            }
            if !style.scripts.is_empty() {
                _ = write!(out, "langs=\"{}\" ", style.scripts.iter().copied().collect::<Vec<_>>().join(","));
            }
            if let [file] = &files[..] {
                _ = writeln!(out, "{file}/>");
            } else {
                out += ">\n";
                files.iter().for_each(|f| _ = writeln!(out, "   <file {f}/>"));
                out += "  </font>\n";
            }
        }
        out + "</disabledfonts>\n"
    }

    /// Those that are still there, and whether some aren't. We don't look for fonts in other places. The list keeps them.
    fn now() -> io::Result<(Self, bool)> {
        let text = match Folder::open(Path::new(LIST[0]))?.file(LIST[1]) {
            Ok(file) => io::read_to_string(file)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Self::default(), false)),
            Err(e) => return Err(e),
        };
        let mut all = Self::read(&text);
        let mut has_changed = false;
        all.0.retain(|_, style| {
            let count = style.files.len();
            style.files.retain(|f| Place::read(&f.path).is_none_or(|p| p.folder().is_ok_and(|folder| folder.has_file(&p.name))));
            has_changed |= style.files.len() < count;
            !style.files.is_empty()
        });
        Ok((all, has_changed))
    }

    fn save(&self) -> io::Result<()> { Folder::open(Path::new(LIST[0]))?.write(LIST[1], FOR_ALL, self.written().as_bytes()) }
}

/// Takes fonts out of the list that somebody has removed.
fn tidy() -> io::Result<()> {
    let (hidden, has_changed) = Hidden::now()?;
    if has_changed { hidden.save() } else { Ok(()) }
}

struct Wish {
    family: String,
    look: Look,
    style: Style,
    places: Vec<Place>,
}

/// The page sends a single font with its files.
fn wish(xml: &str) -> Option<Wish> {
    let options = ParsingOptions { nodes_limit: 4 * MOST_FILES as u32, ..ParsingOptions::default() };
    let xml = Document::parse_with_options(xml, options).ok()?;
    let family = xml.root_element();
    let family_name = family.attribute("name")?.to_owned();
    let fonts: Vec<_> = family.children().filter(|n| n.has_tag_name("font")).collect();
    let [font] = fonts[..] else { return None };
    let (look, style) = read_font(font);
    let places: BTreeSet<_> = style.files.iter().map(|f| Place::read(&f.path)).collect::<Option<_>>()?;
    let is_text = |text: &str| text.len() <= LONGEST_NAME && !text.contains(char::is_control);
    let fits = !family_name.is_empty() && is_text(&family_name) && style.files.iter().all(|f| is_text(&f.foundry)) && (1..=MOST_FILES).contains(&places.len());
    fits.then(|| Wish { family: family_name, look, style, places: places.into_iter().collect() })
}

/// Hides a font from all programs, or shows it again. It stays where it is.
fn toggle(Wish { family, look, mut style, places }: Wish, is_shown: bool) -> io::Result<()> {
    let wanted = |name: &str| match name.strip_prefix('.') {
        Some(rest) if is_shown => rest.to_owned(),
        None if !is_shown => format!(".{name}"),
        _ => name.to_owned(),
    };
    let mut done = Vec::new();
    let result = (|| {
        for place in &places {
            for name in with_sizes(&place.folder()?, &place.name) {
                let (folder, new) = (place.folder()?, wanted(&name));
                if new == name {
                    continue;
                }
                if !is_name(&new) {
                    return Err(io::ErrorKind::InvalidFilename.into());
                }
                folder.rename(&name, &new)?;
                done.push((place.called(&name), new));
            }
        }
        for (place, new) in &done {
            // Everybody has to be able to read it. A link has no rights, and what it leads to isn't ours to change.
            if let Ok(file) = place.folder()?.file(new) {
                file.set_permissions(Permissions::from_mode(FOR_ALL))?;
            }
        }
        for file in &mut style.files {
            if let Some((folder, name)) = file.path.rsplit_once('/') {
                file.path = format!("{folder}/{}", wanted(name));
            }
        }
        let (mut hidden, _) = Hidden::now()?;
        let key = (family, look);
        if is_shown {
            hidden.0.remove(&key);
        } else {
            let there = hidden.0.entry(key).or_insert_with(|| style.clone());
            there.files = style.files;
        }
        hidden.save()
    })();
    if result.is_err() {
        for (place, new) in done.iter().rev() {
            let _ = place.folder().and_then(|f| f.rename(new, &place.name));
        }
    }
    result
}

fn prepare(Request { who, arguments, .. }: Request) -> Result<Work, Failure> {
    let missing = |name: &str| wrong(format!("There is something wrong with {name}"));
    let text = |name: &str| match arguments.get(name) {
        Some(Value::Text(text)) if !text.contains('\0') => Ok(&**text),
        _ => Err(missing(name)),
    };
    let yes = |name: &str| if let Some(Value::Yes(yes)) = arguments.get(name) { Ok(*yes) } else { Err(missing(name)) };
    let files = || match arguments.get("files") {
        Some(Value::List(files)) if (1..=MOST_FILES).contains(&files.len()) => Ok(files.iter().collect::<BTreeSet<_>>()),
        _ => Err(missing("files")),
    };
    let place = |path: &str| Place::read(path).ok_or_else(|| wrong(format!("The system has no fonts there: {path:?}")));
    let places = || files()?.into_iter().map(|f| place(f)).collect::<Result<Vec<_>, _>>();
    let person = || Person::with_number(who).ok().filter(|p| p.user != 0).ok_or_else(|| wrong("Only people have fonts of their own".into()));
    // What we don't know is fine for people's own files. The rights decide.
    let own = |path: &str| if path.starts_with('/') { Ok(path.to_owned()) } else { Err(wrong(format!("Nobody knows where this is: {path:?}"))) };
    Ok(match text("method")? {
        "install" => {
            let (who, file, folder, name) = (person()?, own(text("file")?)?, text("destFolder")?, text("name")?);
            let place = place(&format!("{}/{name}", folder.trim_end_matches('/')))?;
            if place.top != NEW || place.folders.len() != 1 || is_hidden(name) || is_hidden(&place.folders[0]) || place.name != name {
                return Err(wrong(format!("Fonts don't go there: {:?}", place.path())));
            }
            Box::new(move || install(&who, &file, &place).map_err(failed))
        }
        "uninstall" => {
            let places = places()?;
            Box::new(move || uninstall(&places).map_err(failed))
        }
        "removeFile" => {
            let place = place(text("file")?)?;
            Box::new(move || remove(&place))
        }
        "move" => {
            let (who, to) = (person()?, own(text("dest")?)?);
            // They have to be shown first.
            if files()?.iter().any(|f| is_hidden(f.rsplit('/').next().unwrap_or_default())) {
                return Err(Failure(UNSUPPORTED, None));
            }
            if yes("toSystem")? {
                if to.trim_end_matches('/') != NEW {
                    return Err(missing("dest"));
                }
                let files = files()?.into_iter().map(|f| own(f)?.rsplit_once('/').map(|(a, b)| (a.to_owned(), b.to_owned())).ok_or_else(|| missing("files"))).collect::<Result<Vec<_>, _>>()?;
                Box::new(move || move_in(&who, &files).map_err(failed))
            } else {
                let places = places()?;
                Box::new(move || move_out(&who, &places, &to).map_err(failed))
            }
        }
        "toggle" => {
            let (wish, is_shown) = (wish(text("xml")?).ok_or_else(|| wrong("This is no font of the system".into()))?, yes("enable")?);
            Box::new(move || toggle(wish, is_shown).map_err(failed))
        }
        // KDE's also has the fonts read here, with root's rights, so that the first program doesn't have to do it.
        "reconfigure" | "saveDisabled" => Box::new(|| tidy().map_err(failed)),
        _ => return Err(Failure(UNSUPPORTED, None)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use saphirre_kde::qt::Map;
    use std::collections::HashMap;

    fn ask(all: &[(&str, Value)]) -> Result<(), Failure> {
        let arguments: Map = all.iter().map(|(k, v)| ((*k).into(), v.clone())).collect();
        prepare(Request { who: 0, action: "manage", arguments, files: HashMap::new() }).map(drop)
    }

    fn text(text: &str) -> Value { Value::Text(text.into()) }

    #[test]
    fn places() {
        for path in ["/usr/share/fonts/a.ttf", "/usr/local/share/fonts/a/.a b.ttf", "/usr/share/fonts/a/b/c/ä"] {
            assert_eq!(Place::read(path).unwrap().path(), path);
        }
        for path in ["", "/", "a.ttf", "/etc/passwd", "/usr/share/fonts", "/usr/share/fonts/", "/usr/share/fontsx/a", "/usr/share/fonts/../a", "/usr/share/fonts/a/../../../../etc/passwd", "/usr/share/fonts//a", "/usr/share/fonts/a/", "/usr/share/fonts/./a", "/usr/share/fonts/a\nb", "~/a", "/home/anna/.fonts/a.ttf"] {
            assert_eq!(Place::read(path), None, "{path}");
        }
    }

    #[test]
    fn new_places() {
        for (name, path) in [("A-b c.TTF", "a/A_b_c.ttf"), ("Äa", "ä/Äa"), ("🔋.otf", "🔋/🔋.otf"), ("a:;~b.X.PfB", "a/a___b.X.pfb")] {
            assert_eq!(Place::for_new(name).unwrap().path(), format!("{NEW}/{path}"));
        }
        assert!(["", ".a.ttf", "..", ".", "/"].into_iter().all(|n| Place::for_new(n).is_err() || n == "/"));
    }

    #[test]
    fn sizes() {
        assert_eq!(sizes_of("a.b.PFB")[0], ["a.b.afm", "a.b.AFM", "a.b.Afm"]);
        assert_eq!(sizes_of("a").len(), 2);
        assert!(["a.ttf", "a.", ".a", "a.pfa.gz"].into_iter().all(|n| sizes_of(n).is_empty()));
        for (font, old, new) in [("A-b.c.PFB", "A-b.c.AFM", "A_b.c.AFM"), ("a b", "a b.pfm", "a_b.pfm")] {
            assert_eq!(Place::for_new(font).unwrap().for_sizes(old).path(), format!("{NEW}/a/{new}"));
        }
    }

    #[test]
    fn nothing_outside() {
        let list = |all: &[&str]| Value::List(all.iter().map(|t| (*t).into()).collect());
        assert!(ask(&[("method", text("uninstall")), ("files", list(&["/usr/share/fonts/a.ttf"]))]).is_ok());
        for files in [&["/etc/passwd"][..], &["/usr/share/fonts/a.ttf", "/etc/passwd"], &[]] {
            assert!(ask(&[("method", text("uninstall")), ("files", list(files))]).is_err());
        }
        assert!(ask(&[("method", text("removeFile")), ("file", text("/usr/share/fonts/a"))]).is_ok());
        assert!(ask(&[("method", text("removeFile")), ("file", text("/usr/share/fonts/../../../etc/passwd"))]).is_err());
        assert!(ask(&[("method", text("saveDisabled"))]).is_ok() && ask(&[]).is_err());
        assert_eq!(ask(&[("method", text("format"))]), Err(Failure(UNSUPPORTED, None)));
        // Root needs nobody to ask.
        assert!(ask(&[("method", text("install")), ("file", text("/a.ttf")), ("name", text("a.ttf")), ("destFolder", text("/usr/local/share/fonts/a/"))]).is_err());
    }

    #[test]
    fn wishes() {
        let one = |inside: &str| wish(&format!("<family name=\"A &lt;b&gt;\">{inside}</family>"));
        let fine = one(" <font weight=\"80\" width=\"x\" slant=\"0\" langs=\"te,en,xx\" path=\"/usr/share/fonts/a.ttf\" foundry=\"f\"/>\n").unwrap();
        assert_eq!((&*fine.family, fine.look, fine.places.len()), ("A <b>", [80, 255, 0], 1));
        assert_eq!(fine.style.scripts.into_iter().collect::<Vec<_>>(), ["Qt-Telugu", "en", "te"]);
        assert_eq!(one("<font><file path='/usr/share/fonts/a' face='2'/><file path='/usr/share/fonts/a' face='3'/><file path='/usr/share/fonts/a' face='3'/></font>").unwrap().style.files.len(), 2);
        for inside in ["", "<font/>", "<font path=''/>", "<font path='/etc/passwd'/>", "<font><file path='/usr/share/fonts/a'/><file path='/etc/passwd'/></font>", "<font path='/usr/share/fonts/a'/><font path='/usr/share/fonts/b'/>", "<font path='/usr/share/fonts/a' foundry='&#x9;'/>", "<font path='/usr/share/fonts/a'>"] {
            assert!(one(inside).is_none(), "{inside}");
        }
        assert!(wish("<family><font path='/usr/share/fonts/a'/></family>").is_none() && wish("").is_none());
        let deep = 300_000;
        assert!(wish(&format!("{}{}", "<a>".repeat(deep), "</a>".repeat(deep))).is_none());
        assert!(wish("<!DOCTYPE a [<!ENTITY b 'c'>]><family name='&b;'><font path='/usr/share/fonts/a'/></family>").is_none());
    }

    #[test]
    fn lists() {
        let list = "<disabledfonts>\n  <font family=\"A &lt;&quot;&amp;ä🔋>]]&gt;\" weight=\"80\" width=\"100\" slant=\"0\" langs=\"en,ru\" path=\"/usr/share/fonts/.a.ttf\" foundry=\"f\"/>\n  <font family=\"B\" scalable=\"false\" >\n   <file path=\"/usr/share/fonts/.b\"/>\n   <file path=\"/usr/share/fonts/.c\" face=\"2\"/>\n  </font>\n</disabledfonts>\n";
        assert_eq!(Hidden::read(list).written(), list);
        // Not hidden, or twice, or nobody knows what it is
        let odd = "<disabledfonts><font family=\"B\"><file path=\"/a/.b\"/><file path=\"/a/b\"/></font><font name=\"B\" path=\"/a/.b\" face=\"1\"/><font path=\"/a/.c\"/><font family=\"C\"/><other family=\"D\" path=\"/a/.d\"/></disabledfonts>";
        assert_eq!(Hidden::read(odd).written(), "<disabledfonts>\n  <font family=\"B\" path=\"/a/.b\"/>\n</disabledfonts>\n");
        assert_eq!((Hidden::read(""), Hidden::read("<disabledfonts>")), (Hidden::default(), Hidden::default()));
        assert_eq!(Hidden::default().written(), "<disabledfonts>\n</disabledfonts>\n");
    }
}
