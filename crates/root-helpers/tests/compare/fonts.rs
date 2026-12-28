// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The program that puts fonts into the system's folders.
//!
//! Different on purpose:
//! - Only files in the system's two folders for fonts, and only new ones where the page puts them. KDE's takes any path: it
//!   copies, moves, renames and removes every file on the computer for whoever has the password for "fonts", for five minutes
//!   (`nothing_else`).
//! - Files of people are read, written and removed with the rights of the one who asks. KDE's does it with root's, follows
//!   their links, and gives files to the user that the program names (`nothing_else`, `links`).
//! - Nobody looks into a font with root's rights. KDE's runs `fc-cache` for that. With ours, the first program that needs the
//!   font does it, with its own rights, and all others find it, too (`programs_find_them`).
//! - KDE's writes `00kde.conf` as soon as anybody says anything to it. fontconfig knows the folder without it.
//! - KDE's calls `fontinst_x11` for folders with a `fonts.dir`. Only X11's own fonts have needed that.
//! - The list of hidden fonts is written at once, and not when the page asks for that later. Fonts that are gone go from it
//!   at once, too, and not when the helper starts the next time.
//! - What doesn't work leaves no new folder behind.
//! - The rest is in `mistakes_in_kdes`.
use super::*;
use zbus::zvariant::Structure;

/// /etc, where new fonts go, where the system's are, and what fontconfig remembers
pub const KIND: Kind = Kind("org.kde.fontinst", "fontinst_helper", "fonts", &["/etc"], &["/usr/local/share", "/usr/share/fonts", "/var/cache/fontconfig"]);

const NEW: &str = "/usr/local/share/fonts";
const OLD: &str = "/usr/share/fonts";
const OWN: &str = "HOME/.local/share/fonts";

/// A side, and the bus as anna's programs see it. It asks the kernel who comes.
struct Desk {
    side: Side,
    bus: Connection,
    helper: Option<Running>,
}

fn give(path: &Path, to: u32) -> Result<()> {
    if path.is_dir() && !path.is_symlink() {
        for inside in fs::read_dir(path)? {
            give(&inside?.path(), to)?;
        }
    }
    Ok(rustix::fs::chownat(rustix::fs::CWD, path, Some(Uid::from_raw(to)), Some(Gid::from_raw(to)), rustix::fs::AtFlags::SYMLINK_NOFOLLOW)?)
}

impl Desk {
    fn new(who: usize) -> Result<Self> {
        let side = Side::new(who, KIND)?;
        let fonts = side.world.folder.join("home/.local/share/fonts");
        fs::create_dir_all(fonts)?;
        give(&side.world.folder.join("home"), ANNA)?;
        let address = side.world.system.address.split([',', ';']).next().and_then(|a| a.strip_prefix("unix:path=")).context("no bus")?;
        // zbus itself would connect in another thread, which has other rights.
        let bus = as_anna(|| Ok(connection::Builder::async_io_unix_stream(std::os::unix::net::UnixStream::connect(address)?).method_timeout(Duration::from_secs(15)).build()?))?;
        let helper = Some(side.start()?);
        Ok(Self { side, bus, helper })
    }

    /// Its helper from the start. That one sees what is mounted by now.
    fn again(&mut self) -> Result<()> {
        self.helper = None;
        let names = DBusProxy::new(&self.side.bus)?;
        until("the old one is gone", || (!names.name_has_owner(KIND.0.try_into().ok()?).ok()?).then_some(()))?;
        self.helper = Some(self.side.start()?);
        Ok(())
    }

    fn both() -> Result<[Self; 2]> { Ok([Self::new(0)?, Self::new(1)?]) }

    /// Where something is that both sides have
    fn place(&self, path: &str) -> PathBuf {
        let inside = |folder: PathBuf, rest: &str| folder.join(rest.trim_start_matches('/'));
        [("/etc", 0), ("/usr/local/share", 1), (OLD, 2)].iter().find_map(|(top, i)| Some(inside(self.side.own(*i), path.strip_prefix(top)?))).unwrap_or_else(|| self.home(path).into())
    }

    fn home(&self, text: &str) -> String { text.replace("HOME", &self.side.world.folder.join("home").display().to_string()) }

