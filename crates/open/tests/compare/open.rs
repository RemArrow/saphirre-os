// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kde-open` and `kioclient exec` with made-up programs, lists, files and links.
use super::{Case, Seen, Stage, What, compare, words};
use anyhow::{Result, ensure};
use saphirre_kde::testing::Random;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStrExt;

const KINDS: [&str; 18] = [
    "text/plain", "text/html", "text/x-csrc", "text/x-c", "image/png", "application/pdf", "application/x-shellscript", "text/x-python", "inode/directory", "application/octet-stream", "application/x-desktop", "application/x-zerosize",
    "x-scheme-handler/https", "x-scheme-handler/http", "x-scheme-handler/mailto", "x-scheme-handler/foo", "text/nonsense", "all/all",
];
const NAMES: [&str; 9] = ["a.desktop", "b.desktop", "org.test.C.desktop", "org.test.Shows.desktop", "org.test.dash-ed.desktop", "org.test.Broken.desktop", "deep/a.desktop", "deep/er/d.desktop", "\u{fc} x.desktop"];
/// What `NAMES` are called in lists, and a few that aren't there
const IDS: [&str; 12] = ["a.desktop", "b.desktop", "org.test.C.desktop", "org.test.Shows.desktop", "org.test.dash-ed.desktop", "deep-a.desktop", "deep-er-d.desktop", "\u{fc} x.desktop", "d.desktop", "gone.desktop", "a", ""];
const LINES: [&str; 27] = [
    "true", "true %U", "true %u", "true %F", "true -x --y=%f", "/usr/bin/true %u", "true '%u' \"%f\"", "true %i %c %u", "true 100%% %k %U", "gone %U", "\"true\" \"a b\" %u", "true 'it''s' %F", "env A=b true %u", "true ~x x~ %u", "true $HOME %u", "true a;false", "true %u %f", "/usr/bin/../bin//true %u",
    "true %d %u", "true a\\\\ b", "", "true \"\" %u", "true %x %u", "xdg-open", "kde-open %u", "true \u{fc} %u", "A=b true %u",
];
const FILES: [(&str, &str, u32); 22] = [
    ("plain.txt", "text\n", 0), ("a b.txt", "text\n", 0), ("per%20cent%.txt", "x\n", 0), ("h#a?s&h.txt", "x\n", 0), ("li\nne.txt", "x\n", 0), ("\u{fc}\u{1f43e}.txt", "x\n", 0), ("q'u\"o$t`e\\.txt", "x\n", 0), ("a:3", "x\n", 0), ("page.html", "<html></html>", 0),
    ("code.c", "int x;\n", 0), ("pic.png", "\u{89}PNG", 0), ("run.sh", "#!/bin/sh\n", 0o755), ("no.sh", "#!/bin/sh\n", 0o644), ("my run.py", "#!/usr/bin/python3\n", 0o755), ("strange$x.sh", "#!/bin/sh\n", 0o755), ("noend", "words\n", 0), ("script", "#!/bin/sh\n", 0o755), ("empty", "", 0),
    ("dir/x.pdf", "%PDF-1.4", 0), (".hidden/x.txt", "x\n", 0), ("[x]{y}~*.txt", "x\n", 0), ("doc.pdf~", "x\n", 0),
];
const ADDRESSES: [&str; 40] = [
    "https://example.org", "http://Example.org/A%20b?c=%C3%BC#d", "www.example.org/x", "example.org:8080", "mailto:a@b.org?subject=a%20b", "foo:bar", "foo://Bar/Baz", "foo:///a/x.txt", "foo:x~", "foo:/dir/", "bar:x", "tel:12345", "nofile.txt", "gone/file", "/gone", "plain.txt:12", "plain.txt:12:3",
    "http://h.org/a%2fb%7e%41", "http://h.org/\u{fc} x", "HTTPS://H.ORG/X", "thunderlink://messageid=A", "slack://Abc/D?e=F", "", ".", "..", "dir", "dir/", "./plain.txt", "dir/../plain.txt", "dir//x.pdf", "ftp://h.org/x", "ftp.h.org", "http://h.org/%", "http://127.1/", "http://user@h.org/", "http:h.org", "about:blank", "smb://x/y", "trash:/", "//x/y",
];

/// What somebody may say on the command line that something is, whatever it is
const GIVEN: [&str; 14] = [
    "text/x-python", "application/x-shellscript", "application/x-perl", "application/x-executable", "application/x-sharedlib", "application/x-pie-executable", "application/x-ms-dos-executable", "application/x-desktop", "application/x-theme", "text/plain", "inode/directory", "text/nonsense",
    "application/octet-stream", "x-scheme-handler/https",
];

