// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The helper for the settings of the login screen. Each side has its own /etc and its own home of the login screen.
//!
//! Different on purpose:
//! - Only what the page offers gets into /etc/plasmalogin.conf. KDE's writes any text (`only_what_the_page_offers`).
//! - A picture that the page can't read because it is already in the home of the login screen stays there. KDE's empties it
//!   when somebody changes anything else on the page (`the_real_page`).
//! - Settings that the user doesn't have any more are gone for the login screen, too. KDE's wants that and removes nothing.
//! - Nothing has changed if something is wrong with a picture. KDE's has written the settings by then and removed the old
//!   pictures. It also takes `a..b.png` for something dangerous.
//! - Handles of anything but a file that can be read are an error, not an empty picture. If reading one never ends,
//!   that is an error after 90 seconds, and the next one can come. KDE's hangs until the disk answers or the computer is
//!   restarted (`a_file_that_never_ends`, `a_file_that_root_cannot_read`).
//! - Every file is there as a whole or not at all, and always has the same rights.
//! - Files of root in the home of the login screen stay root's. KDE's gives all of them away, because of a mistake in
//!   Plasma 6.6 that Saphirre never had.
use super::*;
use rustix::fs::chown;
use saphirre_kde::config::{Config, INSIDE};
use saphirre_login::settings::Settings;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::symlink;
use std::sync::OnceLock;

pub const KIND: Kind = Kind("org.kde.kcontrol.kcmplasmalogin", "kcmplasmalogin_authhelper", "login", &["/etc", HOME], &[]);
const HOME: &str = "/var/lib/plasmalogin";
const SHARED: [&str; 7] = ["kxkbrc", "kdeglobals", "plasmarc", "plasma-localerc", "kcminputrc", "kwinoutputconfig.json", "fontconfig/fonts.conf"];
const LOGIN: u32 = 964;

fn give(path: &Path, to: u32) -> Result<()> {
    if path.is_dir() && !path.is_symlink() {
        for inside in fs::read_dir(path)? {
            give(&inside?.path(), to)?;
        }
    }
    Ok(rustix::fs::chownat(rustix::fs::CWD, path, Some(Uid::from_raw(to)), Some(Gid::from_raw(to)), rustix::fs::AtFlags::SYMLINK_NOFOLLOW)?)
}

/// The first of the folders is /etc, the second one the home.
fn both() -> Result<[Side; 2]> { Side::both(KIND) }

/// What there is on this side: the settings, and the home of the login screen
fn look(side: &Side) -> Result<BTreeMap<String, String>> {
    let mut all = tree(&side.own(1))?;
    // The rest of /etc has to stay.
    all.extend(tree(&side.own(0))?.into_iter().map(|(name, what)| (format!("etc/{name}"), what)));
    Ok(all)
}

/// This side gets what the other one has.
fn follow(side: &Side, other: &Side) -> Result<()> {
    let script = "rm -rf \"$2\"/* \"$2\"/.[!.]*; cp -a \"$1\"/. \"$2\"/; rm -f \"$4\"; ! [ -e \"$3\" ] || cp -a \"$3\" \"$4\"";
    let file = |s: &Side| s.own(0).join("plasmalogin.conf");
    let done = Command::new("sh").args(["-c", script, "sh"]).arg(other.own(1)).arg(side.own(1)).arg(file(other)).arg(file(side)).status()?;
    ensure!(done.success(), "can't copy");
    Ok(())
}

/// What the page sends
#[derive(Clone, Debug)]
struct Task {
    action: &'static str,
    arguments: Arguments,
    /// Names, and which of our files they are
    files: Vec<(String, usize)>,
}