    fn write(&self, path: &str, text: &str, owner: u32, mode: u32) -> Result<()> {
        let file = self.place(path);
        let folder = file.parent().context("no folder")?;
        if !folder.exists() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&file, text)?;
        fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(mode))?;
        give(&file, owner)
    }

    fn call(&self, method: &str, arguments: &[(String, Argument)]) -> Result<Reply> {
        let mut all = vec![with("method", text(method))];
        all.extend(arguments.iter().map(|(name, value)| (name.clone(), match value {
            Argument::Text(t) => Argument::Text(self.home(t)),
            Argument::List(list) => Argument::List(list.iter().map(|t| self.home(t)).collect()),
            other => other.clone(),
        })));
        self.side.call_with(&self.bus, "org.kde.fontinst.manage", &HashMap::new(), &pack(&all)).with_context(|| format!("{} {all:?}: {}", WHO[self.side.who], self.side.world.read("log").unwrap_or_default()))
    }

    /// Everything there is. KDE's writes a file of its own, and lists have no order there.
    fn look(&self) -> Result<BTreeMap<String, String>> {
        let mut all = BTreeMap::new();
        for (i, top) in ["/etc", "/usr/local/share", OLD].into_iter().enumerate() {
            all.extend(tree(&self.side.own(i))?.into_iter().map(|(name, what)| (format!("{top}/{name}"), what)));
        }
        all.extend(tree(&self.side.world.folder.join("home"))?.into_iter().map(|(name, what)| (format!("HOME/{name}"), what)));
        all.remove("/etc/fonts/conf.d/00kde.conf");
        if all.contains_key(LIST) {
            all.insert(LIST.into(), self.hidden()?.join("\n"));
        }
        Ok(all)
    }

    /// Whether the list has a font that isn't there
    fn has_lost_ones(&self) -> Result<bool> {
        Ok(self.hidden()?.iter().flat_map(|font| font.split("path=\"").skip(1)).filter_map(|p| p.split('"').next()).any(|p| !self.place(&p.replace("&amp;", "&")).exists()))
    }

    fn hidden(&self) -> Result<Vec<String>> {
        let text = fs::read_to_string(self.place(LIST)).unwrap_or_default();
        let mut fonts: Vec<String> = text.replace("\n   <file", " <file").replace("\n  </font>", "").lines().filter(|l| l.contains("path=")).map(|l| {
            let mut files: Vec<_> = l.split(" <file").collect();
            files[1..].sort_unstable();
            files.join(" <file")
        }).collect();
        fonts.sort();
        Ok(fonts)
    }
}

const LIST: &str = "/etc/fonts/disabledfonts.xml";

fn text(text: &str) -> Argument { Argument::Text(text.into()) }

fn list(all: &[&str]) -> Argument { Argument::List(all.iter().map(|t| (*t).into()).collect()) }

fn install(file: &str, letter: &str, name: &str) -> Arguments {
    vec![with("file", text(file)), with("name", text(name)), with("destFolder", text(&format!("{NEW}/{letter}/"))), with("createAfm", Argument::Yes(true)), with("type", Argument::Number(2))]
}

fn moving(files: &[&str], is_in: bool, to: &str) -> Arguments {
    vec![with("files", list(files)), with("toSystem", Argument::Yes(is_in)), with("dest", text(to)), with("uid", Argument::Whole(ANNA)), with("gid", Argument::Whole(ANNA))]
}

/// A font as the page sends it
fn font(family: &str, look: &str, files: &[(&str, i32)]) -> Argument {
    let inside: Vec<_> = files.iter().map(|(f, face)| (f.replace('&', "&amp;"), face)).map(|(f, face)| format!("path=\"{f}\" foundry=\"f&amp;o\"{}", if *face > 0 { format!(" face=\"{face}\"") } else { String::new() })).collect();
    let fonts = match &inside[..] {
        [one] => format!("  <font {look} {one}/>\n"),
        all => format!("  <font {look} >\n{}  </font>\n", all.iter().map(|f| format!("   <file {f}/>\n")).collect::<String>()),
    };
    text(&format!(" <family name=\"{family}\">\n{fonts} </family>\n"))
}

fn toggle(font: Argument, is_shown: bool) -> Arguments { vec![with("xml", font), with("enable", Argument::Yes(is_shown))] }

/// New folders without anything in them, after something that hasn't worked
fn without_empty(mut all: BTreeMap<String, String>) -> BTreeMap<String, String> {
    loop {
        let names: Vec<_> = all.keys().cloned().collect();
        all.retain(|name, what| !what.ends_with("\"folder\"") || !name.contains("/fonts/") && name != NEW || names.iter().any(|n| n.strip_prefix(&**name).is_some_and(|r| r.starts_with('/'))));
        if all.len() == names.len() {
            return all;
        }
    }
}

/// Files in this folder, as the page would find them. Those that belong to another one aren't fonts.
fn fonts_in(all: &BTreeMap<String, String>, top: &str) -> Vec<String> {
    all.iter().filter(|(name, what)| name.strip_prefix(top).is_some_and(|r| r.starts_with('/')) && !what.ends_with("\"folder\"") && ![".afm", ".AFM", ".pfm"].iter().any(|e| name.ends_with(e))).map(|(n, _)| n.clone()).collect()
}

/// A font, and the names that files with its sizes can have
fn with_sizes(font: &str) -> impl Iterator<Item = String> {
    let stem = font.rsplit_once('.').map_or(font, |f| f.0).to_owned();
    [font.to_owned()].into_iter().chain([".afm", ".AFM", ".pfm"].map(|e| format!("{stem}{e}")))
}

