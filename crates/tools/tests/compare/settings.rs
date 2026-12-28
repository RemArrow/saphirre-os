// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kreadconfig6` and `kwriteconfig6`. Different on purpose, and not counted here:
//! - A group that the system locks is not locked in the user's file as well, where nobody would unlock it.
//! - KDE's writes nothing if the file is a link to one that isn't there yet, and doesn't say so. Ours makes it.
//! - KDE's loses each `\r` in the first line, which Qt reads letter by letter. Ours keeps it as in all other lines.
//! - Nobody is told about a change that could not be written, and people and scripts see that it wasn't.
//! - A locked group without anything in it says no, and keeps its lock. KDE's says that all is well, and loses the lock with the
//!   next change of something else.
//! - KDE's writes the lock of a deleted key as `[$di]`, but doesn't see it there when it reads that. Ours sees it, and writes
//!   `[$id]`, which both see. So there is none of the first kind here.
//! - With the mark for UTF-8 at the start of a file, KDE's loses the name of the first group. Ours knows it, and it isn't here.
use super::*;

const GROUPS: [&str; 16] = ["General", "KDE", "General][Inside", "General][Inside][Deep", "Eins", "$x", "$i", "Grün 🐾", "With space", " a", "a]b", "x[y", "back\\slash", "$Version", "<default>", ""];
const KEYS: [&str; 16] = ["Name", "Name", "Key", "Key", "key", "With space", "Ä", "x-y", "a.b", "Name[de]", "Name[fr]", " a ", "a=b", "[", "$", "\u{7f}"];
const LANGUAGES: [&str; 11] = ["de", "de_DE", "de_AT", "fr", "pt_BR", "pt", "en", "en_US", "C", "sr", ""];
const FILES: [&str; 5] = ["config/testrc", "config/kdeglobals", "config/system.kdeglobals", "config/sub/xrc", "home/file"];

/// A file as programs and people write it, with many mistakes
fn file(r: &mut Random) -> Vec<u8> {
    let mut out = Vec::new();
    // This was about the mark at the start. Without it, all cases would be others.
    r.below(30);
    for _ in 0..r.below(6) + 1 {
        if r.below(6) != 0 {
            let group = r.one(&GROUPS).replace('\\', "\\\\").replace("a]b", "a\\x5db").replace("x[y", "x\\x5by");
            out.extend(format!("[{group}]{}{}", r.one(&["", "", "", "", "", "", "[$i]", " ", "[$i] ", "[$e]", "x", "["]), r.one(&["\n", "\n", "\n", "\r\n"])).bytes());
        }
        if r.below(40) == 0 {
            out.extend(b"[$i]\n");
        }
        for _ in 0..r.below(6) {
            let value: &[u8] = r.one(&[
                b"true" as &[u8], b"no", b"Off", b"0", b"17", b"-3", b" +300 ", b"4294967297", b"99999999999999999999", b"1.5", b"0x10", b"some text", b" spaces around ", b"\\sheld\\s", b"tab\\tnew\\nline",
                b"back\\\\slash", b"a\\,b,c\\;d", b"\\x41\\x20\\xe4", b"Gr\xc3\xbc\xc3\x9fe", b"raw \xe4x\xff", b"$HOME/x ${HOME}y $$z $NOTHING.", b"${HOME", b"$", b"a=b[c]d", b"", b"#not a comment",
                b"bell\x07", b"C:\\temp\\qq\\t", b"a\\tb\\qz", b"\\x4", b"\\xg1z", b"end\\", b"a\rb", b"\x0bv\x0b", b"\xe2\x82", b"\xed\xa0\x80", b"\xf0\x9f\x90\xbe", b"nul\\x00l", b"\x7f\\x7f", b"$(echo a) $LANG",
            ]);
            let options = r.one(&["", "", "", "", "", "", "", "[$e]", "[$i]", "[$ie]", "[$ei]", "[$x]", "[$]"]);
            let language = if r.below(4) == 0 { format!("[{}]", r.one(&LANGUAGES)) } else { String::new() };
            // KDE's forgets to write these with their signs and spaces.
            let key = if language.is_empty() { r.one(&KEYS) } else { r.one(&KEYS[..9]) };
            let key = key.replace('\u{7f}', "\\x7f").replace("a=b", "a\\x3db").replace(" a ", "\\sa\\s").replace("[d", "\\x5bd").replace("e]", r.one(&["e]", "e\\x5d"]));
            match r.below(24) {
                0 => out.extend(r.one(&["# a comment\n", "no equals sign\n", "\n   \n", "=x\n", " = \n", "[unclosed\n", "Name[de][fr]=x\n", "Name[de=x\n", "Name]=x\n"]).bytes()),
                1 | 2 => out.extend(format!("{key}{}\n", r.one(&["[$d]", "[$d]", "[$id]", "[$id]", "[$d]=x", "[$de]"])).bytes()),
                3 => out.extend(format!("{key}{options}{language}=x\n").bytes()),
                _ => {
                    out.extend(format!("{}{key}{language}{options}{}", r.one(&["", "", "", "  ", "\t"]), r.one(&["=", "=", " = "])).bytes());
                    out.extend(value);
                    out.extend(r.one(&["\n", "\n", "\n", "\r\n", " \n"]).bytes());
                }
            }
        }
    }
    if r.below(5) == 0 {
        out.pop();
    }
    let first = out.iter().position(|b| *b == b'\n').unwrap_or(out.len());
    // KDE's forgets signs like this one in keys of other languages.
    let first: Vec<_> = out.drain(..first).filter(|b| !b"\r\t".contains(b)).collect();
    [first, out].concat()
}

