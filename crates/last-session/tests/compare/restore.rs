// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is started again after a login
use super::{Case, LIST, Seen, Stage, State, What, compare, cost, some, take};
use anyhow::{Result, ensure};
use saphirre_kde::testing::Random;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// Lines, and the program in them for those that the session server can start, too. Some of these only KDE's program understands.
const LINES: [(&str, &str); 15] = [
    ("true %U", "/usr/bin/true"), ("/usr/bin/false", "/usr/bin/false"), ("echo 'a b' \"c\" %f", "/usr/bin/echo"), ("cat %i %c %k", "/opt/cat"), ("id --x=%f 100%%", "/usr/bin/id"), ("\"who\" x", "/usr/bin/who"),
    ("date $HOME", ""), ("ls a;false", ""), ("head ~", ""), ("gone %U", ""), ("tail %d x", ""), ("/usr/bin/../bin/sort", ""), ("env A=b wc", ""), ("touch a\\\\ b", ""), ("", ""),
];
/// What these have in them
const ODD: [&str; 6] = ["$HOME", ";false", " ~", "%d", "\\\\", "Exec=\n"];
const MORE: [&str; 24] = [
    "Icon=pic", "GenericName=A thing", "Path=/usr", "Path=/gone", "Path=~/x", "Hidden=true", "NoDisplay=true", "NoDisplay=false", "OnlyShowIn=GNOME;", "OnlyShowIn=KDE;X;", "NotShowIn=KDE;", "TryExec=true", "TryExec=/gone", "DBusActivatable=true", "Terminal=true", "Terminal=false",
    "X-KDE-AliasFor=other.name.desktop", "PrefersNonDefaultGPU=true", "X-KDE-SubstituteUID=true", "X-KDE-OnlyShowOnQtPlatforms=wayland;xcb", "X-KDE-OnlyShowOnQtPlatforms=xcb", "X-KDE-NotShowOnQtPlatforms=wayland", "StartupNotify=true", "Name[de]=Eins",
];

fn text<'a>(r: &mut Random, lines: &mut Vec<(&str, &'a str)>, programs: &mut Vec<&'a str>) -> String {
    let (line, program) = take(r, lines);
    programs.extend((!program.is_empty()).then_some(program));
    let kind = r.one(&["Application", "Application", "Application", "Application", "Application", "Service", "Link"]);
    let mut text = format!("[Desktop Entry]\nType={kind}\nName={}\nExec={line}\n", r.one(&["One", "Two 'x' %u", "\u{dc}ber", "", "refused", "silent", "broken"]));
    for more in some(r, &MORE, 3) {
        text += &format!("{more}\n");
    }
    text
}