#[test]
#[ignore = "needs KDE's program"]
fn same_files() -> Result<()> {
    let mut desks = Desk::both()?;
    let mut again = 0;
    let mut r = Random(20_261_228);
    let mut worked = BTreeMap::<&str, [u32; 2]>::new();
    let mut fonts: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut made = 0;
    let endings = ["ttf", "TTF", "otf", "pfb", "PFA", "pcf.gz"];
    for round in 0..700 {
        let all = desks[1].look()?;
        // Something new every few rounds, for everybody or only for anna
        if r.below(3) == 0 {
            made += 1;
            let ending = r.one(&endings);
            let stem = format!("{}{made}{}", r.one(&["Sans", "sans", "ä b", "x&y", "A-b"]), r.one(&["", ".v2"]));
            let inside = r.one(&["a", "s", "deep/er"]);
            let (top, owner) = r.one(&[(format!("{OWN}/{inside}"), ANNA), (OLD.into(), 0), (format!("{OLD}/TTF"), 0), (format!("{NEW}/s"), 0), ("HOME".into(), ANNA)]);
            let mode = r.one(&[0o644, 0o600, 0o755]);
            let mut files = vec![format!("{top}/{stem}.{ending}")];
            // Only names that both sides keep when they move
            if ending.to_lowercase().starts_with("pf") && !stem.contains(['-', ' ']) {
                files.extend([".afm", ".AFM", ".pfm"].iter().filter(|_| r.below(2) == 0).map(|e| format!("{top}/{stem}{e}")));
            }
            for desk in &desks {
                for file in &files {
                    desk.write(file, &format!("{made} {file}"), owner, mode)?;
                }
                if owner == ANNA {
                    give(&desk.side.world.folder.join("home"), ANNA)?;
                }
            }
            continue;
        }
        let (own, system) = (fonts_in(&all, "HOME"), [fonts_in(&all, NEW), fonts_in(&all, OLD)].concat());
        let some = |r: &mut Random, of: &[String]| -> Vec<String> {
            let count = r.one(&[1, 1, 1, 2, 3]);
            let mut files: Vec<_> = (0..count).map(|_| if of.is_empty() || r.below(25) == 0 { format!("{OLD}/missing.ttf") } else { r.one(of) }).collect();
            files.sort();
            files.dedup();
            files
        };
        let texts = |files: &[String]| Argument::List(files.to_vec());
        let is_hidden = |f: &String| f.rsplit('/').next().is_some_and(|n| n.starts_with('.'));
        let (method, arguments) = match r.below(12) {
            0..=2 => {
                let file = if own.is_empty() || r.below(12) == 0 { "HOME/missing.ttf".into() } else { r.one(&own) };
                let name = file.rsplit('/').next().unwrap_or_default().trim_start_matches('.').replace(['-', ' '], "_");
                let letter = name.chars().next().map(|c| c.to_lowercase().to_string()).unwrap_or_default();
                ("install", install(&file, &letter, &name))
            }
            3 => ("uninstall", vec![with("files", texts(&some(&mut r, &system)))]),
            4 => ("removeFile", vec![with("file", text(&some(&mut r, &system)[0]))]),
            5 | 6 => {
                let is_in = r.below(2) == 0;
                let files = some(&mut r, if is_in { &own } else { &system });
                ("move", moving(&files.iter().map(|f| &**f).collect::<Vec<_>>(), is_in, if is_in { "/usr/local/share/fonts/" } else { "HOME/.local/share/fonts/" }))
            }
            7..=9 => {
                // A font that is hidden already keeps its name.
                let hidden: Vec<_> = system.iter().filter(|f| is_hidden(f)).cloned().collect();
                let shown: Vec<_> = system.iter().filter(|f| !is_hidden(f)).cloned().collect();
                let is_shown = !hidden.is_empty() && r.below(2) == 0;
                let files = if is_shown { vec![r.one(&hidden)] } else { some(&mut r, &shown) };
                let known = fonts.get(&files[0]).cloned().filter(|_| is_shown);
                let (family, look) = known.unwrap_or_else(|| {
                    let look = r.one(&["weight=\"80\" width=\"100\" slant=\"0\" langs=\"en,te,zh-cn\"", "weight=\"200\" slant=\"100\"", "scalable=\"false\" weight=\"x\" langs=\"klingon\"", "weight=\"300\" width=\"-1\""]);
                    (format!("{} &lt;{round}&quot;", r.one(&["Sans", "Grün &amp; Ä", "字>]]>"])), look.into())
                });
                for file in &files {
                    let (folder, name) = file.rsplit_once('/').unwrap_or_default();
                    fonts.insert(format!("{folder}/.{name}"), (family.clone(), look.clone()));
                }
                ("toggle", toggle(font(&family, &look, &files.iter().map(|f| (&**f, i32::from(r.below(4) == 0))).collect::<Vec<_>>()), is_shown))
            }
            10 => (r.one(&["saveDisabled", "reconfigure"]), Vec::new()),
            _ => ("nonsense", Vec::new()),
        };
        let replies = desks.iter().map(|d| {
            let reply = d.call(method, &arguments)?;
            // As the page does it, a moment later.
            d.call("saveDisabled", &[])?;
            Ok((reply.error, reply.from))
        }).collect::<Result<Vec<_>>>()?;
        ensure!(replies[0] == replies[1], "{round}: {method} {arguments:?}: {replies:?}\n{:?}", desks[1].side.world.read("log"));
        let has_worked = replies[0].0 == 0;
        worked.entry(method).or_default()[usize::from(has_worked)] += 1;
        // KDE's keeps fonts in its list that are gone, until it starts again.
        if desks[0].has_lost_ones()? {
            again += 1;
            desks[0].again()?;
        }
        let now = desks[1].look()?;
        let [kde, own] = [desks[0].look()?, now.clone()].map(without_empty);
        // When something fails, KDE's has changed the rights of some files, by chance.
        let without_rights = |all: &BTreeMap<String, String>| all.iter().map(|(n, what)| (n.clone(), what.split_once(' ').filter(|_| !has_worked).map_or(&**what, |w| w.1).to_owned())).collect::<BTreeMap<_, _>>();
        let different = differences(&without_rights(&kde), &without_rights(&own));
        ensure!(different.is_empty(), "{round}: {method} {arguments:?} {replies:?}: {different:#?}");
        if !has_worked {
            // KDE's leaves new folders behind. Ours only does that in somebody's home.
            let same = [differences(&without_empty(all.clone()), &own), differences(&all, &now).into_iter().filter(|d| !d.starts_with("HOME")).collect()].concat();
            ensure!(same.iter().all(|d| d.starts_with(LIST)), "{round}: {method} {arguments:?} hasn't worked, but {same:#?}");
            for name in fonts_in(&own, "HOME").iter().chain(&fonts_in(&own, NEW)).chain(&fonts_in(&own, OLD)) {
                for file in with_sizes(name).filter(|f| own.contains_key(f)) {
                    fs::set_permissions(desks[0].place(&file), desks[1].place(&file).metadata()?.permissions())?;
                }
            }
        }
        let questions: Vec<_> = desks.iter().map(|d| d.side.asked().len()).collect();
        ensure!(questions[0] == questions[1] || (questions[1] < questions[0] && !has_worked), "{method} {arguments:?}: {questions:?}");
    }
    println!("{made} new fonts, and 0 differences. Failed and worked: {worked:?}, {} fonts are hidden. KDE's list had fonts that are gone {again} times.", desks[1].hidden()?.len());
    ensure!(worked.iter().all(|(m, [_, fine])| *m == "nonsense" || *fine > 5) && worked["move"][0] > 3 && worked["install"][0] > 3, "too little has happened");
    Ok(())
}

