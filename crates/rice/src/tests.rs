use crate::apply::Places;
use crate::model::{Panel, Rice};
use crate::color::Color;
use crate::design::{self, Design};
use crate::model::{Corner, Edge, Mode};
use crate::{listing, share, theme};
use flate2::{Compression, write::GzEncoder};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const GOOD: &str = include_str!("../../../rices/saphirre/rice.toml");

/// A folder that goes away again.
struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("saphirre-rice-test-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
        fs::create_dir(&dir).unwrap();
        Temp(dir)
    }
    fn places(&self) -> Places { Places { data: self.0.join("data"), config: self.0.join("config"), state: self.0.join("state") } }
    fn rice(&self, id: &str, text: &str) -> PathBuf {
        let dir = self.0.join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("rice.toml"), text).unwrap();
        dir
    }
    /// A .rice file with these entries: (path, kind, contents).
    fn archive(&self, entries: &[(&str, tar::EntryType, &[u8])]) -> PathBuf {
        let path = self.0.join("test.rice");
        let mut tar = tar::Builder::new(GzEncoder::new(File::create(&path).unwrap(), Compression::fast()));
        for (name, kind, data) in entries {
            let mut h = tar::Header::new_gnu();
            // Written by hand: the library refuses to make the dangerous ones.
            h.as_gnu_mut().unwrap().name[..name.len()].copy_from_slice(name.as_bytes());
            h.set_entry_type(*kind);
            h.set_mode(0o4777);
            h.set_size(data.len() as u64);
            if kind.is_symlink() || kind.is_hard_link() { h.set_link_name("/etc/passwd").unwrap(); }
            h.set_cksum();
            tar.append(&h, *data).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        path
    }
}
impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn refused(dir: &Path) -> String { format!("{:#}", Rice::load(dir).expect_err("this should have been refused")) }

#[test]
fn a_theme_can_only_hold_harmless_things() {
    let t = Temp::new();
    let with = |from: &str, to: &str| { assert!(GOOD.contains(from), "{from}"); GOOD.replacen(from, to, 1) };
    assert!(Rice::load(&t.rice("good", GOOD)).is_ok());
    for (what, text) in [
        ("format", with("format = 1", "format = 2")),
        ("unknown key", format!("run = \"sh\"\n{GOOD}")),
        ("line break in a name", with("name = \"Saphirre\"", "name = \"a\\nb\"")),
        ("section in a name", with("name = \"Saphirre\"", "name = \"[Desktop]\"")),
        ("path as wallpaper", with("installed = \"Saphirre\"", "installed = \"../../secret\"")),
        ("file outside", with("installed = \"Saphirre\"", "file = \"../x.png\"")),
        ("missing file", with("installed = \"Saphirre\"", "file = \"x.png\"")),
        ("widget by plugin id", format!("{GOOD}\n[[panel]]\nstart = [\"org.evil.widget\"]\n")),
        ("widget with code", format!("{GOOD}\n[[panel]]\nstart = [\"\\\"]; evil(); [\\\"\"]\n")),
        ("giant panel", format!("{GOOD}\n[[panel]]\nsize = 4000\n")),
    ] {
        let dir = t.rice("bad", &text);
        assert!(Rice::load(&dir).is_err(), "{what} was accepted");
    }
    let dir = t.rice("extra", GOOD);
    fs::create_dir(dir.join("widgets")).unwrap();
    assert!(refused(&dir).contains("widgets doesn't belong"));
    fs::remove_dir(dir.join("widgets")).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", dir.join("preview.png")).unwrap();
    assert!(refused(&dir).contains("preview.png doesn't belong"));
    assert!(refused(&t.rice("Not An Id", GOOD)).contains("folder name"));
}

#[test]
fn shared_rices_come_back_the_same() {
    let t = Temp::new();
    let p = t.places();
    let file = t.0.join("mine.rice");
    share::export(&Rice::load(&t.rice("mine", GOOD)).unwrap(), &file, false).unwrap();
    let rice = share::install(&p, &file, false).unwrap();
    assert_eq!((rice.id.as_str(), fs::read_to_string(rice.dir.join("rice.toml")).unwrap().as_str()), ("mine", GOOD));
    assert!(share::install(&p, &file, false).is_err(), "an existing rice was overwritten without asking");
    share::install(&p, &file, true).unwrap();
    assert_eq!(fs::read_dir(p.rices()).unwrap().count(), 1, "something was left behind");
}

#[test]
fn only_a_finished_export_can_replace_an_earlier_one() {
    let t = Temp::new();
    let rice = Rice::load(&t.rice("mine", GOOD)).unwrap();
    let file = t.0.join("mine.rice");
    fs::write(&file, "previous copy").unwrap();
    let error = share::export(&rice, &file, false).unwrap_err();
    assert_eq!(fs::read_to_string(&file).unwrap(), "previous copy");
    // The command exits while it still has the error. The temporary file must be gone by then.
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 2, "left a temporary file after {error:#}");
    share::export(&rice, &file, true).unwrap();
    assert_eq!(share::install(&t.places(), &file, false).unwrap().id, "mine");
}