/// Files that somebody has: pictures of different sizes
fn pictures() -> Result<&'static [PathBuf]> {
    static ALL: OnceLock<Vec<PathBuf>> = OnceLock::new();
    if ALL.get().is_none() {
        let folder = Path::new("/run/pictures");
        fs::create_dir_all(folder)?;
        let mut r = Random(815);
        let all = [0, 1, 4095, 4096, 65_536, 300_001].into_iter().map(|size| {
            let file = folder.join(size.to_string());
            fs::write(&file, (0..size).map(|_| r.below(256) as u8).collect::<Vec<_>>())?;
            Ok(file)
        }).collect::<Result<Vec<_>>>()?;
        let _ = ALL.set(all);
    }
    ALL.get().map(|a| &**a).context("no pictures")
}

fn call(side: &Side, task: &Task) -> Result<Reply> {
    let open: Vec<File> = task.files.iter().map(|(_, i)| Ok(File::open(&pictures()?[*i])?)).collect::<Result<_>>()?;
    let files = task.files.iter().zip(&open).map(|((name, _), f)| (&**name, Fd::from(f.as_fd()))).collect();
    side.call_files(&side.bus, &KIND.action(task.action), &HashMap::new(), &pack(&task.arguments), &files).with_context(|| format!("{} {task:?}: {}", WHO[side.who], side.world.read("log").unwrap_or_default()))
}