/// What a program gets that has a yes for fonts, and wants something else.
#[test]
#[ignore = "needs KDE's program"]
fn nothing_else() -> Result<()> {
    const SECRET: &str = "root:secret";
    let evil = "HOME/evil";
    let one = |path: &'static str| vec![with("files", list(&[path]))];
    let cases: Vec<(&str, &str, Arguments, &str, Option<&str>)> = vec![
        ("reads a file that only root can read", "install", install("/etc/secret", "s", "s.ttf"), "/usr/local/share/fonts/s/s.ttf", Some(SECRET)),
        ("reads a file of ben", "install", install("/etc/of-ben", "s", "b.ttf"), "/usr/local/share/fonts/s/b.ttf", Some("ben's")),
        ("writes a script that everybody runs", "install", vec![with("file", text(evil)), with("name", text("evil.sh")), with("destFolder", text("/etc/profile.d/"))], "/etc/profile.d/evil.sh", Some("evil")),
        ("writes it with dots", "install", vec![with("file", text(evil)), with("name", text("evil.sh")), with("destFolder", text("/usr/local/share/fonts/../../../../etc/profile.d/"))], "", None),
        ("writes it with a name", "install", vec![with("file", text(evil)), with("name", text("../../evil")), with("destFolder", text("/usr/local/share/fonts/e/"))], "", None),
        ("writes next to the fonts of a package", "install", vec![with("file", text(evil)), with("name", text("evil.ttf")), with("destFolder", text("/usr/share/fonts/"))], "/usr/share/fonts/evil.ttf", Some("evil")),
        ("hides what it puts there", "install", vec![with("file", text(evil)), with("name", text(".evil")), with("destFolder", text("/usr/local/share/fonts/e/"))], "/usr/local/share/fonts/e/.evil", Some("evil")),
        ("removes any file", "uninstall", one("/etc/passwd"), "/etc/passwd", None),
        ("removes a file of ben", "removeFile", vec![with("file", text("/etc/of-ben"))], "/etc/of-ben", None),
        ("removes it with dots", "removeFile", vec![with("file", text("/usr/share/fonts/../../../etc/of-ben"))], "", None),
        ("gets a file that only root can read", "move", moving(&["/etc/secret"], false, "HOME/new/"), "HOME/new/s/secret", Some(SECRET)),
        ("gives root a job", "move", moving(&[evil], true, "/etc/cron.d/"), "/etc/cron.d/e/evil", Some("evil")),
        ("moves a file of ben", "move", moving(&["/etc/of-ben"], true, "/usr/local/share/fonts/"), "/usr/local/share/fonts/o/of_ben", Some("ben's")),
        ("moves a file, and one that isn't there", "move", moving(&[evil, "HOME/missing"], true, "/usr/local/share/fonts/"), "", None),
        ("hides any file", "toggle", toggle(font("a", "weight=\"80\"", &[("/etc/sudoers", 0)]), false), "/etc/.sudoers", Some("rules")),
        ("shows any file", "toggle", toggle(font("a", "weight=\"80\"", &[("/etc/.pwd.lock", 0)]), true), "", None),
        ("one font, and any file", "uninstall", vec![with("files", list(&["/usr/share/fonts/fine.ttf", "/etc/group"]))], "/etc/group", None),
    ];
    let mut successes = 0;
    for (what, method, arguments, place, content) in cases {
        for who in [0, 1] {
            let desk = Desk::new(who)?;
            for (path, words, owner, mode) in [("/etc/secret", SECRET, 0, 0o600), ("/etc/of-ben", "ben's", BEN, 0o600), ("/etc/sudoers", "rules", 0, 0o440), (evil, "evil", ANNA, 0o644), ("/usr/share/fonts/fine.ttf", "fine", 0, 0o644)] {
                desk.write(path, words, owner, mode)?;
            }
            let before = desk.look()?;
            let reply = desk.call(method, &arguments)?;
            let different = differences(&before, &desk.look()?);
            if who == 0 {
                let there = fs::read_to_string(desk.place(place)).ok();
                let is_done = !place.is_empty() && reply.is_fine() && there.as_deref() == content;
                ensure!(is_done || place.is_empty(), "KDE's no longer {what}: {reply:?} {there:?}");
                if is_done && content.is_some() {
                    ensure!(desk.place(place).metadata()?.mode() & 0o004 != 0, "{what}: nobody can read it");
                }
                successes += u32::from(reply.is_fine());
                println!("KDE's {what}: {:?}", differences(&before, &desk.look()?).iter().map(|d| d.chars().take(150).collect::<String>()).collect::<Vec<_>>());
            } else {
                ensure!(!reply.is_fine() && different.is_empty(), "ours {what}: {reply:?} {different:?}");
                let asked = desk.side.asked().len();
                // Only the kernel knows what anna may read.
                ensure!(asked == usize::from(["reads a file", "moves a file"].iter().any(|w| what.starts_with(w))), "{what}: {asked} questions");
            }
        }
    }
    println!("KDE's has done {successes} of them, ours none.");
    Ok(())
}