#[test]
fn saving_inside_the_rice_would_break_it() {
    let t = Temp::new();
    let rice = Rice::load(&t.rice("mine", GOOD)).unwrap();
    let link = t.0.join("link");
    std::os::unix::fs::symlink(&rice.dir, &link).unwrap();
    assert!(share::export(&rice, &link.join("mine.rice"), true).is_err());
    assert!(Rice::load(&rice.dir).is_ok());
}

#[test]
fn dangerous_archives_are_refused_and_leave_nothing() {
    use tar::EntryType as E;
    let t = Temp::new();
    let p = t.places();
    let good = GOOD.as_bytes();
    type Entry<'a> = (&'a str, E, &'a [u8]);
    let cases: &[(&str, &[Entry])] = &[
        ("climbing out", &[("x/rice.toml", E::Regular, good), ("x/../../../out", E::Regular, b"!")]),
        ("absolute path", &[("/tmp/out", E::Regular, b"!")]),
        ("symlink", &[("x/rice.toml", E::Regular, good), ("x/preview.png", E::Symlink, b"")]),
        ("hard link", &[("x/rice.toml", E::Regular, good), ("x/preview.png", E::Link, b"")]),
        ("device", &[("x/rice.toml", E::Regular, good), ("x/preview.png", E::Char, b"")]),
        ("two rices", &[("x/rice.toml", E::Regular, good), ("y/rice.toml", E::Regular, good)]),
        ("same file twice", &[("x/rice.toml", E::Regular, good), ("x/rice.toml", E::Regular, good)]),
        ("program in a theme", &[("x/rice.toml", E::Regular, good), ("x/widgets/a/main.qml", E::Regular, b"")]),
        ("no rice", &[("x/README.md", E::Regular, b"")]),
        ("empty", &[]),
    ];
    for (what, entries) in cases {
        assert!(share::install(&p, &t.archive(entries), false).is_err(), "{what} was accepted");
        assert_eq!(fs::read_dir(p.rices()).unwrap().count(), 0, "{what} left something behind");
    }
    assert!(!t.0.join("out").exists() && !Path::new("/tmp/out").exists());
    // Permissions in the archive, such as setuid, don't come along.
    let rice = share::install(&p, &t.archive(&[("x/rice.toml", E::Regular, good)]), false).unwrap();
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(fs::metadata(rice.dir.join("rice.toml")).unwrap().permissions().mode() & 0o7111, 0);
}

#[test]
fn new_rices_start_as_a_copy() {
    let t = Temp::new();
    let p = t.places();
    let from = Rice::load(&t.rice("base", GOOD)).unwrap();
    let dir = share::start(&p, &from, "my-own").unwrap();
    assert_eq!(Rice::load(&dir).unwrap().m.name, "my-own");
    assert!(share::start(&p, &from, "my-own").is_err() && share::start(&p, &from, "../x").is_err());
}

#[test]
fn hard_to_read_colors_are_reported() {
    let t = Temp::new();
    assert_eq!(Rice::load(&t.rice("good", GOOD)).unwrap().weak_contrast(), Vec::<String>::new());
    let line = GOOD.lines().find(|l| l.starts_with("text ") || l.starts_with("text=")).unwrap();
    let bad = Rice::load(&t.rice("bad", &GOOD.replacen(line, "text = \"#22304a\"", 1))).unwrap();
    assert!(bad.weak_contrast()[0].starts_with("text on"), "{:?}", bad.weak_contrast());
}

#[test]
fn panels_place_the_right_widgets() {
    let script = theme::panel_script(&[Panel::default()], true);
    let line = script.lines().find(|l| l.starts_with("var wanted")).unwrap();
    let at = |s: &str| line.find(s).unwrap_or_else(|| panic!("{s} is missing: {line}"));
    assert!(at("org.saphirre.launcher") < at("panelspacer") && at("panelspacer") < at("org.saphirre.tasks"));
    assert!(at("org.saphirre.tasks") < at("systemtray") && at("systemtray") < at("digitalclock"));
    assert!(!script.contains('@'), "a placeholder was not filled in");
}