fn some<T: Clone>(r: &mut Random, of: &[T], most: u64) -> Vec<T> { (0..=r.below(most)).map(|_| r.one(of)).collect() }

/// An entry of the menu
pub fn entry(r: &mut Random) -> String {
    let mut text = format!("[Desktop Entry]\nType={}\nName={}\nExec={}\n", if r.below(20) == 0 { "Service" } else { "Application" }, r.one(&["One", "Two 'x' %u", "\u{dc}ber", "\u{dc}ber", "refused", "silent", "broken", ""]), if r.below(3) > 0 { r.one(&LINES[..12]) } else { r.one(&LINES) });
    let more = [
        "Icon=pic", "GenericName=A thing", "Path=/usr", "Path=/gone", "Hidden=true", "NoDisplay=true", "OnlyShowIn=GNOME;", "OnlyShowIn=KDE;X;", "NotShowIn=KDE;", "TryExec=true", "TryExec=gone", "InitialPreference=9", "Categories=KDE;Qt;", "Categories=Office;", "X-KDE-Protocols=http,foo", "X-KDE-Protocols=KIO",
        "X-KDE-AliasFor=other.name.desktop", "DBusActivatable=true", "StartupNotify=true", "X-Flatpak=x", "Terminal=false", "Terminal=true", "PrefersNonDefaultGPU=false", "Name[de]=Eins", "Actions=x;",
    ];
    for _ in 0..r.below(4) {
        text += &format!("{}\n", r.one(&more));
    }
    if r.below(8) > 0 {
        let kinds = some(r, &KINDS, 5).join(";");
        text += &format!("MimeType={kinds}{}\n", r.one(&[";", ""]));
    }
    text
}

/// `ids` are those of the programs that are there.
fn list(r: &mut Random, ids: &[String]) -> String {
    let mut text = String::new();
    for group in ["Default Applications", "Added Associations", "Removed Associations"] {
        if r.below(3) == 0 {
            continue;
        }
        text += &format!("[{group}]\n");
        for _ in 0..1 + r.below(6) {
            let kind = if r.below(2) == 0 { r.one(&["text/plain", "application/octet-stream", "x-scheme-handler/https"]) } else { r.one(&KINDS) };
            let names = if r.below(3) == 0 { some(r, &IDS, 2).join(";") } else { some(r, ids, 4).join(";") };
            text += &format!("{kind}={names}{}\n", r.one(&[";", ""]));
        }
    }
    text
}

pub fn programs(r: &mut Random) -> Vec<(OsString, What, u32)> {
    let mut files: Vec<(OsString, What, u32)> = Vec::new();
    let mut add = |name: String, text: String| {
        if files.iter().all(|(n, ..)| *n != *name) {
            files.push((name.into(), What::File(text.into()), 0));
        }
    };
    for _ in 0..1 + r.below(6) {
        let place = r.one(&["data", "more", "more"]);
        add(format!("{place}/applications/{}", r.one(&NAMES)), entry(r));
    }
    if r.below(2) == 0 {
        // Somebody has to be able to open everything.
        add("more/applications/all.desktop".into(), format!("[Desktop Entry]\nType=Application\nName=All\nExec={}\nMimeType={}\n", r.one(&LINES[..8]), KINDS.join(";")));
    }
    let ids: Vec<String> = files.iter().filter_map(|(n, ..)| Some(n.to_str()?.split_once("/applications/")?.1.replace('/', "-"))).collect();
    let mut add = |name: &str, text: String| files.push((name.into(), What::File(text.into()), 0));
    for name in ["config/mimeapps.list", "config/kde-mimeapps.list", "system/mimeapps.list", "system/kde-mimeapps.list", "data/applications/mimeapps.list", "more/applications/mimeapps.list", "more/applications/kde-mimeapps.list"] {
        if r.below(3) == 0 {
            add(name, list(r, &ids));
        }
    }
    files
}

fn file(name: &str, text: impl Into<Vec<u8>>, mode: u32) -> (OsString, What, u32) { (format!("home/{name}").into(), What::File(text.into()), mode) }