/// Links that anna has in her own folders, and links in the system's folders.
#[test]
#[ignore = "needs KDE's program"]
fn links() -> Result<()> {
    let link = |desk: &Desk, to: &str, at: &str| -> Result<()> {
        let at = desk.place(at);
        fs::create_dir_all(at.parent().context("no folder")?)?;
        std::os::unix::fs::symlink(to, &at)?;
        rustix::fs::chownat(rustix::fs::CWD, &at, Some(Uid::from_raw(ANNA)), None, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)?;
        Ok(())
    };
    let mut told = Vec::new();
    for who in [0, 1] {
        let desk = Desk::new(who)?;
        for (path, owner) in [("/etc/secret", 0), ("/etc/other", 0), ("/usr/share/fonts/a.ttf", 0), ("/usr/share/fonts/b.ttf", 0)] {
            desk.write(path, path, owner, 0o600)?;
        }
        // Her font is a link to a secret.
        link(&desk, "/etc/secret", "HOME/link.ttf")?;
        let first = desk.call("move", &moving(&["HOME/link.ttf"], true, "/usr/local/share/fonts/"))?;
        // In one file system, the link moves, and what it leads to gets new rights. Between two, that is copied.
        let new = desk.place("/usr/local/share/fonts/l/link.ttf");
        let is_known = new.metadata().is_ok_and(|m| m.mode() & 0o004 != 0) && fs::read_to_string(&new)? == "/etc/secret";
        // Her folder is a link to one of root's.
        link(&desk, "/etc/profile.d", "HOME/.local/share/fonts/a")?;
        let second = desk.call("move", &moving(&["/usr/share/fonts/a.ttf"], false, "HOME/.local/share/fonts/"))?;
        let is_there = desk.place("/etc/profile.d/a.ttf").exists();
        // A font of the system is a link.
        link(&desk, "/etc/other", "/usr/share/fonts/c.ttf")?;
        let third = desk.call("toggle", &toggle(font("c", "weight=\"80\"", &[("/usr/share/fonts/c.ttf", 0)]), false))?;
        let others = desk.place("/etc/other").metadata()?.mode() & 0o777;
        let fourth = desk.call("move", &moving(&["/usr/share/fonts/.c.ttf"], false, "HOME/.local/share/fonts/"))?;
        // And one of them leads to a folder.
        link(&desk, "/etc", "/usr/share/fonts/etc")?;
        let fifth = desk.call("removeFile", &[with("file", text("/usr/share/fonts/etc/other"))])?;
        told.push(([first, second, third, fourth, fifth].map(|r| r.error), is_known, is_there, others, desk.place("/etc/other").exists(), fs::read_link(desk.place("/usr/share/fonts/.c.ttf"))?));
        ensure!(desk.place("/usr/share/fonts/a.ttf").exists() == (who == 1), "a.ttf");
    }
    let link = PathBuf::from("/etc/other");
    ensure!(told[0] == ([0, 0, 0, 108, 0], true, true, 0o644, false, link.clone()), "KDE's: {:?}", told[0]);
    ensure!(told[1] == ([116, 116, 0, 108, 116], false, false, 0o600, true, link), "ours: {:?}", told[1]);
    println!("KDE's lets everybody read what a link leads to, and writes into /etc for anna.");
    Ok(())
}