fn option(r: &mut Random, all: &mut Vec<Vec<OsString>>, name: &str, value: &str) {
    all.push(if r.below(3) == 0 { words(&[&format!("--{name}={value}")]) } else { words(&[&format!("--{name}"), value]) });
}

fn make(r: &mut Random, folder: &str) -> (&'static str, Case) {
    let mut case = Case { is_somebody: r.below(3) == 0, ..Case::default() };
    for name in FILES {
        if r.below(3) != 0 {
            let mode = if case.is_somebody { r.one(&[0o600, 0o644, 0o444, 0o200, 0o4000]) } else { r.one(&[0o600, 0o600, 0o644, 0o640, 0o444]) };
            case.files.push((name.into(), What::File(file(r)), mode));
        }
    }
    for name in ["system/testrc", "system/kdeglobals", "system/system.kdeglobals", "more/testrc", "more/kdeglobals", "system/sub/xrc"] {
        if r.below(3) == 0 {
            case.files.push((name.into(), What::File(file(r)), 0o644));
        }
    }
    if case.is_somebody && r.below(4) == 0 {
        case.files.push((r.one(&["config", "config/sub", "home"]).into(), What::Folder, 0o555));
    }
    if r.below(12) == 0 {
        let to = r.one(&["../home/file", "testrc"]);
        if case.files.iter().any(|(name, ..)| *name == end_of(to)) {
            case.files.push(("config/linkrc".into(), What::Link(to.into()), 0));
        }
    }
    let languages = ["C.UTF-8", "C", "POSIX", "de_DE.UTF-8", "de_AT.UTF-8", "de", "en_US.UTF-8", "fr_FR.UTF-8", "pt_BR.UTF-8", "sr_RS@latin", "no_NO", "xx_YY.UTF-8", "DE_de", "zh-tw", ""];
    for (name, chance) in [("LANG", 2), ("LC_MESSAGES", 8), ("LC_ALL", 8)] {
        if r.below(chance) == 0 {
            case.variables.push((name.into(), r.one(&languages).into()));
        }
    }
    if r.below(6) == 0 {
        case.variables.push(("LANGUAGE".into(), r.one(&["de:fr", "fr", "", ":de", "C", "en_US:de"]).into()));
    }
    if r.below(20) == 0 {
        case.variables.push(("XDG_CONFIG_DIRS".into(), r.one(&["", "relative", "/nothing", ":", "relative:/run"]).into()));
    }
    let is_read = r.below(2) == 0;
    let mut all = Vec::new();
    if r.below(15) != 0 {
        let name = r.one(&["testrc", "testrc", "testrc", "testrc", "kdeglobals", "kdeglobals", "sub/xrc", "sub//xrc", "nothing", "new/one", "", "sub", "sub/", "../home/file", "linkrc", "Grün rc", "/etc/xdg/kdeglobals", "FILE", "GLOBALS", "HOME", "system.kdeglobals"]);
        let name = match name {
            "FILE" => format!("{folder}/home/file"),
            "GLOBALS" => format!("{folder}/config/kdeglobals"),
            "HOME" => format!("{folder}/home"),
            _ => name.into(),
        };
        // Nothing may be left in the folder of the system that both share.
        if is_read || !name.starts_with("/etc") {
            option(r, &mut all, "file", &name);
        }
    }
    for _ in 0..r.one(&[0, 1, 1, 1, 1, 2, 3]) {
        let group = r.one(&GROUPS);
        for part in group.split("][") {
            option(r, &mut all, "group", part);
        }
        if group.contains("][") {
            break;
        }
    }
    if r.below(25) != 0 {
        let key = if r.below(30) == 0 { "" } else { r.one(&KEYS) };
        option(r, &mut all, "key", key);
    }
    let mut kind = "";
    if r.below(3) == 0 {
        kind = r.one(&["bool", "BOOL", "path", "path", "int", "num", "string", "", "Int"]);
        option(r, &mut all, "type", kind);
    }
    let values = [
        "new", " with spaces ", "", "tab\tline\nback\\slash\r", "Grüße=[x]", "\u{7f}\u{80}", "true", "on", "TRUE", "1", "no", "17", " -4", "300", "99999999999", "4294967297", "$HOME/x", "FOLDER/home", "FOLDER/home/a b$c", "FOLDER/homes",
        "file:///FOLDER/home/x%20y%C3%A4?q#z", "file:FOLDER/home/a", "FILE:/etc/a b", "file:", "file:foo", "file://host/a%5B%25", "http://a/b", "relative/path", "🐾", "${HOME}/a",
    ];
    let truths = ["true", "on", "yes", "1", "TRUE", "On", "false", "off", "no", "0", "maybe"];
    let value = if kind.eq_ignore_ascii_case("bool") && r.below(3) != 0 { r.one(&truths).into() } else { r.one(&values).replace("FOLDER", folder) };
    if is_read {
        if r.below(2) == 0 {
            option(r, &mut all, "default", &value);
        }
        for (name, chance) in [("--dump", 8), ("--dump-defaults", 10), ("--include-globals", 3)] {
            if r.below(chance) == 0 {
                all.push(words(&[name]));
            }
        }
        if r.below(25) == 0 {
            all.push(words(&["--default=--config", "--default", "testrc"]));
        }
        if r.below(25) == 0 {
            all.push(words(&["more"]));
        }
    } else {
        if r.below(3) == 0 {
            all.push(words(&["--notify"]));
        }
        if r.below(5) == 0 {
            all.push(words(&["--delete"]));
        }
        if r.below(12) != 0 {
            all.push(if r.below(40) == 0 { vec![OsString::from_vec(b"raw \xe4x\xff".into())] } else { words(&[&value]) });
        }
    }
    if r.below(12) == 0 {
        all.push(words(r.one(&[&["--foo"] as &[&str], &["-h"], &["--help"], &["--help-all"], &["-x"], &["-hx"], &["--delete=1"], &["--dump=1"], &["-"], &["--", "--foo"], &["---key", "x"], &["--="], &["--qmljsdebugger=1"], &["-qmljsdebugger", "x"], &["-🐾"], &["--version"], &["-v"]])));
    }
    // In any order
    for at in (1..all.len()).rev() {
        all.swap(at, r.below(at as u64 + 1) as usize);
    }
    if r.below(40) == 0 {
        all.push(words(&[r.one(&["--file", "--key", "--group", "--type"])]));
    }
    case.arguments = all.concat();
    (if is_read { "kreadconfig6" } else { "kwriteconfig6" }, case)
}