fn recent(r: &mut Random, folder: &str, opened: &str) -> String {
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xbel version=\"1.0\" xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\" xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\">\n");
    let mut links = vec![opened.into(), opened.into(), format!("file://{folder}/home/plain.txt"), format!("file://{folder}/home/a%20b.txt"), format!("file://{folder}/home/.hidden/x.txt"), "https://example.org".into(), "file:///x&amp;y".into()];
    for n in 0..r.below(5) {
        let link = links.remove(r.below(links.len() as u64) as usize);
        links.retain(|l| *l != link);
        let time = format!("202{n}-01-01T00:00:00.000000Z");
        text += &format!("  <bookmark href=\"{link}\" added=\"{time}\" modified=\"{time}\" visited=\"{time}\">\n    <info>\n      <metadata owner=\"http://freedesktop.org\">\n        <mime:mime-type type=\"text/plain\"/>\n        <bookmark:applications>\n");
        let mut names = some(r, &["a", "b", "all", "all", "org.test.C", "gedit"], 3);
        names.sort();
        names.dedup();
        for name in names {
            text += &format!("          <bookmark:application name=\"{name}\" exec=\"&apos;x %u&apos;\" modified=\"{time}\" count=\"{}\"/>\n", 1 + r.below(20));
        }
        text += "        </bookmark:applications>\n      </metadata>\n    </info>\n  </bookmark>\n";
    }
    text + "</xbel>\n"
}

fn make(r: &mut Random, folder: &str) -> (&'static str, Case) {
    let mut files = programs(r);
    let all = FILES.map(|(n, t, m)| (n, if n == "pic.png" { b"\x89PNG\r\n\x1a\n".to_vec() } else { t.into() }, m));
    let link = r.one(&["https://example.org/x y", "plain.txt", "/gone", "", "foo:x"]).to_owned();
    let own = format!("{folder}/home/plain.txt");
    let entries = [
        ("start.desktop", entry(r)),
        ("link.desktop", format!("[Desktop Entry]\nType=Link\nURL={}\n", if r.below(3) == 0 { &own } else { &link })),
        ("bad.desktop", "[Desktop Entry]\nExec=true\n".into()),
        (".directory", "[Desktop Entry]\nIcon=x\n".into()),
    ];
    let name = r.one(&["kde-open", "kioclient"]);
    let given = (name == "kioclient" && r.below(3) == 0).then(|| r.one(&GIVEN));
    let address = match r.below(10) {
        // Not only files have the right to be executed.
        _ if given.is_some() && r.below(3) == 0 => {
            files.push(file("dir/x.pdf", "%PDF-1.4", 0));
            files.push(("home/way".into(), What::Link("dir".into()), 0));
            r.one(&[".", "..", "dir", "dir/", "./dir", "way", "/usr/bin", "/"]).into()
        }
        0..4 => {
            let (name, text, mode) = r.one(&all);
            files.push(file(name, text, mode));
            match r.below(5) {
                0 => format!("{folder}/home/{name}"),
                1 => format!("file://{folder}/home/{}", name.replace('%', "%25").replace(' ', "%20").replace('#', "%23").replace('?', "%3F")),
                _ => name.into(),
            }
        }
        4 | 5 => {
            let (name, text) = r.one(&entries);
            files.push(file(name, text, r.one(&[0, 0o755])));
            files.push(file("plain.txt", "text\n", 0));
            name.into()
        }
        _ => {
            files.push(file("plain.txt", "text\n", 0));
            files.push(file("dir/x.pdf", "%PDF-1.4", 0));
            r.one(&ADDRESSES).into()
        }
    };
    if r.below(2) == 0 {
        // As lists have it
        let plain = |c: u8| c.is_ascii_alphanumeric() || b"-._~/!$&'()*+,;=:@".contains(&c);
        let coded = |t: &str| t.bytes().map(|c| if plain(c) { char::from(c).to_string() } else { format!("%{c:02X}") }).collect::<String>().replace('&', "&amp;");
        let opened = if address.contains("://") { address.replace('&', "&amp;") } else { format!("file://{}", coded(&if address.starts_with('/') { address.clone() } else { format!("{folder}/home/{address}") })) };
        files.push(("data/recently-used.xbel".into(), What::File(recent(r, folder, &opened).into()), 0o600));
    }
    if r.below(6) == 0 {
        let settings = r.one(&["[RecentDocuments]\nUseRecent=false\n", "[RecentDocuments]\nMaxEntries=2\n", "[RecentDocuments]\nIgnoreHidden=false\n", "[RecentDocuments]\nMaxEntries=0\n", "[KDE Action Restrictions]\nrun_desktop_files=false\n"]);
        files.push(("config/kdeglobals".into(), What::File(settings.into()), 0));
    }
    let mut variables = Vec::new();
    if r.below(5) == 0 {
        variables.push(("XDG_CURRENT_DESKTOP".into(), r.one(&["", "GNOME", "KDE:X", "X:GNOME"]).into()));
    }
    if r.below(5) == 0 {
        variables.push((r.one(&["ODD", "O.DD", "1X", "XDG_ACTIVATION_TOKEN"]).into(), r.one(&["", "a b", "$x", "a\nb", "\u{fc}"]).into()));
    }
    let mut arguments = if name == "kioclient" { words(&["exec"]) } else { Vec::new() };
    if r.below(6) == 0 {
        arguments.insert(0, r.one(&["--noninteractive", "--interactive"]).into());
    }
    arguments.extend(words(&["--", &address]));
    arguments.extend(given.map(Into::into));
    (name, Case { files, arguments, variables, ..Case::default() })
}