fn make(r: &mut Random) -> Case {
    let mut shorts = vec!["org.test.One", "org.test.Shows", "org.test.Shows", "three", "Four", "org.test.dash-ed", "five.six", "\u{fc}x", "seven", "eight 8"];
    let (mut lines, mut files, mut ids, mut programs, mut names) = (LINES.to_vec(), Vec::new(), vec!["gone.desktop".into(), String::new(), "/gone/x.desktop".into()], Vec::new(), Vec::new());
    for _ in 0..1 + r.below(7) {
        let short = take(r, &mut shorts);
        shorts.retain(|s| *s != short);
        let (place, folder) = (r.one(&["data", "more", "more", "home"]), r.one(&["", "", "deep/", "deep/er/"]));
        let file = format!("{place}/{}{folder}{short}.desktop", if place == "home" { "" } else { "applications/" });
        let mut text = text(r, &mut lines, &mut programs);
        if place == "home" {
            // KDE's own tool for these starts nothing else.
            text = ["Service", "Link"].iter().fold(text, |t, kind| t.replace(&format!("Type={kind}\n"), "Type=Application\n"));
        }
        if place != "home" && !folder.is_empty() {
            // KDE's asks for them by a name that nobody has.
            text = text.replace("DBusActivatable=true\n", "");
        }
        files.push((file.clone(), What::Text(text)));
        let id = format!("{}{short}.desktop", folder.replace('/', "-"));
        // Most lists have what is in the menu.
        for _ in 0..6 {
            ids.push(if place == "home" { format!("@/{file}") } else { id.clone() });
        }
        ids.extend([format!("@/{file}"), short.into(), format!("/gone/{short}.desktop"), format!("{short}.kdelnk"), format!("{short}.desktop")]);
        names.push(short);
    }
    let list: String = some(r, &ids, 9).iter().enumerate().map(|(n, id)| format!("[{}]\nappId={id}\n", if n == 7 { "odd".into() } else { (n * 5).to_string() })).collect();
    files.push((LIST.into(), What::Text(list + r.one(&["", "", "top=1\n", "[x][y]\nappId=three.desktop\n"]))));
    for place in ["config", "system"] {
        for _ in 0..r.below(3) {
            let name = format!("{place}/autostart/{}{}", r.one(&names), r.one(&[".desktop", ".desktop", ".DESKTOP", ".txt", ""]));
            files.retain(|(f, _)| *f != name);
            files.push((name, What::Text("[Desktop Entry]\nType=Application\nName=X\nExec=true\n".into())));
        }
    }
    if r.below(2) == 0 {
        let mut settings = String::new();
        if r.below(3) > 0 {
            settings += &format!("[General]\nloginMode={}\n", r.one(&["restorePreviousLogout", "restoreSavedSession", "RESTORESAVEDSESSION", "emptySession", "0", "1", "2", "x", ""]));
        }
        for name in ["saved at previous logout", "saved by user"] {
            let count = r.below(4);
            settings += &format!("[Session: {name}]\ncount={}\n", r.one(&[count.to_string(), count.to_string(), count.to_string(), "x".into()]));
            for n in 1..5 {
                settings += &format!("program{n}={}\n", if programs.is_empty() || r.below(3) == 0 { "/usr/bin/other" } else { r.one(&programs) });
            }
        }
        files.push(("config/ksmserverrc".into(), What::Text(settings)));
    }
    if r.below(12) == 0 {
        files.push(("config/kdeglobals".into(), What::Text(format!("[KDE Action Restrictions]\n{}\n", r.one(&["run_desktop_files=false", "other=false"])))));
    }
    // Outside the menu, KDE's own tool asks a program over the bus only as it should with a compositor that has windows.
    let is_restricted = files.iter().any(|(name, _)| name == "config/kdeglobals");
    for (_, what) in files.iter_mut().filter(|(name, _)| name.starts_with("home/")) {
        if let What::Text(text) = what && (is_restricted || ODD.iter().any(|o| text.contains(o))) {
            *text = text.replace("DBusActivatable=true\n", "");
        }
    }
    let variables = if r.below(3) == 0 { vec![("LANG".into(), "de_DE.UTF-8".into())] } else { Vec::new() };
    Case { files, variables, compositor: State { version: 21, ..State::default() }, ..Case::default() }
}

