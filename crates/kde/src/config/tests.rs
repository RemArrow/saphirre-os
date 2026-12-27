// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// Files that go away with it.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("saphirre-kde-{}-{name}", std::process::id()));
        for f in ["user", "system", "vendor"] {
            fs::create_dir_all(folder.join(f)).unwrap();
        }
        Self(folder)
    }

    fn write(&self, file: &str, text: &str) { fs::write(self.0.join(file), text).unwrap(); }

    fn read(&self, file: &str) -> String { fs::read_to_string(self.0.join(file)).unwrap_or_default() }

    fn open(&self, globals: bool) -> Config { Config::at("testrc", self.0.join("user"), ["system", "vendor"].map(|f| self.0.join(f)).into(), globals) }
}

impl Drop for Folder {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[test]
fn files_add_up() {
    let f = Folder::new("cascade");
    f.write("vendor/testrc", "[A]\nfrom=vendor\nboth=vendor\nfixed[$i]=vendor\n[Locked][$i]\nkey=vendor\n");
    f.write("system/testrc", "[A]\nboth=system\ngone=x\n");
    f.write("system/kdeglobals", "[A]\nglobal=system\nboth=global\n");
    f.write("user/kdeglobals", "[A]\nmine=yes\nboth=mine\n");
    f.write("user/testrc", "[A]\nfixed=user\ngone[$d]\nown=1\n[Locked]\nkey=user\n");
    let c = f.open(true);
    let text = |key| c.get("A", key, String::from("-"));
    // What the user has chosen for all programs wins against the system's settings of a single one.
    assert_eq!(["from", "both", "fixed", "gone", "own", "global", "mine"].map(text), ["vendor", "mine", "vendor", "-", "1", "system", "yes"]);
    assert_eq!(c.get("Locked", "key", String::new()), "vendor");
    assert!(c.get("A", "mine", false) && f.open(false).text("A", "mine").is_none());
}

#[test]
fn only_changes_are_written() {
    let f = Folder::new("write");
    f.write("system/testrc", "[B]\ndefault=1\n");
    f.write("user/testrc", "# lost, as with KDE\n[A]\nkeep=x\nremove=y\nName[de]=Hallo\nshell[$e]=$HOME\n");
    let mut c = f.open(false);
    c.set("A", "new", &1.5);
    c.delete("A", "remove");
    c.delete("A", "never there");
    c.delete("B", "default");
    // Somebody else is quicker.
    f.write("user/testrc", &f.read("user/testrc").replace("keep=x", "keep=z\nother=1"));
    c.save().unwrap();
    assert_eq!(f.read("user/testrc"), "[A]\nName[de]=Hallo\nkeep=z\nnew=1.5\nother=1\nshell[$e]=$HOME\n\n[B]\ndefault[$d]\n");
    assert!(!f.0.join("user/testrc.lock").exists());
    c.reload();
    assert!(c.text("B", "default").is_none());
    c.set("A", "keep", &String::from("z"));
    fs::remove_file(f.0.join("user/testrc")).unwrap();
    c.save().unwrap();
    assert!(!f.0.join("user/testrc").exists(), "nothing changed, nothing to write");
}

#[test]
fn the_systems_value_comes_back() {
    let f = Folder::new("revert");
    f.write("system/testrc", "[G]\nx=1\n");
    f.write("user/testrc", "[G]\nx=2\ny=3\nz=4\n");
    let mut c = f.open(false);
    assert_eq!(["x", "y", "y", "nothing"].map(|key| c.revert("G", key)), [true, true, false, false]);
    assert_eq!((c.text("G", "x").as_deref(), c.text("G", "y")), (Some("1"), None));
    c.save().unwrap();
    assert_eq!(f.read("user/testrc"), "[G]\nz=4\n");
    // Whoever changes it afterwards means that.
    c.revert("G", "z");
    c.set("G", "z", &5);
    c.save().unwrap();
    assert_eq!(f.read("user/testrc"), "[G]\nz=5\n");
    // A lock doesn't keep what it has made useless.
    f.write("system/testrc", "[G][$i]\nz=1\n");
    let mut c = f.open(false);
    assert!(c.revert("G", "z") && c.text("G", "z").as_deref() == Some("1"));
    c.save().unwrap();
    assert_eq!(f.read("user/testrc"), "");
}

#[test]
fn defaults_are_not_written() {
    let f = Folder::new("defaults");
    f.write("system/testrc", "[A]\nsize=5\n");
    let mut c = f.open(false);
    c.set_unless("A", "on", &true, true);
    c.set_unless("A", "size", &5, 7);
    assert!(c.changes.is_empty());
    c.set_unless("A", "on", &false, true);
    c.set_unless("A", "size", &7, 7);
    c.save().unwrap();
    assert_eq!(f.read("user/testrc"), "[A]\non=false\nsize=7\n");
    c.set_unless("A", "on", &true, true);
    c.save().unwrap();
    assert_eq!(f.read("user/testrc"), "[A]\nsize=7\n");
    f.write("user/testrc", "[A]\nsize[$d]\n");
    let mut c = f.open(false);
    c.set_unless("A", "size", &7, 7);
    assert!(c.changes.is_empty());
    c.set_unless("A", "size", &5, 7);
    c.save().unwrap();
    assert_eq!(f.read("user/testrc"), "[A]\nsize=5\n");
    // Nobody has to hide what the system only says is gone.
    f.write("system/testrc", "[A]\nsize[$d]\n");
    let mut c = f.open(false);
    c.set_unless("A", "size", &7, 7);
    assert_eq!(c.changed(), [("A".into(), "size".into())]);
    c.save().unwrap();
    assert_eq!(f.read("user/testrc"), "");
}

#[test]
fn locks() {
    let f = Folder::new("locks");
    f.write("system/testrc", "[A][$i]\nx=1\n[B]\ny[$i]=1\n");
    let mut c = f.open(false);
    c.set("A", "new", &1);
    c.set("A\x1dInside", "new", &1);
    c.set("B", "y", &2);
    assert!(c.changes.is_empty());
    f.write("system/testrc", "[$i]\n[A]\nx=1\n");
    f.write("user/testrc", "[A]\nx=2\n");
    let c = f.open(false);
    assert_eq!(c.get("A", "x", 0), 1, "nothing of the user's counts");
}

#[test]
fn a_full_disk_loses_nothing() {
    let f = Folder::new("full");
    f.write("user/testrc", "[A]\nold=1\n");
    let mut c = f.open(false);
    c.set("A", "new", &2);
    // The file that takes its place can't be written.
    let next = f.0.join(format!("user/testrc.{}", std::process::id()));
    fs::create_dir(&next).unwrap();
    assert!(c.save().is_err() && c.save().is_err());
    assert_eq!(f.read("user/testrc"), "[A]\nold=1\n");
    fs::remove_dir(&next).unwrap();
    c.save().unwrap();
    assert_eq!(f.read("user/testrc"), "[A]\nnew=2\nold=1\n");
    assert!(!f.0.join("user/testrc.lock").exists());
    // Something is there, and nobody knows what.
    fs::remove_file(f.0.join("user/testrc")).unwrap();
    fs::create_dir(f.0.join("user/testrc")).unwrap();
    c.set("A", "new", &3);
    assert!(format!("{:#}", c.save().unwrap_err()).contains("can't read"));
}

#[test]
fn one_at_a_time() {
    let f = Folder::new("one");
    let (file, lock) = (f.0.join("user/testrc"), f.0.join("user/testrc.lock"));
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let get = |ms| Lock::new(&file, Duration::from_millis(ms));
    let hour = std::time::SystemTime::now() - Duration::from_secs(3600);
    let mine = get(0).unwrap();
    assert_eq!(fs::read_to_string(&lock).unwrap().lines().next(), Some(&*std::process::id().to_string()));
    // Somebody who takes long still has it, whatever the clock says.
    mine.1.set_modified(hour).unwrap();
    assert!(get(100).is_err() && lock.exists());
    drop(mine);
    assert!(!lock.exists());
    // Left by a program that isn't there any more, by one from before a restart, and by nobody knows whom.
    let ([machine, boot], me) = (this_start(), program_name(&env::current_exe().unwrap()));
    for (text, old, free) in [
        (format!("4194999\nkate\nhere\n{machine}\n{boot}\n"), false, true),
        (format!("{}\nkate\nhere\n{machine}\nother\n", std::process::id()), false, true),
        (format!("{}\n{me}\nhere\n{machine}\n{boot}\n", std::process::id()), false, false),
        // Another program has got its number.
        (format!("{}\nkate\nhere\n{machine}\n{boot}\n", std::process::id()), false, true),
        (format!("4194999\nkate\nthere\nother\n{boot}\n"), false, false),
        (String::new(), false, false),
        (String::new(), true, true),
    ] {
        fs::write(&lock, &text).unwrap();
        if old {
            File::options().write(true).open(&lock).unwrap().set_modified(hour).unwrap();
        }
        assert_eq!(get(100).is_ok(), free, "{text}");
        let _ = fs::remove_file(&lock);
    }
}

#[test]
fn many_at_once() {
    let f = Folder::new("many");
    thread::scope(|scope| for n in 0..4 {
        let f = &f;
        scope.spawn(move || for i in 0..25 {
            let mut c = f.open(false);
            c.set("A", &format!("{n}-{i}"), &i);
            c.save().unwrap();
        });
    });
    assert_eq!(f.open(false).keys("A").len(), 100);
}

#[test]
fn text_survives() {
    for text in [" both ends ", "", "a\tb\nc\\d", "[x]=y", "Grüße \u{1f43e}", "$HOME", "\u{7f}", " "] {
        for kind in [Kind::Key, Kind::Value] {
            let mut out = Vec::new();
            escape(text.as_bytes(), kind, &mut out);
            assert!(!out.contains(&b'\n') && out.trim_ascii() == out);
            assert_eq!(String::from_utf8(unescape(&out)).unwrap(), text);
        }
    }
    assert_eq!([b"a\\tb\\qz" as &[u8], b"\\x41\\,", b"\\xg1z", b"end\\"].map(unescape), [b"a\tb\\\\qz" as &[u8], b"A\\,", b"xz", b"end"]);
}

#[test]
fn halves_of_letters() {
    let shown = |text: &[u8], kind| {
        let mut out = Vec::new();
        escape(text, kind, &mut out);
        out
    };
    assert_eq!(shown(b"\xe4x\xffGr\xc3\xbcn\xe2\x82", Kind::Value), b"\\xe4x\\xffGr\xc3\xbcn\\xe2\\x82");
    assert_eq!(shown(b"\xe4x\xff", Kind::Key), b"\\xe4x\xff");
}

#[test]
fn places() {
    for (name, expected) in [("de_AT.UTF-8", "de_AT"), ("de", "de_DE"), ("sr_RS@latin", "sr_RS"), ("no", "nb_NO"), ("zh-tw", "zh_TW"), ("de_US", "de_DE"), ("C.UTF-8", "C"), ("english", "C"), ("", "C")] {
        assert_eq!(place(name), expected);
    }
}

#[test]
fn general_names() {
    for (short, long, expected) in [("de", "de_AT.UTF-8", true), ("de_AT", "de_AT", true), ("no", "nb_NO", true), ("de_YY", "de_AT", true), ("de_DE", "de_AT", false), ("de_US", "de", false), ("fr", "de_AT", false)] {
        assert_eq!(is_said_by(short, long), expected, "{short} {long}");
    }
}

#[test]
fn odd_lines() {
    let mut map = Map::default();
    map.parse(b"[A\n[]\nx=1\n[A][$i][B]\ny=\n[$i][$i]\nz=1\n[A]\nx[$di]\nw[$id]\nv[de][$d]\n[unclosed=1\nu]=1\nt[=1\ns[$ie]\nr[a][b]=1\n=1\nq", false);
    let names: Vec<_> = map.groups.iter().map(|(g, all)| (g.replace(INSIDE, "/"), all.entries.iter().map(|(n, e)| (str::from_utf8(&n.key).unwrap(), e.value.is_some(), e.immutable)).collect::<Vec<_>>())).collect();
    let a = vec![("u]", true, false), ("v[de]", false, false), ("w", false, true), ("x", false, false)];
    assert_eq!(names, [("".into(), vec![("x", true, false)]), ("$i".into(), vec![("z", true, true)]), ("A".into(), a), ("A/$i/B".into(), vec![("y", true, false)])]);
    assert!(!map.immutable);
    map.parse(b"[$i]\nx=2", false);
    assert!(map.immutable && !map.groups["A"].immutable);
}

#[test]
fn variables() {
    let find = |name: &str| (name == "HOME").then(|| String::from("/home/me"));
    for (text, expanded) in [("$HOME/x", "/home/me/x"), ("${HOME}y", "/home/mey"), ("$$HOME", "$HOME"), ("$NONE.", "."), ("cost: 5$", "cost: 5$"), ("${HOME", "/home/me")] {
        assert_eq!(expand(text, find), expanded, "{text}");
    }
}

#[test]
fn paths() {
    for (path, written) in [("/home/me", "$HOME"), ("/home/me/$x", "$HOME/$$x"), ("/home/men", "/home/men"), ("-c", "-c"), ("", ""), ("at /home/me", "at /home/me")] {
        assert_eq!(below_home(path, "/home/me"), written);
        assert_eq!(expand(written, |_| Some("/home/me".into())), path);
    }
    assert_eq!(below_home("/etc", ""), "/etc");
}

#[test]
fn groups() {
    let f = Folder::new("groups");
    f.write("user/testrc", "none=1\n[B][C]\nx=1\n[A]\ny[$d]\n[B D]\nx=1\n[B]\nz=1\n[E]\n");
    assert_eq!(f.open(false).groups(), ["B", "B D"]);
}

#[test]
fn numbers() {
    assert_eq!([0., 13.405, -0.00001, 1e-10, 1e20, 100000.].map(|n: f64| n.text()), ["0", "13.405", "-1e-05", "1e-10", "1e+20", "100000"]);
    assert_eq!((<i32 as Value>::read(" 5 "), <i32 as Value>::read("5.0"), <u32 as Value>::read("-5")), (Some(5), None, None));
    assert_eq!(["Off", "0", "no", "false", "yes", "", "2"].map(|t| <bool as Value>::read(t).unwrap()), [false, false, false, false, true, true, true]);
}

#[test]
fn lists() {
    let list = |all: &[&str]| all.iter().map(|&s| s.to_owned()).collect::<Vec<_>>();
    for (text, all) in [("", list(&[])), ("\\0", list(&[""])), ("a,b", list(&["a", "b"])), (",", list(&["", ""])), ("a\\,b,c\\\\", list(&["a,b", "c\\"]))] {
        assert_eq!(Vec::<String>::read(text), Some(all.clone()), "{text}");
        assert_eq!(all.text(), text);
    }
}

#[test]
fn linked_settings() -> Result<()> {
    use std::os::unix::fs::symlink;
    let f = Folder::new("links");
    let file = f.0.join("user/testrc");
    let next = f.0.join("system/next");
    symlink("../system/next", &file)?;
    symlink(f.0.join("dot/files/settings"), &next)?;
    for n in [1,2] {
        let mut c = f.open(false);
        c.set("A","n",&n);
        c.save()?;
        assert!(file.is_symlink() && next.is_symlink());
        assert_eq!(f.read("dot/files/settings"),format!("[A]\nn={n}\n"));
    }
    Ok(())
}