/// Takes away what is different on purpose
pub fn settle(case: &Case, seen: &mut [Seen; 2]) {
    // Of two programs with the same name in different folders, KDE's writes down the line of the first one, not of its own.
    let ids: BTreeSet<_> = case.files.iter().filter_map(|(n, ..)| n.to_str()?.split_once("/applications/")).map(|(_, id)| id).collect();
    let short = |id: &str| id.rsplit('/').next().unwrap_or_default().trim_end_matches(".desktop").to_owned();
    for name in ids.iter().map(|id| short(id)).filter(|n| ids.iter().filter(|id| short(id) == *n).count() > 1) {
        for (_, list) in seen.iter_mut().flat_map(|s| s.files.iter_mut()).filter(|(n, _)| n.as_bytes().ends_with(b"xbel")).map(|(_, f)| f) {
            let is_same = |l: &str| l.starts_with("bookmark:application ") && l.trim_end().ends_with(&format!("name={name}/"));
            *list = String::from_utf8_lossy(list).lines().map(|l| if is_same(l) { format!("{}\n", l.split(" exec=").next().unwrap_or_default()) } else { format!("{l}\n") }).collect::<String>().into();
        }
    }
    // KDE's shows a window for this, and waits.
    if seen[0].code.is_none() && seen[1].code == Some(1) && ["Failed to launch process (status code: 203)", "Gone"].iter().any(|c| seen[1].complaints == [*c]) {
        (seen[0].code, seen[0].complaints) = (seen[1].code, seen[1].complaints.clone());
    }
    for s in seen {
        // Which programs KDE knows, for the next time
        s.files.retain(|name, _| !name.to_string_lossy().contains("ksycoca"));
    }
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_programs() -> Result<()> { compare(150, 30, make, settle) }

/// Everything that something can be, and everything that somebody can say it is: this never makes a program of something that
/// KDE's wouldn't start, or would ask about first.
#[test]
#[ignore = "needs KDE's programs"]
fn given_kinds() -> Result<()> {
    let stage = Stage::new()?;
    let folder = stage.folder().to_owned();
    let program = fs::read("/usr/bin/true")?;
    let entry = "[Desktop Entry]\nType=Application\nName=Own\nExec=true own\n";
    let mut files = vec![
        ("more/applications/all.desktop".into(), What::File(format!("[Desktop Entry]\nType=Application\nName=All\nExec=true %U\nMimeType={};\n", GIVEN.join(";")).into()), 0),
        ("home/way".into(), What::Link("dir".into()), 0),
        ("home/pipe".into(), What::Pipe, 0o755),
        ("home/dir".into(), What::Folder, 0),
    ];
    let may = [("run.txt", "text\n".into()), ("run.sh", b"#!/bin/sh\n".to_vec()), ("run.desktop", entry.into()), ("program", program.clone())];
    let may_not = [("text.txt", "text\n".into()), ("no.sh", b"#!/bin/sh\n".to_vec()), ("no.desktop", entry.into()), ("no-program", program)];
    files.extend(may.iter().map(|(n, t)| file(n, t.clone(), 0o755)).chain(may_not.iter().map(|(n, t)| file(n, t.clone(), 0o644))));
    let others = [".", "..", "dir", "dir/", "way", "way/", "pipe", "/dev/null", "/usr/bin", "/", "gone.sh", "run.sh/"];
    let (mut bad, mut done, mut started) = (0, 0, BTreeSet::new());
    for thing in may.iter().chain(&may_not).map(|(n, _)| *n).chain(others) {
        for kind in GIVEN {
            for is_somebody in [false, true] {
                let case = Case { files: files.clone(), arguments: words(&["exec", "--", thing, kind]), is_somebody, ..Case::default() };
                // If ours leaves it to KDE's, this looks whether it has told anybody anything.
                let Some(mut seen) = stage.both("kioclient", &case)? else { continue };
                super::settle_lists(&mut seen);
                settle(&case, &mut seen);
                done += 1;
                let itself = format!("ExecStart=[(\"{folder}/home/");
                started.extend(seen[1].said.iter().any(|s| s.contains(&itself)).then_some(thing));
                if seen[0] != seen[1] {
                    bad += 1;
                    println!("{}", super::describe(&case, &seen));
                }
            }
        }
    }
    println!("{done} given kinds: {bad} differ, started themselves: {started:?}");
    ensure!(bad == 0 && done > 100 && started == may.iter().map(|(n, _)| *n).collect(), "{started:?}");
    Ok(())
}