/// The file that a link in the folder of the settings stands for
fn end_of(link: &str) -> String { link.strip_prefix("../").map_or_else(|| format!("config/{link}"), str::to_owned) }

fn settle(case: &Case, seen: &mut [Seen; 2]) {
    forget_locks(case, seen);
    let [theirs, mine] = seen;
    // Shrinking a case can take the file away.
    if case.files.iter().any(|(_, w, _)| matches!(w, What::Link(to) if case.files.iter().all(|(name, ..)| *name != end_of(to)))) {
        *theirs = mine.clone();
    }
    if mine.complaints.iter().any(|c| c.starts_with("kwriteconfig6: can't")) && mine.code == Some(2) {
        mine.complaints.clear();
        mine.code = theirs.code;
        theirs.said.clear();
    }
    if has_lock(case) && mine.code == Some(2) && theirs.code == Some(0) && theirs.files == mine.files {
        theirs.code = mine.code;
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn settings() -> Result<()> { compare(700, make, settle) }

/// Which language and country it is with these variables: a key with a language without a name gets the user's.
#[test]
#[ignore = "needs KDE's program"]
fn languages() -> Result<()> {
    let first = [
        "C", "POSIX", "C.UTF-8", "", "de", "de_DE.UTF-8", "de_AT.UTF-8", "de_US", "DE_de", "en", "en_US.UTF-8", "en_GB.UTF-8", "fr_FR", "pt", "pt_BR.UTF-8", "pt_PT", "sr_RS@latin", "no_NO", "nb", "zh_TW", "zh-tw", "xx_YY",
        "xx",
    ];
    let more = ["", "de", "de:fr", "de_AT", "de_AT:de", "de_CH", "de_US", "de_YY", ":de", "C", "en", "en_GB:en", "en_US:de", "pt", "pt_BR", "nb", "no", "no_NO", "sr", "sr@latin", "zh", "zh_TW:zh", "xx", "de.UTF-8", "DE"];
    let (stage, mut bad) = (Stage::new()?, 0);
    for (lang, language) in first.iter().flat_map(|l| more.iter().map(move |m| (*l, *m))) {
        let variables = vec![("LANG".into(), lang.into()), ("LANGUAGE".into(), language.into())];
        let files = vec![("config/testrc".into(), What::File(b"[A]\nKey[]=x\n".into()), 0o600)];
        let case = Case { files, variables, arguments: words(&["--file", "testrc", "--group", "A", "--key", "b", "2"]), ..Case::default() };
        let texts = stage.both("kwriteconfig6", &case)?.map(|s| s.files.get("config/testrc").map(|(_, text)| shown(text)).unwrap_or_default());
        if texts[0] != texts[1] {
            bad += 1;
            println!("LANG={lang} LANGUAGE={language}: {:?}", texts.map(|t| t.lines().nth(1).unwrap_or_default().to_owned()));
        }
    }
    println!("{} pairs of languages: {bad} differ", first.len() * more.len());
    ensure!(bad == 0);
    Ok(())
}

/// Another program has the file for a while, or has left its lock behind.
#[test]
#[ignore = "needs KDE's program"]
fn locks() -> Result<()> {
    let stage = Stage::new()?;
    let [host, machine, boot] = ["/proc/sys/kernel/hostname", "/etc/machine-id", "/proc/sys/kernel/random/boot_id"].map(|f| fs::read_to_string(f).unwrap_or_default().trim().to_owned());
    let me = std::env::current_exe()?.file_name().context("no name")?.to_string_lossy().into_owned();
    // The last one has got the number of a program that is gone.
    for (process, me, is_there) in [(std::process::id(), &*me, true), (4_000_000, &*me, false), (std::process::id(), "other", false)] {
        let lock = What::File(format!("{process}\n{me}\n{host}\n{machine}\n{boot}\n").into_bytes());
        let case = Case { files: vec![("config/testrc".into(), What::File(b"[A]\na=1\n".into()), 0o600), ("config/testrc.lock".into(), lock, 0o644)], arguments: words(&["--file", "testrc", "--group", "A", "--key", "b", "2"]), ..Case::default() };
        for program in ["/usr/bin/kwriteconfig6", OURS] {
            stage.set(&case)?;
            let start = Instant::now();
            let mut child = stage.command(program, "kwriteconfig6", &case).spawn()?;
            if is_there {
                thread::sleep(Duration::from_millis(600));
                ensure!(stage.world.read("config/testrc").as_deref() == Some("[A]\na=1\n"), "{program} didn't wait");
                fs::remove_file(stage.world.folder.join("config/testrc.lock"))?;
            }
            ensure!(child.wait()?.success());
            println!("{program}: done after {} ms, somebody there: {is_there}", start.elapsed().as_millis());
            ensure!(start.elapsed() < Duration::from_secs(3), "{program} waited for nobody");
            ensure!(stage.world.read("config/testrc").as_deref() == Some("[A]\na=1\nb=2\n"), "{program} didn't write");
            ensure!(!stage.world.folder.join("config/testrc.lock").exists(), "{program} left a lock");
        }
    }
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn settings_cost() -> Result<()> {
    let files = vec![("config/testrc".into(), What::File(b"[A]\na=1\n".into()), 0o600)];
    cost("kreadconfig6", &Case { files: files.clone(), arguments: words(&["--file", "testrc", "--group", "A", "--key", "a"]), ..Case::default() })?;
    cost("kwriteconfig6", &Case { files, arguments: words(&["--file", "testrc", "--group", "A", "--key", "a", "--notify", "2"]), ..Case::default() })
}