/// The settings as the page writes them
fn settings(r: &mut Random, picture: Option<&str>) -> String {
    let mut c = Config::parse("");
    let mut maybe = |r: &mut Random, group: &str, key: &str, of: &[&str]| {
        if r.below(2) == 0 {
            c.set(group, key, &r.one(of).to_owned());
        }
    };
    for (group, user, session) in [("Autologin", "User", "Session"), ("Greeter", "PreselectedUser", "PreselectedSession")] {
        maybe(r, group, user, &["anna", "ben", ""]);
        maybe(r, group, session, &["plasma.desktop", ""]);
    }
    maybe(r, "Autologin", "Relogin", &["true", "false"]);
    maybe(r, "Greeter", "ShowClock", &["true", "false"]);
    maybe(r, "Greeter", "WallpaperPluginId", &["org.kde.color", "org.kde.potd"]);
    let group = |plugin: &str| ["Greeter", "Wallpaper", plugin, "General"].join(&INSIDE.to_string());
    maybe(r, &group("org.kde.color"), "Color", &["1,2,3", "0,0,0,128"]);
    maybe(r, &group("org.kde.image"), "FillMode", &["0", "1", "6"]);
    maybe(r, &group("org.kde.image"), "Color", &["255,255,255", "invalid"]);
    maybe(r, &group("org.kde.image"), "Blur", &["true"]);
    maybe(r, &group("org.kde.image"), "SlidePaths", &["/usr/share/wallpapers/,/home/anna/My pictures\\, all", " "]);
    if let Some(name) = picture {
        let name: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'.' { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
        c.set(&group("org.kde.image"), "Image", &format!("file://{HOME}/wallpapers/{name}{}", r.one(&["", "", "#dark"])));
    }
    String::from_utf8(c.written()).expect("text")
}

fn task(r: &mut Random) -> Task {
    let text = |t: &str| Argument::Text(t.into());
    match r.below(10) {
        0 => Task { action: "reset", arguments: Vec::new(), files: Vec::new() },
        1..=3 => {
            let some: Vec<_> = SHARED.into_iter().filter(|_| r.below(3) != 0).collect();
            let arguments = some.into_iter().map(|name| with(name, text(r.one(&["", "[General]\nColorScheme=Dark\n", "ä €\n😀 no end", "{\"a\": 1}\r\n"])))).collect();
            Task { action: "sync", arguments, files: Vec::new() }
        }
        _ => {
            let name = r.one(&["a.png", "a b.png", "ä ö.jpg", ".hidden", "Next", "50%.png", "-x"]);
            let mut names: Vec<String> = match r.below(4) {
                0 => Vec::new(),
                1 | 2 => vec![name.into()],
                _ => {
                    let sizes = ["1x1.png", "3840x2160.jpg", "ä.png"].iter().flat_map(|s| ["images", "images_dark"].map(|f| format!("{name}/contents/{f}/{s}")));
                    [format!("{name}/metadata.json")].into_iter().chain(sizes.filter(|_| r.below(2) == 0)).collect()
                }
            };
            // Without a list, the page has no picture at all.
            let has_list = !names.is_empty() || r.below(2) == 0;
            let mut files: Vec<_> = names.iter().map(|n| (format!("_fd_{n}"), r.below(6) as usize)).collect();
            match r.below(12) {
                0 | 3 => files.clear(),
                1 if files.len() > 1 => _ = files.remove(0),
                2 => files.push(("_fd_other".into(), 1)),
                _ => {}
            }
            let settings = settings(r, names.first().map(|_| name));
            if r.below(25) == 0 {
                names.push(r.one(&["../evil", "/etc/evil", "a/b", "a/../../evil", "", ".", "x/contents/images/../../../../evil"]).into());
            }
            let list = has_list.then(|| with("wallpapers", Argument::List(names)));
            Task { action: "save", arguments: [with("config", text(&settings))].into_iter().chain(list).collect(), files }
        }
    }
}

fn names(task: &Task) -> Vec<String> {
    task.arguments.iter().find_map(|(name, a)| if let (true, Argument::List(l)) = (name == "wallpapers", a) { Some(l.clone()) } else { None }).unwrap_or_default()
}

#[test]
#[ignore = "needs KDE's program"]
fn same_files() -> Result<()> {
    let sides = both()?;
    let _helpers = [sides[0].start()?, sides[1].start()?];
    let [kde, own] = &sides;
    let mut ears = [ears(&kde.bus)?, ears(&own.bus)?];
    let mut r = Random(99);
    let (mut same, mut refused, mut stays) = (0, 0, 0);
    for round in 0..600 {
        // What programs of the login screen have made in the meantime
        if r.below(4) == 0 {
            let name = r.one(&[".cache/a/b", ".cache/c", ".config/other", "state.conf", "wallpapers/old.png", ".local/state/x", ".config/fontconfig/more"]);
            for side in &sides {
                let file = side.own(1).join(name);
                fs::create_dir_all(file.parent().context("no folder")?)?;
                fs::write(&file, "x")?;
                give(&side.own(1), LOGIN)?;
            }
        }
        let task = task(&mut r);
        let before = look(own)?;
        ensure!(before == look(kde)?, "different before round {round}: {:#?}", differences(&look(kde)?, &before));
        let replies = [call(kde, &task)?, call(own, &task)?];
        let after = [look(kde)?, look(own)?];
        let asked = [kde.asked(), own.asked()];
        let signals = [heard(&kde.bus, &mut ears[0])?, heard(&own.bus, &mut ears[1])?].map(|l| l.into_iter().map(|(kind, action, _)| (kind, action)).collect::<Vec<_>>());
        ensure!(signals[0] == signals[1], "round {round}: {signals:?}");
        let say = || format!("round {round}, {task:?}\n{replies:?}\n{asked:?}\n{:#?}", differences(&after[0], &after[1]));
        let names = names(&task);
        let is_wrong = names.iter().any(|n| n.is_empty() || n == "." || n.contains("..") || n.starts_with('/') || n == "a/b");
        if is_wrong {
            ensure!(replies[1].error == -1 && replies[1].from == 1 && asked[1].is_empty() && after[1] == before, "not refused: {}", say());
            refused += 1;
            follow(kde, own)?;
            continue;
        }
        ensure!(replies[1].is_fine() || names.len() == 1 && task.files.is_empty(), "{}", say());
        ensure!(asked[0] == asked[1], "{}", say());
        let is_kept = !names.is_empty() && !task.files.iter().any(|(f, _)| names.iter().any(|n| *f == format!("_fd_{n}")));
        if is_kept {
            // The same pictures as before, and the settings that KDE's writes, or an error because there is no such picture.
            let pictures = |all: &BTreeMap<String, String>| all.iter().filter(|(n, _)| n.starts_with("wallpapers")).map(|(n, w)| (n.clone(), w.clone())).collect::<Vec<_>>();
            let is_there = before.contains_key(&format!("wallpapers/{}", names[0])) || names.len() > 1 && before.contains_key("wallpapers");
            ensure!(replies[1].is_fine() == is_there && pictures(&after[1]) == pictures(&before), "{}", say());
            ensure!(after[1].get("etc/plasmalogin.conf") == if is_there { after[0].get("etc/plasmalogin.conf") } else { before.get("etc/plasmalogin.conf") }, "{}", say());
            stays += 1;
            follow(kde, own)?;
            continue;
        }
        ensure!(replies[0] == replies[1], "{}", say());
        if task.action == "sync" {
            // KDE's leaves those that aren't there any more.
            for name in SHARED.iter().filter(|n| !task.arguments.iter().any(|(a, _)| a == *n)) {
                ensure!(!after[1].contains_key(&format!(".config/{name}")), "{name} is still there: {}", say());
                let _ = fs::remove_file(kde.own(1).join(".config").join(name));
            }
        }
        let different = differences(&look(kde)?, &after[1]);
        ensure!(different.is_empty(), "{different:#?}\n{}", say());
        same += 1;
    }
    println!("{same} actions did the same, 0 differ; ours refused {refused} others, and left the pictures {stays} times where KDE's empties them");
    ensure!(same > 400 && refused > 5 && stays > 10, "that's not enough");
    Ok(())
}

/// Settings that the page doesn't have, and values that it never writes
#[test]
#[ignore = "needs KDE's program"]
fn only_what_the_page_offers() -> Result<()> {
    let sides = both()?;
    let _helpers = [sides[0].start()?, sides[1].start()?];
    let evil = [
        "[Users]\nDefaultPath=/tmp/evil\n", "[Wayland]\nSessionLogFile=../../root/.bashrc\n", "[General]\nNamespaces=/tmp/evil\n",
        "[Autologin]\nUser=root\n", "[Autologin]\nUser=robot\n", "[Autologin]\nUser=plasmalogin\n", "[Autologin]\nUser=charlie\n", "[Autologin][seat1]\nUser=anna\n",
        "[Autologin]\nSession=../../../tmp/evil.desktop\n", "[Autologin]\nSession=/tmp/evil.desktop\n", "[Greeter]\nWallpaperPluginId=/tmp/evil\n", "[Greeter]\nWallpaperPluginId=../../../tmp/evil\n",
        "[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///etc/shadow\n", "[Greeter][Wallpaper][org.kde.image][General]\nImage=https://example.com/a.png\n",
        "[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///usr/share/wallpapers/../../../etc/shadow\n", "[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///usr/share/wallpapers/%2e%2e/a\n",
        "[Greeter][Wallpaper][org.kde.image][General]\nFillMode=many\n", "[Greeter][Wallpaper][org.kde.image][General]\nOther=1\n", "[Greeter]\nShowClock[$i]=true\n", "[$i]\n",
        "no group=1\n", "[Greeter]\nShowClock[$e]=$(evil)\n",
    ];
    let mut written = 0;
    for text in evil {
        for side in &sides {
            let before = look(side)?;
            let reply = call(side, &Task { action: "save", arguments: vec![with("config", Argument::Text(text.into()))], files: Vec::new() })?;
            if side.who == 0 {
                written += usize::from(fs::read_to_string(side.own(0).join("plasmalogin.conf"))? == text);
            } else if text == "[$i]\n" {
                // Nothing in there is a setting, so there are none.
                ensure!(reply.is_fine() && fs::read(side.own(0).join("plasmalogin.conf"))?.is_empty(), "{reply:?}");
                fs::remove_file(side.own(0).join("plasmalogin.conf"))?;
                side.asked();
            } else {
                ensure!(reply.error == -1 && side.asked().is_empty() && look(side)? == before, "{text}: {reply:?}");
            }
        }
    }
    // And calls that no page makes
    let own = &sides[1];
    own.asked();
    let before = look(own)?;
    let long = "x".repeat(2 << 20);
    for arguments in [vec![], vec![with("config", Argument::Number(1))], vec![with("config", Argument::Text(format!("#{long}")))], vec![with("config", Argument::Text(String::new())), with("wallpapers", Argument::Yes(true))]] {
        let reply = call(own, &Task { action: "save", arguments, files: Vec::new() })?;
        ensure!(reply.error == -1 && own.asked().is_empty() && look(own)? == before, "{reply:?}");
    }
    let reply = call(own, &Task { action: "sync", arguments: vec![with("kdeglobals", Argument::Number(1))], files: Vec::new() })?;
    ensure!(reply.error == -1 && own.asked().is_empty() && look(own)? == before, "{reply:?}");
    // Something that isn't a picture
    for (file, why) in [("/run", "a folder"), ("/dev/zero", "without an end")] {
        let open = File::open(file)?;
        let arguments = pack(&[with("config", Argument::Text(String::new())), with("wallpapers", Argument::List(vec!["a".into()]))]);
        let reply = own.call_files(&own.bus, &KIND.action("save"), &HashMap::new(), &arguments, &[("_fd_a", Fd::from(open.as_fd()))].into())?;
        ensure!(reply.error == -1 && own.asked().is_empty() && look(own)? == before, "{why}: {reply:?}");
    }
    println!("Of {} texts that the page never writes, KDE's wrote {written} into /etc/plasmalogin.conf, ours none.", evil.len());
    ensure!(written == evil.len(), "KDE's wrote {written}");
    Ok(())
}

/// Somebody who controls the login screen's own user has put links into its home.
#[test]
#[ignore = "needs KDE's program"]
fn links_in_the_home() -> Result<()> {
    for side in both()? {
        let _helper = side.start()?;
        let outside = side.world.folder.join("outside");
        let home = side.own(1);
        let plant = |links: &[(&str, &str)]| -> Result<()> {
            Command::new("sh").args(["-c", "rm -rf \"$1\"/* \"$1\"/.[!.]*", "sh"]).arg(&home).status()?;
            fs::create_dir_all(home.join(".config/fontconfig"))?;
            for (name, to) in links {
                let _ = fs::remove_dir_all(home.join(name));
                symlink(outside.join(to), home.join(name))?;
            }
            give(&home, LOGIN)
        };
        fs::create_dir_all(outside.join("folder"))?;
        for name in ["a.png", "folder/a.png", "kdeglobals", "folder/kdeglobals", "folder/fonts.conf"] {
            fs::write(outside.join(name), "root's")?;
        }
        let before = tree(&outside)?;
        let save = Task { action: "save", arguments: vec![with("config", Argument::Text(String::new())), with("wallpapers", Argument::List(vec!["a.png".into()]))], files: vec![("_fd_a.png".into(), 2)] };
        let sync = Task { action: "sync", arguments: SHARED.iter().map(|n| with(n, Argument::Text("evil".into()))).collect(), files: Vec::new() };
        let reset = Task { action: "reset", arguments: Vec::new(), files: Vec::new() };
        for (links, task) in [
            (&[("wallpapers", "folder")][..], &save), (&[("wallpapers.new", "folder")], &save), (&[(".config", "folder")], &sync), (&[(".config/fontconfig", "folder")], &sync),
            (&[(".config/kdeglobals", "kdeglobals"), (".config/fontconfig/fonts.conf", "folder/fonts.conf")], &sync), (&[(".config", "folder"), (".cache", "folder")], &reset), (&[(".cache", "folder")], &sync),
        ] {
            plant(links)?;
            let reply = call(&side, task)?;
            let after = tree(&outside)?;
            ensure!(after == before, "{} {links:?} {reply:?}: {:#?}", WHO[side.who], differences(&before, &after));
            println!("{} {} with {:?}: {}", WHO[side.who], task.action, links[0].0, if reply.is_fine() { "worked, nothing outside has changed" } else { "refused" });
        }
        // Something of root's in there
        plant(&[])?;
        fs::write(home.join("root"), "root's")?;
        chown(home.join("root"), Some(Uid::ROOT), Some(Gid::ROOT))?;
        ensure!(call(&side, &sync)?.is_fine());
        ensure!(home.join("root").metadata()?.uid() == if side.who == 0 { LOGIN } else { 0 }, "{}", WHO[side.who]);
    }
    Ok(())
}

/// What the helper has written, as our login reads it
#[test]
#[ignore = "needs KDE's program"]
fn our_login_reads_it() -> Result<()> {
    let mut all = Vec::new();
    for side in both()? {
        let _helper = side.start()?;
        let text = "[Autologin]\nRelogin=true\nSession=plasma.desktop\nUser=anna\n\n[Greeter]\nPreselectedSession=plasma.desktop\nPreselectedUser=ben\nShowClock=false\nWallpaperPluginId=org.kde.color\n\n[Greeter][Wallpaper][org.kde.color][General]\nColor=1,2,3\n";
        ensure!(call(&side, &Task { action: "save", arguments: vec![with("config", Argument::Text(text.into()))], files: Vec::new() })?.is_fine());
        // The only test that needs it at its real place. All others have places of their own.
        fs::copy(side.own(0).join("plasmalogin.conf"), "/etc/plasmalogin.conf")?;
        let now = Settings::now();
        all.push((now.chosen(), now.automatic("seat0", false), Config::of(&Settings::files()).text(&["Greeter", "Wallpaper", "org.kde.color", "General"].join(&INSIDE.to_string()), "Color")));
        fs::remove_file("/etc/plasmalogin.conf")?;
    }
    ensure!(all[0] == all[1] && all[1] == (("ben".into(), "plasma.desktop".into(), false), Some(("anna".into(), "plasma.desktop".into())), Some("1,2,3".into())), "{all:?}");
    Ok(())
}

/// A file system of anna's that has a single file. Nobody ever gets anything when they read it. No other program may have the
/// device open: whoever hangs in there only gets out when it closes. Anybody can have one that only their own programs can
/// use, and not even root's. One that is for all is like a network disk that has stopped answering. People can only have
/// that if /etc/fuse.conf allows it.
pub struct Endless(PathBuf);

impl Endless {
    pub fn new(place: PathBuf, for_all: bool) -> Result<Self> {
        let mut device = File::options().read(true).write(true).open("/dev/fuse")?;
        fs::write(&place, "")?;
        let options = format!("fd=0,rootmode=100644,user_id={ANNA},group_id={ANNA}{}", if for_all { ",allow_other" } else { "" });
        ensure!(Command::new("mount").args(["-i", "-t", "fuse", "-o", &options, "endless"]).arg(&place).stdin(device.try_clone()?).status()?.success(), "no FUSE");
        thread::spawn(move || {
            let mut room = vec![0; 1 << 18];
            while let Ok(count) = device.read(&mut room) {
                let number = |at: usize| u32::from_ne_bytes(room[at..at + 4].try_into().expect("four"));
                // What kind of file: a thousand bytes, for everybody to read
                let about = |out: &mut Vec<u8>| {
                    out.extend([1u64, 1000, 8, 0, 0, 0].iter().flat_map(|n| n.to_ne_bytes()));
                    out.extend([0u32, 0, 0, 0o100_644, 1, 0, 0, 0, 4096, 0].iter().flat_map(|n| n.to_ne_bytes()));
                };
                let mut out = Vec::new();
                let error = match number(4) {
                    // Hello
                    26 if count > 40 => {
                        out.extend([7u32, 31, 0, 0, 0, 1 << 16, 1, 0].iter().flat_map(|n| n.to_ne_bytes()));
                        out.resize(64, 0);
                        0
                    }
                    // What is it?
                    3 => {
                        out.extend([1u64, 0].iter().flat_map(|n| n.to_ne_bytes()));
                        about(&mut out);
                        0
                    }
                    // Open it, and ask us for every byte
                    14 => {
                        out.extend([1u64, 1].iter().flat_map(|n| n.to_ne_bytes()));
                        0
                    }
                    // Read it, forget it, never mind
                    15 | 2 | 36 | 42 => continue,
                    _ => -38,
                };
                let mut answer = (16 + out.len() as u32).to_ne_bytes().to_vec();
                answer.extend(i32::to_ne_bytes(error));
                answer.extend_from_slice(&room[8..16]);
                answer.extend(out);
                let _ = device.write(&answer);
            }
        });
        Ok(Self(place))
    }
}

impl Drop for Endless {
    fn drop(&mut self) {
        // Looking at the file asks its file system, and that answers. Its number is the one of the device.
        if let Ok(about) = as_anna(|| Ok(self.0.metadata()?)) {
            let _ = fs::write(format!("/sys/fs/fuse/connections/{}/abort", rustix::fs::minor(about.dev())), "1");
        }
        let _ = Command::new("umount").arg("-l").arg(&self.0).status();
    }
}

/// A picture that anna can read and root can't
#[test]
#[ignore = "needs KDE's program"]
fn a_file_that_root_cannot_read() -> Result<()> {
    let mut told = Vec::new();
    for side in both()? {
        let _helper = side.start()?;
        let endless = Endless::new(side.world.folder.join("endless"), false)?;
        ensure!(File::open(&endless.0).is_err(), "root can open it");
        let file = as_anna(|| Ok(File::open(&endless.0)?))?;
        let arguments = pack(&[with("config", Argument::Text(String::new())), with("wallpapers", Argument::List(vec!["a".into()]))]);
        let reply = side.call_files(&side.bus, &KIND.action("save"), &HashMap::new(), &arguments, &[("_fd_a", Fd::from(file.as_fd()))].into())?;
        told.push((reply.is_fine(), fs::metadata(side.own(1).join("wallpapers/a")).ok().map(|m| m.len())));
    }
    ensure!(told == [(true, Some(0)), (false, None)], "{told:?}");
    println!("KDE's says that it worked, and the picture is empty. Ours says that it can't read it.");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn a_file_that_never_ends() -> Result<()> {
    let ends = thread::scope(|s| {
        [0, 1].map(|who| s.spawn(move || -> Result<_> {
            let side = &both()?[who];
            let endless = Endless::new(side.world.folder.join("endless"), true)?;
            let mut helper = side.start()?;
            let bus = zbus::blocking::connection::Builder::address(&*side.world.system.address)?.method_timeout(Duration::from_secs(150)).build()?;
            let file = as_anna(|| Ok(File::open(&endless.0)?))?;
            let arguments = pack(&[with("config", Argument::Text(String::new())), with("wallpapers", Argument::List(vec!["a".into()]))]);
            let start = Instant::now();
            let reply = side.call_files(&bus, &KIND.action("save"), &HashMap::new(), &arguments, &[("_fd_a", Fd::from(file.as_fd()))].into());
            let time = start.elapsed().as_secs();
            // Whether there is time for somebody else
            let other = side.call(&KIND.action("reset"), &[]).ok().map(|r| r.error);
            thread::sleep(Duration::from_secs(12));
            Ok((reply.ok().map(|r| (r.error, r.why)), time, other, helper.0.try_wait()?.is_some()))
        })).map(|t| t.join().expect("a side"))
    });
    let [kde, own] = ends;
    let (kde, own) = (kde?, own?);
    println!("KDE's: {kde:?}, ours: {own:?} (answer, seconds, answer for the next one, whether it has ended)");
    ensure!(kde.0.is_none() && kde.2 != Some(0) && !kde.3, "KDE's can do it");
    ensure!(own.0.is_some_and(|r| r.0 == -1) && (89..100).contains(&own.1) && own.2 == Some(0) && own.3, "that's not right");
    Ok(())
}

/// KDE's own page changes settings, as anna who may not look into the home of the login screen.
#[test]
#[ignore = "needs KDE's program"]
fn the_real_page() -> Result<()> {
    let flags = Command::new("pkg-config").args(["--cflags", "--libs", "Qt6Quick", "Qt6Test"]).output()?;
    let kde = ["KCMUtils", "KCMUtilsQuick", "KCMUtilsCore", "KCoreAddons", "KConfig", "KConfigCore", "KConfigQml"].map(|f| format!("-I/usr/include/KF6/{f}"));
    let libraries = ["-lKF6KCMUtilsQuick", "-lKF6KCMUtilsCore", "-lKF6CoreAddons", "-lKF6ConfigCore", "-lKF6ConfigQml"];
    let built = Command::new("g++").args(["-O1", "-std=c++20", "-fPIC", "-o", "/run/login-page", "/src/tests/services/login-page.cpp"]).args(kde).args(String::from_utf8_lossy(&flags.stdout).split_whitespace()).args(libraries).status()?;
    ensure!(built.success(), "the page doesn't build");
    let sides = both()?;
    let _helpers = [sides[0].start()?, sides[1].start()?];
    for side in &sides {
        let home = side.world.folder.join("home");
        fs::create_dir_all(home.join(".config/fontconfig"))?;
        for (name, text) in [("kdeglobals", "[General]\nColorScheme=Dark\n"), ("kxkbrc", "[Layout]\nLayoutList=de\n"), ("fontconfig/fonts.conf", "<fontconfig/>\n")] {
            fs::write(home.join(".config").join(name), text)?;
        }
        fs::copy(&pictures()?[4], home.join("my picture.png"))?;
        give(&home, ANNA)?;
    }
    let picture = ".Image=file://HOME/my%20picture.png";
    let mut lost = 0;
    for (step, words) in [
        &["user=anna", "session=plasma.desktop", "relogin=true", "save"][..], &[picture, ".FillMode=1", "save"], &["showClock=false", "save"], &["preselectedUser=ben", "preselectedSession=plasma.desktop", "user=", "session=", "save"],
        &[".Image=file:///usr/share/wallpapers/Next/", "save"], &["showClock=true", "save"], &["wallpaperPluginId=org.kde.color", ".Color=#102030", "save"], &["sync"], &["reset"], &["defaults"],
    ].into_iter().enumerate() {
        let mut said = Vec::new();
        for side in &sides {
            let home = side.world.folder.join("home");
            let mut command = side.command("setpriv --reuid 1000 --regid 1000 --clear-groups timeout 60 /run/login-page");
            command.args(words.iter().map(|w| w.replace("HOME", &home.display().to_string()))).env_remove("LD_PRELOAD").env("QT_QPA_PLATFORM", "offscreen");
            let out = command.env("XDG_CONFIG_HOME", home.join(".config")).env_remove("XDG_CONFIG_DIRS").output()?;
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            ensure!(text == "fine", "{} {words:?}: {text} {} {}", WHO[side.who], String::from_utf8_lossy(&out.stderr), side.world.read("log").unwrap_or_default());
            said.push(side.asked().join(" "));
        }
        ensure!(said[0] == said[1], "{words:?}: {said:?}");
        let [kde, own] = [look(&sides[0])?, look(&sides[1])?];
        let different = differences(&kde, &own);
        // Anything else on the page, while there is a picture
        if [2, 3, 5].contains(&step) {
            let is_empty = |all: &BTreeMap<String, String>| all.iter().filter(|(n, _)| n.starts_with("wallpapers/")).all(|(_, w)| w.ends_with("\"\""));
            ensure!(is_empty(&kde) && !is_empty(&own) && different.iter().all(|d| d.starts_with("wallpapers/")), "{words:?}: {different:#?}");
            lost += 1;
            follow(&sides[0], &sides[1])?;
        } else {
            ensure!(different.is_empty(), "{words:?}: {different:#?}");
        }
        println!("{words:?}: {}", own.get("etc/plasmalogin.conf").map_or("no settings", |t| t));
    }
    println!("KDE's lost the picture of the login screen {lost} times, ours never.");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> { cost_of(KIND, "reset", &[]) }
