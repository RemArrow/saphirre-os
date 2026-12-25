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
    assert_eq!(["from", "both", "fixed", "gone", "own", "global", "mine"].map(text), ["vendor", "system", "vendor", "-", "1", "system", "yes"]);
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
fn text_survives() {
    for text in [" both ends ", "", "a\tb\nc\\d", "[x]=y", "Grüße \u{1f43e}", "$HOME", "\u{7f}", " "] {
        for kind in [Kind::Key, Kind::Value] {
            let mut out = Vec::new();
            escape(text.as_bytes(), kind, &mut out);
            assert!(!out.contains(&b'\n') && out.trim_ascii() == out);
            assert_eq!(String::from_utf8(unescape(&out)).unwrap(), text);
        }
    }
    assert_eq!(unescape(b"\\x41\\xzz\\,\\q"), b"\\x41\\xzz\\,\\q", "one mistake, and it stays as it is");
    assert_eq!(unescape(b"\\x41\\,"), b"A\\,");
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