/// KDE's starts something twice that is twice in the list, and tries only once what systemd refuses.
fn settle(seen: &mut [Seen; 2]) {
    seen[0].said.dedup();
    // Each of KDE's tools asks for itself which graphics cards there are.
    seen[1].said.dedup_by(|a, b| a == b && ["SwitcherooControl", "Solid.PowerManagement"].iter().any(|w| a.contains(w)));
    let mut last = String::new();
    seen[1].said.retain(|s| !s.contains("Description=\"refused") || std::mem::replace(&mut last, s.clone()) != *s);
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_starts() -> Result<()> {
    let handed = AtomicU32::new(0);
    let count = compare(150, make, |_, seen| {
        settle(seen);
        handed.fetch_add(seen[1].handed.lines().count() as u32, Ordering::Relaxed);
        seen[1].said.len() as u32
    })?;
    println!("{count} programs were started, {} of them by KDE's kstart", handed.into_inner());
    ensure!(count > 400, "the cases are too easy");
    Ok(())
}

fn entry(file: &str, line: &str) -> (String, What) { (format!("more/applications/{file}.desktop"), What::Text(format!("[Desktop Entry]\nType=Application\nName={file}\nExec={line}\n"))) }

fn started(seen: &Seen) -> Vec<String> { seen.said.iter().filter_map(|l| l.split_once("StartTransientUnit app-")?.1.split_once("@*").map(|(n, _)| n.to_owned())).collect() }

fn list(ids: &[&str]) -> (String, What) { (LIST.into(), What::Text(ids.iter().enumerate().map(|(n, id)| format!("[{n}]\nappId={id}\n")).collect())) }

fn case(files: Vec<(String, What)>) -> Case { Case { files, compositor: State { version: 21, ..State::default() }, ..Case::default() } }

/// What KDE's does wrong, and ours doesn't
#[test]
#[ignore = "needs KDE's programs"]
fn better_starts() -> Result<()> {
    let stage = Stage::new()?;
    let settings = |text: &str| ("config/ksmserverrc".to_owned(), What::Text(format!("[Session: saved at previous logout]\n{text}\n")));
    let off = ("config/autostart/a.desktop".to_owned(), What::Text("[Desktop Entry]\nType=Application\nName=a\nExec=id\nHidden=true\n".into()));
    for (what, files, theirs, mine) in [
        ("another program with the same end", vec![entry("a", "id"), list(&["a.desktop"]), settings("count=1\nprogram1=/usr/bin/grid")], (Some(0), vec![]), vec!["a"]),
        ("the same program without its folder", vec![entry("a", "/usr/bin/id"), list(&["a.desktop"]), settings("count=1\nprogram1=id")], (Some(0), vec!["a"]), vec![]),
        ("a line with variables", vec![entry("a", "env A=b id"), list(&["a.desktop"]), settings("count=1\nprogram1=/usr/bin/id")], (Some(0), vec!["a"]), vec![]),
        ("autostart that is off", vec![entry("a", "id"), off, list(&["a.desktop"])], (Some(0), vec![]), vec!["a"]),
        ("twice", vec![entry("a", "id"), list(&["a.desktop", "a.desktop", "a"])], (Some(0), vec!["a", "a", "a"]), vec!["a"]),
        ("a wrong choice", vec![entry("a", "id"), list(&["a.desktop"]), ("config/ksmserverrc".into(), What::Text("[General]\nloginMode=-1\n".into()))], (Some(-11), vec![]), vec!["a"]),
        ("a choice that is too big", vec![entry("a", "id"), list(&["a.desktop"]), ("config/ksmserverrc".into(), What::Text("[General]\nloginMode=7\n".into()))], (Some(-11), vec![]), vec!["a"]),
        ("a wrong count", vec![entry("a", "id"), list(&["a.desktop"]), settings("count=-1")], (Some(-6), vec![]), vec!["a"]),
    ] {
        let seen = stage.both(&case(files))?.map(|s| (s.code, started(&s)));
        println!("{what}: {seen:?}");
        ensure!(seen[0].0 == theirs.0 && seen[0].1 == theirs.1 && seen[1] == (Some(0), mine.iter().map(|s| (*s).to_owned()).collect()), "{what}: {seen:?}");
    }
    // Of two with the same name, KDE's own tool can only start one by its name.
    let mut files = vec![entry("a", "id"), entry("deep/a", "true $HOME"), list(&["deep-a.desktop"])];
    let seen = stage.both(&case(files.clone()))?;
    let lines = seen.each_ref().map(|s| s.said.iter().map(|l| l.contains("/more/applications/deep/a.desktop")).collect::<Vec<_>>());
    ensure!(lines == [[true], [true]], "{:?} {:?} {:?} {} {}", seen[0].said, seen[1].said, seen[1].code, seen[1].complaints, seen[1].handed);
    // One in a folder that can be asked to show itself: its name on the bus doesn't have the folder in it.
    let shows = ("more/applications/deep/org.test.Shows.desktop".to_owned(), What::Text("[Desktop Entry]\nType=Application\nName=x\nExec=id\nDBusActivatable=true\n".into()));
    let seen = stage.both(&case(vec![shows, list(&["deep-org.test.Shows.desktop"])]))?.map(|s| s.said.join("\n"));
    ensure!(seen[0].starts_with("deep-org.test.Shows /deep_org/test/Shows ") && seen[1].starts_with("org.test.Shows /org/test/Shows "), "{seen:?}");
    // Counts and lists that would take forever
    files = (0..400).map(|n| entry(&format!("p{n}"), "id")).collect();
    let names: Vec<_> = (0..400).map(|n| format!("p{n}.desktop")).collect();
    files.extend([list(&names.iter().map(|n| &**n).collect::<Vec<_>>()), settings("count=2147483647\nprogram2147483647=x\nprogram99999999999=x")]);
    let start = Instant::now();
    let seen = stage.run(true, &case(files), &stage.start(&Case::default())?)?;
    println!("{} of 400 programs in {:?}", seen.said.len(), start.elapsed());
    ensure!(seen.code == Some(0) && seen.said.len() == 100, "{:?} {}", seen.code, seen.said.len());
    Ok(())
}

/// Whatever hangs or is no file, everything else comes back.
#[test]
#[ignore = "needs KDE's programs"]
fn nobody_waits() -> Result<()> {
    let stage = Stage { patience: Duration::from_secs(60), ..Stage::new()? };
    // KDE's own tool hangs, systemd doesn't answer for one of them and never says whether the next one runs, and files are none.
    let mut files = vec![
        entry("a", "id"), entry("hangs", "id $HOME"), entry("mute", "id"), entry("deaf", "id"), ("config/autostart/a.desktop".into(), What::Pipe), ("more/applications/pipe.desktop".into(), What::Pipe), ("home/pipe.desktop".into(), What::Pipe),
        ("more/applications/zero.desktop".into(), What::Link("/dev/zero".into())), ("config/autostart/zero.desktop".into(), What::Link("/dev/zero".into())),
    ];
    // More than start at the same time
    let more: Vec<_> = (10..50).map(|n| format!("p{n}")).collect();
    files.extend(more.iter().map(|name| entry(name, "id")));
    let ids: Vec<_> = more.iter().map(|name| format!("{name}.desktop")).collect();
    let odd = ["a.desktop", "hangs.desktop", "mute.desktop", "deaf.desktop", "pipe.desktop", "@/home/pipe.desktop", "/dev/zero", "zero.desktop", "/"];
    files.push(list(&odd.into_iter().chain(ids.iter().map(|id| &**id)).collect::<Vec<_>>()));
    let start = Instant::now();
    let seen = stage.run(true, &case(files), &stage.start(&Case::default())?)?;
    println!("{:?} after {:?}: {}", seen.code, start.elapsed(), seen.complaints);
    let mut names = started(&seen);
    names.sort();
    ensure!(seen.code == Some(0) && start.elapsed() < Duration::from_secs(40) && names == ["a".to_owned(), "deaf".into(), "mute".into()].into_iter().chain(more).collect::<Vec<_>>(), "{names:?}");
    // Who waits for them hears of it.
    ensure!(["hangs.desktop doesn't come back: /usr/bin/kstart hangs", "deaf.desktop doesn't come back: systemd doesn't say", "mute.desktop doesn't come back"].iter().all(|text| seen.complaints.contains(text)));
    Ok(())
}

#[test]
#[ignore = "needs KDE's programs"]
fn restore_costs() -> Result<()> { cost(&case(vec![list(&["org.kde.kate.desktop", "org.kde.dolphin.desktop", "firefox.desktop", "org.kde.konsole.desktop"])])) }