/// What KDE's program does wrong with real fonts, too
#[test]
#[ignore = "needs KDE's program"]
fn mistakes_in_kdes() -> Result<()> {
    let [kde, own] = Desk::both()?;
    let both = [&kde, &own];
    let write = |path: &str, owner: u32| -> Result<()> { both.iter().try_for_each(|d| d.write(path, path, owner, 0o644)) };
    let call = |method: &str, arguments: &[(String, Argument)]| -> Result<[i32; 2]> { Ok([kde.call(method, arguments)?.error, own.call(method, arguments)?.error]) };
    let has = |path: &str| both.map(|d| d.place(path).exists());
    // One file with two fonts of the same family can't be hidden, because KDE's wants to rename it twice.
    let collection = "/usr/share/fonts/two.ttc";
    write(collection, 0)?;
    let two = font("Two", "weight=\"80\"", &[(collection, 2), (collection, 3)]);
    ensure!(call("toggle", &toggle(two, false))? == [116, 0] && has("/usr/share/fonts/.two.ttc") == [false, true], "two in one");
    call("saveDisabled", &[])?;
    ensure!(kde.hidden()?.is_empty() && own.hidden()?.len() == 1 && own.hidden()?[0].matches("path=").count() == 2, "{:?}", own.hidden()?);
    // The second file of a font is hidden, and the list forgets the first one: nobody can show it again.
    write("/usr/share/fonts/.first.ttf", 0)?;
    write("/usr/share/fonts/second.ttf", 0)?;
    let files = font("First", "weight=\"80\"", &[("/usr/share/fonts/.first.ttf", 0), ("/usr/share/fonts/second.ttf", 0)]);
    ensure!(call("toggle", &toggle(files, false))? == [0, 0], "second");
    call("saveDisabled", &[])?;
    ensure!([&kde, &own].map(|d| d.hidden().is_ok_and(|l| l.iter().any(|f| f.contains(".first.ttf")))) == [false, true], "{:?} {:?}", kde.hidden()?, own.hidden()?);
    // The sizes of an old font keep a name that no longer fits.
    write("HOME/A-b.pfb", ANNA)?;
    write("HOME/A-b.afm", ANNA)?;
    ensure!(call("move", &moving(&["HOME/A-b.pfb"], true, "/usr/local/share/fonts/"))? == [0, 0], "sizes");
    ensure!(has("/usr/local/share/fonts/a/A_b.pfb") == [true, true] && has("/usr/local/share/fonts/a/A_b.afm") == [false, true] && has("/usr/local/share/fonts/a/A-b.afm") == [true, false], "sizes");
    // Somebody's first own font makes a folder that is root's, so there can't be a second one.
    write("/usr/share/fonts/move.ttf", 0)?;
    ensure!(call("move", &moving(&["/usr/share/fonts/move.ttf"], false, "HOME/first/fonts/"))? == [0, 0], "first");
    let owners = both.map(|d| d.place("HOME/first/fonts").metadata().map(|m| m.uid()).unwrap_or(9));
    ensure!(owners == [0, ANNA] && both.map(|d| d.place("HOME/first/fonts/m/move.ttf").metadata().map(|m| m.uid()).unwrap_or(9)) == [ANNA, ANNA], "{owners:?}");
    // Names with letters that need two places in Qt's texts make a list that nobody can read any more.
    write("/usr/share/fonts/smile.ttf", 0)?;
    let smile = font("Smile 😀", "weight=\"80\"", &[("/usr/share/fonts/smile.ttf", 0)]);
    ensure!(call("toggle", &toggle(smile, false))? == [0, 0], "smile");
    call("saveDisabled", &[])?;
    let lists = both.map(|d| fs::read_to_string(d.place(LIST)).unwrap_or_default());
    ensure!(lists[0].contains("&#xd83d;") && lists[1].contains("Smile 😀"), "{lists:?}");
    // One that somebody has opened before can still be changed when it is a font for everybody, if both places are in one
    // file system. Here, this folder is.
    write("/usr/local/share/anna/open.ttf", ANNA)?;
    for desk in both {
        give(&desk.place("/usr/local/share/anna"), ANNA)?;
    }
    let open = both.map(|d| fs::File::options().append(true).open(d.place("/usr/local/share/anna/open.ttf")));
    ensure!(call("move", &moving(&["/usr/local/share/anna/open.ttf"], true, "/usr/local/share/fonts/"))? == [0, 0], "open");
    for file in open {
        std::io::Write::write_all(&mut file?, b"evil")?;
    }
    let changed = both.map(|d| fs::read_to_string(d.place("/usr/local/share/fonts/o/open.ttf")).is_ok_and(|t| t.contains("evil")));
    ensure!(changed == [true, false], "{changed:?}");
    println!("KDE's: two in one file, a hidden one forgotten, sizes lost, root's folder in the home, a broken list, a font that its old owner can change");
    Ok(())
}