#[test]
fn any_color_makes_a_readable_rice() {
    let t = Temp::new();
    let mut rice = Rice::load(&t.rice("good", GOOD)).unwrap();
    let steps = [0u8, 51, 102, 153, 204, 255];
    for mode in [Mode::Dark, Mode::Light] {
        for r in steps { for g in steps { for b in steps {
            let accent = Color([r, g, b]);
            rice.m.colors = design::palette(accent, mode);
            assert_eq!(rice.weak_contrast(), Vec::<String>::new(), "{accent} {mode:?}");
            let c = &rice.m.colors;
            assert!(c.text.contrast(c.base) >= 7.0 && c.accent == accent, "{accent} {mode:?}");
            readable_terminal(c, &format!("{accent} {mode:?}"));
        } } }
    }
}

#[test]
fn a_designed_rice_is_saved_once() {
    let t = Temp::new();
    let p = t.places();
    let picture = t.0.join("My Photo.PNG");
    fs::write(&picture, b"not really").unwrap();
    let mut d = Design { name: " Neon \u{1f49c} Night! ".into(), accent: Color([200, 40, 220]), mode: Mode::Dark, corner: Corner::Round, size: 12,
        edge: Edge::Left, floating: true, wallpaper: Some(picture) };
    let r = design::save(&p, &d).unwrap();
    assert_eq!((r.id.as_str(), r.m.wallpaper.file.as_deref(), r.m.panels[0].edge), ("neon-night", Some("wallpaper.png"), Edge::Left));
    assert!(design::save(&p, &d).is_err(), "an existing rice was overwritten");
    (d.name, d.wallpaper) = ("bad \"name\"".into(), None);
    assert!(design::save(&p, &d).is_err());
    (d.name, d.wallpaper) = ("x".into(), Some("/etc/hostname".into()));
    assert!(design::save(&p, &d).is_err(), "a file that is no picture was accepted");
    assert_eq!(fs::read_dir(p.rices()).unwrap().count(), 1, "something was left behind");
    let list: serde_json::Value = serde_json::from_str(&listing::json(&p)).unwrap();
    assert!(list.as_array().unwrap().iter().any(|r| r["id"] == "neon-night" && r["own"] == true && r["panels"][0]["edge"] == "left"), "{list}");
}

/// Every colour of a terminal can be read, except the black of a dark one.
fn readable_terminal(c: &crate::model::Colors, what: &str) {
    let all = crate::apps::terminal(c);
    let dark = c.base.contrast(crate::color::WHITE) > c.base.contrast(crate::color::BLACK);
    for (row, colors) in all.iter().enumerate() {
        for (i, v) in colors.iter().enumerate() {
            assert!((dark && (row, i) == (0, 0)) || v.contrast(c.base) >= 4.5, "{what}: {row}/{i} {v} on {}", c.base);
        }
    }
}

#[test]
fn rices_that_come_with_the_system_are_good() {
    for e in fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../rices")).unwrap().flatten().filter(|e| e.path().join("rice.toml").is_file()) {
        let rice = Rice::load(&e.path()).unwrap();
        assert_eq!(rice.weak_contrast(), Vec::<String>::new(), "{}", rice.id);
        readable_terminal(&rice.m.colors, &rice.id);
    }
}

#[test]
fn what_is_too_big_to_install_is_not_shared() {
    let t = Temp::new();
    let dir = t.rice("big", &GOOD.replacen("kind = \"theme\"", "kind = \"full\"", 1));
    fs::create_dir_all(dir.join("widgets/w")).unwrap();
    for i in 0..2000 { fs::write(dir.join(format!("widgets/w/{i}")), "").unwrap(); }
    let rice = Rice::load(&dir).unwrap();
    let file = t.0.join("big.rice");
    fs::write(&file, "previous copy").unwrap();
    let e = share::export(&rice, &file, true).unwrap_err().to_string();
    assert!(e.contains("2000 at most"), "{e}");
    assert_eq!(fs::read_to_string(file).unwrap(), "previous copy");
}

#[test]
fn what_is_in_the_way_stops_a_switch_before_it_begins() {
    let t = Temp::new();
    let p = t.places();
    let rice = |id: &str, widget: &str| {
        let dir = p.rices().join(id);
        fs::create_dir_all(dir.join("widgets").join(widget)).unwrap();
        Rice { dir, ..Rice::load(&t.rice(id, &GOOD.replacen("kind = \"theme\"", "kind = \"full\"", 1))).unwrap() }
    };
    let (one, two) = (rice("one", "a"), rice("two", "b"));
    let at = |widget: &str| p.data.join("plasma/plasmoids").join(widget);
    crate::apply::link_code(&p, Some(&one)).unwrap();
    crate::apply::link_code(&p, Some(&one)).unwrap();
    fs::create_dir(at("b")).unwrap();
    let error = crate::apply::link_code(&p, Some(&two)).unwrap_err().to_string();
    assert!(error.contains("is in the way") && at("a").is_symlink(), "{error}");
    fs::remove_dir(at("b")).unwrap();
    crate::apply::link_code(&p, Some(&two)).unwrap();
    assert!(at("b").is_symlink() && !at("a").is_symlink());
}