/// Reading or writing that never ends
#[test]
#[ignore = "takes long"]
fn files_that_never_end() -> Result<()> {
    let mut desk = Desk::new(1)?;
    let endless = login::Endless::new(desk.side.world.folder.join("endless"), false)?;
    desk.again()?;
    let path = desk.side.world.folder.join("endless").display().to_string();
    let start = Instant::now();
    let ears = &mut ears(&desk.bus)?;
    let all = [vec![with("method", text("install"))], install(&path, "e", "endless.ttf")].concat();
    // Nobody waits that long for an answer, but the signal comes.
    let _ = desk.side.call_with(&desk.bus, "org.kde.fontinst.manage", &HashMap::new(), &pack(&all));
    let heard = until_done(&desk.bus, ears, Duration::from_secs(110))?;
    let time = start.elapsed().as_secs();
    ensure!(Reply::read(&heard)?.error == 116 && (89..100).contains(&time), "{time} {:?}", Reply::read(&heard));
    ensure!(!desk.place("/usr/local/share/fonts/e").exists(), "half of it is there");
    desk.write("HOME/fine.ttf", "fine", ANNA, 0o644)?;
    ensure!(desk.call("install", &install("HOME/fine.ttf", "f", "fine.ttf"))?.is_fine(), "nobody else gets anything");
    // A pipe that nobody writes into, and a device that never ends
    let pipe = desk.place("HOME/pipe.ttf");
    rustix::fs::mknodat(rustix::fs::CWD, &pipe, rustix::fs::FileType::Fifo, rustix::fs::Mode::from_raw_mode(0o666), 0)?;
    for file in ["HOME/pipe.ttf", "/dev/zero", "/proc/self/mem", "HOME", "HOME/missing"] {
        let start = Instant::now();
        let reply = desk.call("install", &install(file, "p", "pipe.ttf"))?;
        ensure!(reply.error == 116 && start.elapsed() < Duration::from_secs(5) && !desk.place("/usr/local/share/fonts/p").exists(), "{file}: {reply:?}");
    }
    drop(endless);
    Ok(())
}

/// The last signal about an action
fn until_done(bus: &Connection, ears: &mut MessageIterator, limit: Duration) -> Result<Vec<u8>> {
    let start = Instant::now();
    loop {
        if let Some((_, _, blob)) = heard(bus, ears)?.into_iter().find(|(kind, ..)| *kind == 1) {
            return Ok(blob);
        }
        ensure!(start.elapsed() < limit, "no end");
        thread::sleep(Duration::from_millis(200));
    }
}

/// Real fonts, in anna's home
fn real_fonts(desk: &Desk) -> Result<Vec<String>> {
    ["AdwaitaSans-Regular.ttf", "AdwaitaMono-Bold.ttf", "AdwaitaMono-Italic.ttf"].into_iter().map(|name| {
        let to = format!("HOME/{name}");
        fs::copy(format!("/usr/share/fonts/Adwaita/{name}"), desk.place(&to))?;
        give(&desk.place(&to), ANNA)?;
        Ok(to)
    }).collect()
}

/// A program of anna, among the fonts of this side
fn program_of_anna(desk: &Desk, program: &str) -> Command {
    let mut command = desk.side.command(&format!("setpriv --reuid {ANNA} --regid {ANNA} --clear-groups {program}"));
    command.env_remove("LD_PRELOAD").env_remove("XDG_CONFIG_HOME").env_remove("XDG_CONFIG_DIRS");
    command
}

/// The fonts that programs find, and how long that takes
fn found(desk: &Desk) -> Result<(Vec<String>, Duration)> {
    let start = Instant::now();
    let out = program_of_anna(desk, "timeout 60 fc-list").args(["--format", "%{file} %{family} %{style[0]}\n"]).output()?;
    let mut all: Vec<_> = String::from_utf8_lossy(&out.stdout).replace(&desk.home("HOME"), "HOME").lines().map(str::to_owned).collect();
    all.sort();
    Ok((all, start.elapsed()))
}

/// fontconfig only counts whole seconds. What changes in the one where it has looked, it doesn't notice.
fn next_second() { thread::sleep(Duration::from_millis(1100)) }

#[test]
#[ignore = "needs KDE's program"]
fn programs_find_them() -> Result<()> {
    let desks = Desk::both()?;
    for desk in &desks {
        for file in real_fonts(desk)? {
            let name = file.trim_start_matches("HOME/").replace('-', "_");
            ensure!(desk.call("install", &install(&file, "a", &name))?.is_fine(), "{file}");
        }
        desk.call("reconfigure", &[])?;
        desk.write("/usr/share/fonts/broken.ttf", "\0\u{1}\0\0 no font", 0, 0o644)?;
    }
    let [kde, own] = [found(&desks[0])?, found(&desks[1])?];
    // One of them has a dozen looks in one file.
    let files = |fonts: &[String]| fonts.iter().filter_map(|f| f.split(' ').next()).collect::<BTreeSet<_>>().len();
    ensure!(kde.0 == own.0 && files(&own.0) == 3, "{kde:?} {own:?}");
    println!("three new fonts: KDE's {:?}, ours {:?}; the next program {:?} and {:?}", kde.1, own.1, found(&desks[0])?.1, found(&desks[1])?.1);
    let remembered = |d: &Desk| fs::read_dir(d.side.own(3)).map(Iterator::count).unwrap_or(0);
    ensure!(remembered(&desks[0]) > 0 && remembered(&desks[1]) == 0, "root has read fonts");
    ensure!(!desks[1].place("/etc/fonts/conf.d/00kde.conf").exists() && desks[0].place("/etc/fonts/conf.d/00kde.conf").exists(), "the file of KDE's");
    next_second();
    let hidden = desks.iter().map(|desk| {
        let file = "/usr/local/share/fonts/a/AdwaitaMono_Bold.ttf";
        ensure!(desk.call("toggle", &toggle(font("Adwaita Mono", "weight=\"200\" width=\"100\" slant=\"0\"", &[(file, 0)]), false))?.is_fine(), "hiding");
        desk.call("reconfigure", &[])?;
        Ok(found(desk)?.0)
    }).collect::<Result<Vec<_>>>()?;
    ensure!(hidden[0] == hidden[1] && hidden[0] != kde.0, "{hidden:?}");
    // Up to some version, fontconfig left out files with a dot in front. The one of 2026 has them all.
    println!("with one of them hidden, programs find {} files with KDE's and with ours", files(&hidden[0]));
    Ok(())
}

/// What a call to KDE's program for the page leads to: its signals, and then all files
type Step = (String, Vec<String>, BTreeMap<String, String>);

/// What people do on the page
fn on_the_page(mut desk: Desk) -> Result<Vec<Step>> {
    let files = real_fonts(&desk)?;
    let errors = fs::File::create(desk.side.world.folder.join("page-log"))?;
    let _program = Running(program_of_anna(&desk, "/usr/lib/kf6/kauth/fontinst").stdin(Stdio::null()).stderr(errors).spawn()?);
    let bus = desk.side.world.session.connect()?;
    let names = DBusProxy::new(&bus)?;
    until("the program", || names.name_has_owner("org.kde.fontinst".try_into().ok()?).ok()?.then_some(()))?;
    let rule = MatchRule::builder().interface("org.kde.fontinst")?.msg_type(zbus::message::Type::Signal).build();
    let (send, receive) = std::sync::mpsc::channel();
    let signals = MessageIterator::for_match_rule(rule, &bus, Some(256))?;
    thread::spawn(move || signals.into_iter().map_while(Result::ok).try_for_each(|m| send.send(m)));
    let pid = std::process::id().cast_signed();
    let look = |weight: u32, slant: u32| (weight << 16) + (100 << 8) + slant;
    let install = |i: usize| ("install", Structure::from((desk.home(&files[i]), true, true, pid, false)));
    let bold = |method| (method, Structure::from(("Adwaita Mono", look(200, 0), true, pid, false)));
    let apply = || ("reconfigure", Structure::from((pid, false)));
    let file = "/usr/local/share/fonts/a/AdwaitaMono_Italic.ttf";
    let calls = vec![
        install(0), install(1), install(2), apply(), install(0), bold("disable"), apply(), bold("enable"), apply(),
        ("move", Structure::from(("Adwaita Mono", look(200, 0), false, pid, false))), apply(), bold("move"), apply(), bold("disable"), bold("uninstall"), apply(),
        ("removeFile", Structure::from(("Adwaita Mono", look(80, 100), file, true, pid, false))), apply(), ("uninstall", Structure::from(("Nothing", look(80, 0), true, pid, false))),
    ];
    let mut told = Vec::new();
    next_second();
    for (method, body) in calls {
        bus.call_method(Some("org.kde.fontinst"), "/FontInst", Some("org.kde.fontinst"), method, &body)?;
        let mut heard: Vec<String> = Vec::new();
        while !heard.iter().any(|h| h.starts_with("status")) {
            let message = receive.recv_timeout(Duration::from_secs(30)).with_context(|| format!("{} {method}: {heard:?} {:?} {:?}", WHO[desk.side.who], desk.side.world.read("page-log"), desk.side.world.read("log")))?;
            let body = format!("{:?}", message.body().deserialize::<Structure>()?).replace(&desk.home("HOME"), "HOME");
            // The order of files and looks in there is by chance.
            let mut words: Vec<_> = body.split(|c| " ,()[]{}".contains(c)).filter(|w| !w.is_empty()).collect();
            words.sort_unstable();
            heard.push(format!("{} {}", message.header().member().map(ToString::to_string).unwrap_or_default(), words.join(" ")));
        }
        heard.sort();
        if method == "reconfigure" && desk.side.who == 0 && desk.has_lost_ones()? {
            desk.again()?;
        }
        // What fontconfig remembers for anna isn't the page's.
        told.push((method.to_owned(), heard, without_empty(desk.look()?).into_iter().filter(|(n, _)| !n.contains("/.cache")).collect()));
        if method == "reconfigure" {
            next_second();
        }
    }
    Ok(told)
}

/// KDE's program for the page, which has no rights, with KDE's helper and with ours.
#[test]
#[ignore = "needs KDE's program"]
fn the_real_program() -> Result<()> {
    // One after the other: helpers without work end after a while.
    let [kde, own] = [on_the_page(Desk::new(0)?)?, on_the_page(Desk::new(1)?)?];
    for (one, other) in kde.iter().zip(&own) {
        // KDE's only writes its list when the page says that it's done.
        let mut different = differences(&one.2, &other.2);
        different.retain(|d| one.0 == "reconfigure" || !d.starts_with(LIST));
        ensure!(one.1 == other.1 && different.is_empty(), "{}: {:#?}\n{:#?}\n{different:#?}", one.0, one.1, other.1);
        println!("{}: {}", one.0, one.1.iter().map(|h| h.chars().take(90).collect::<String>()).collect::<Vec<_>>().join(" | "));
    }
    let has_worked = |method: &&str| own.iter().any(|(m, heard, _)| m == method && heard.iter().any(|h| h.starts_with("status 0 1 ")));
    let not_once: Vec<_> = ["install", "disable", "enable", "move", "removeFile", "uninstall"].into_iter().filter(|m| !has_worked(m)).collect();
    ensure!(not_once.is_empty(), "nothing has come of {not_once:?}");
    ensure!(kde.len() == own.len() && own.len() > 15, "{}", own.len());
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> { cost_of(KIND, "manage", &[with("method", text("reconfigure"))]) }
