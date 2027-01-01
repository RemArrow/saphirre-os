// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is written down about the windows that there are
use super::{Case, Fate, LIST, Process, Seen, Stage, State, What, Window, compare, cost, some, take};
use anyhow::{Result, ensure};
use saphirre_kde::testing::Random;
use std::path::Path;
use std::time::{Duration, Instant};

struct Entry {
    /// Its name without the folder and the ending, and what it is called in lists
    short: String,
    id: String,
    file: String,
    name: String,
    class: String,
    line: String,
    /// The menu shows it.
    is_shown: bool,
}

/// Entries that all have other names, lines and kinds of windows, so that there is only one right answer
fn entries(r: &mut Random) -> (Vec<Entry>, Vec<(String, What)>) {
    let mut shorts = vec!["org.test.One", "org.test.Two", "three", "Four", "org.test.dash-ed", "five.six", "\u{fc}x", "seven", "eight 8"];
    let mut names = vec!["One thing", "Zwei", "Drei \"vier\"", "\u{dc}ber", "x=y", "Z", "org.name.A", "Eins", "Etwas", "Ding", "Dong", "Song"];
    let mut classes = vec!["alpha", "Beta", "gamma-ray", "org.class.D", "\u{c4}x", "with space", "a;b"];
    let mut lines = vec!["true", "/usr/bin/false", "echo hi", "/usr/bin/cat -x y", "id", "/opt/x/run", "run2 -a", "perl script", "date %u", "/single", "env A=b who", "head --x=/a/b", "tail /c/d"];
    let (mut all, mut files) = (Vec::new(), Vec::new());
    for _ in 0..r.below(6) {
        let (short, place, folder) = (take(r, &mut shorts), r.one(&["data", "more", "more"]), r.one(&["", "", "deep/", "deep/er/"]));
        for place in [place].into_iter().chain((place == "data" && r.below(2) == 0).then_some("more")) {
            let file = format!("{place}/applications/{folder}{short}.desktop");
            let mut entry = Entry { short: short.into(), id: format!("{}{short}.desktop", folder.replace('/', "-")), file: file.clone(), name: take(r, &mut names).into(), class: String::new(), line: take(r, &mut lines).into(), is_shown: true };
            let mut text = format!("[Desktop Entry]\nType=Application\nName={}\nExec={}\n", entry.name, entry.line);
            if r.below(5) == 0 {
                entry.name = take(r, &mut names).into();
                text += &format!("Name[de]={}\n", entry.name);
            }
            if r.below(3) == 0 && !classes.is_empty() {
                entry.class = if r.below(4) == 0 { short.into() } else { take(r, &mut classes).into() };
                text += &format!("StartupWMClass={}\n", entry.class);
            }
            if r.below(4) == 0 {
                let more = r.one(&["NoDisplay=true", "Hidden=true", "OnlyShowIn=GNOME;", "OnlyShowIn=KDE;", "NotShowIn=KDE;", "TryExec=/gone", "X-KDE-OnlyShowOnQtPlatforms=xcb", "Type=Link"]);
                entry.is_shown = more == "OnlyShowIn=KDE;";
                text += &format!("{more}\n");
            }
            files.push((file, What::Text(text)));
            all.push(entry);
        }
    }
    (all, files)
}

fn other_case(r: &mut Random, text: &str) -> String { r.one(&[text.to_owned(), text.to_owned(), text.to_lowercase(), text.to_uppercase()]) }

fn process(r: &mut Random, all: &[Entry], files: &mut Vec<(String, What)>) -> Process {
    let line = if all.is_empty() || r.below(4) == 0 { "/usr/bin/other thing".into() } else { all[r.below(all.len() as u64) as usize].line.clone() };
    let line = format!("{}{line}{}", r.one(&["", "", "/usr/lib/", "perl ", "/usr/bin/perl /home/", "perl perl "]), r.one(&["", "", " more", " --a /b/c"]));
    let mut variables = vec![("A".into(), "b".into())];
    for name in some(r, &["BAMF_DESKTOP_FILE_HINT", "APPDIR", "OTHER"], 2) {
        let any = |r: &mut Random| if all.is_empty() { "gone".into() } else { all[r.below(all.len() as u64) as usize].short.clone() };
        let value = if name != "APPDIR" {
            if all.is_empty() || r.below(4) == 0 { "/gone".into() } else { format!("@/{}", all[r.below(all.len() as u64) as usize].file) }
        } else {
            let folder = format!("home/app{}", files.len());
            for _ in 0..r.below(3) {
                let file = format!("{folder}/{}{}", any(r), r.one(&[".desktop", ".desktop", ".DESKTOP", ".txt"]));
                // Of two whose names only differ in small and capital letters, KDE's takes any.
                if files.iter().any(|(f, _)| f.to_lowercase() == file.to_lowercase()) {
                    continue;
                }
                files.push((file, What::Text(format!("[Desktop Entry]\nType={}\nName=App\nExec=x\n", r.one(&["Application", "Application", "Link"])))));
            }
            format!("@/{folder}")
        };
        if variables.iter().all(|(n, _)| n != name) {
            variables.push((name.to_owned(), value));
        }
    }
    Process { words: line.split(' ').map(str::to_owned).collect(), variables }
}

fn window(r: &mut Random, all: &[Entry], files: &mut Vec<(String, What)>, processes: usize) -> Window {
    let mut window = Window { process: r.below(processes as u64 + 1) as u32, ..Window::default() };
    window.fate = r.one(&[Fate::Stays, Fate::Stays, Fate::Stays, Fate::Stays, Fate::Changes, Fate::Goes, Fate::GoesLater, Fate::IsUnknown]);
    (window.program, window.class) = (r.one(&["unknown", "unknown", "", "/gone", "/usr/bin"]).into(), r.one(&["", "unknown"]).into());
    if all.is_empty() || r.below(4) == 0 {
        return window;
    }
    let entry = &all[r.below(all.len() as u64) as usize];
    window.program = match r.below(10) {
        0 => format!("@/{}", entry.file),
        1 => format!("@/{}", entry.file.trim_end_matches(".desktop")),
        2 => {
            let file = format!("home/{}{}.desktop", r.one(&["", "", "other"]), entry.short);
            files.push((file.clone(), What::Text(format!("[Desktop Entry]\nType={}\nName=X\nExec=x\n", r.one(&["Application", "Application", "Link"])))));
            format!("@/{file}")
        }
        3 => other_case(r, &entry.name),
        4 if !entry.class.is_empty() => other_case(r, &entry.class),
        5 | 6 => other_case(r, &entry.short),
        7 => "unknown".into(),
        _ => entry.short.clone(),
    };
    if r.below(3) == 0 {
        let other = &all[r.below(all.len() as u64) as usize];
        // Who has its own name belongs to nobody else for ours.
        let is_named = all.iter().any(|e| e.is_shown && e.id == format!("{}.desktop", window.program));
        if !is_named || other.id == format!("{}.desktop", window.program) {
            window.class = other_case(r, &other.class);
        }
    }
    window
}

fn make(r: &mut Random) -> Case {
    let (all, mut files) = entries(r);
    let processes: Vec<_> = (0..r.below(4)).map(|_| process(r, &all, &mut files)).collect();
    let windows: Vec<_> = (0..r.below(13)).map(|_| window(r, &all, &mut files, processes.len())).collect();
    let mut names: Vec<_> = files.iter().map(|(n, _)| n.clone()).collect();
    names.sort();
    names.dedup();
    let mut files: Vec<_> = names.into_iter().filter_map(|n| files.iter().rfind(|(f, _)| *f == n).cloned()).collect();
    if r.below(3) == 0 {
        let ids: Vec<_> = all.iter().map(|e| e.id.clone()).chain(["gone".into(), String::new()]).collect();
        files.push(("config/ksmserverrc".into(), What::Text(format!("[General]\nexcludeApps={}\n", some(r, &ids, 3).join(r.one(&[",", ":", ",:"]))))));
    }
    if r.below(2) == 0 {
        let old = ["top=1\n", "[0]\nappId=old.desktop\n", "[1]\nappId=x\nmore=y\n", "[12]\nappId=old.desktop\n", "[7][inside]\na=b\n", "[odd][deep][er]\na[$e]=$HOME\n", "[2][$i]\nappId=stays\n", "[3]\nappId[$i]=stays\n", "nonsense\n", "[empty]\n"];
        files.push((LIST.into(), What::Text(some(r, &old, 5).concat())));
    }
    let variables = if r.below(3) == 0 { vec![("LANG".into(), "de_DE.UTF-8".into())] } else { Vec::new() };
    Case { saves: true, files, compositor: State { windows, version: r.one(&[0, 12, 13, 15, 16, 17, 20, 21, 21, 21, 21]), is_mute: false, ..State::default() }, processes, variables }
}

fn saved(seen: &Seen) -> Vec<String> {
    let text = seen.files.get(Path::new(LIST)).map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned()).unwrap_or_default();
    text.lines().filter_map(|l| l.strip_prefix("appId=").map(str::to_owned)).collect()
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_lists() -> Result<()> {
    let count = compare(150, make, |_, seen| saved(&seen[1]).len() as u32)?;
    println!("{count} programs were written down");
    ensure!(count > 400, "the cases are too easy");
    Ok(())
}

fn entry(file: &str, more: &str) -> (String, What) { (format!("more/applications/{file}.desktop"), What::Text(format!("[Desktop Entry]\nType=Application\nName={file}\nExec=true\n{more}\n"))) }

fn one_window(files: &[(String, What)], program: &str, class: &str, words: &[&str]) -> Case {
    let windows = vec![Window { program: program.into(), class: class.into(), process: u32::from(!words.is_empty()), ..Window::default() }];
    let processes = if words.is_empty() { Vec::new() } else { vec![Process { words: words.iter().map(|w| (*w).to_owned()).collect(), ..Process::default() }] };
    Case { saves: true, files: files.to_vec(), compositor: State { windows, version: 21, is_mute: false, ..State::default() }, processes, ..Case::default() }
}

/// What KDE's does wrong, and ours doesn't
#[test]
#[ignore = "needs KDE's programs"]
fn better_lists() -> Result<()> {
    let stage = Stage::new()?;
    for (files, program, class, words, theirs, mine) in [
        // Like Gwenview and its helper for cameras
        (vec![entry("org.a.View", ""), entry("org.a.Helper", "NoDisplay=true\nStartupWMClass=view")], "org.a.View", "view", &[] as &[&str], Some("org.a.Helper.desktop"), "org.a.View.desktop"),
        (vec![entry("wine/Steam/x", ""), entry("other/x", "NoDisplay=true")], "wine-Steam-x", "", &[], None, "wine-Steam-x.desktop"),
        (vec![entry("a#b", "")], "a#b", "", &[], None, "a#b.desktop"),
        (vec![entry("a%20b", "")], "a%20b", "", &[], None, "a%20b.desktop"),
        (vec![entry("x", "NotShowIn=KDE;"), entry("deep/x", "StartupWMClass=y")], "y", "", &[], Some("x.desktop"), "deep-x.desktop"),
    ] {
        let seen = stage.both(&one_window(&files, program, class, words))?.map(|s| (s.code, saved(&s)));
        let wanted = [theirs.into_iter().collect::<Vec<_>>(), vec![mine]].map(|l| (Some(0), l.into_iter().map(str::to_owned).collect::<Vec<_>>()));
        ensure!(seen == wanted, "{program}: {seen:?}");
    }
    // Nothing of an old list is left.
    let old = (LIST.to_owned(), What::Text("[1]\nappId[de]=z\nx[$d]\n".into()));
    let [t, m] = stage.both(&one_window(&[entry("a", ""), old], "a", "", &[]))?.map(|s| String::from_utf8_lossy(&s.files[Path::new(LIST)].1).into_owned());
    ensure!(t.contains("appId[de]=z") && t.contains("x[$d]") && m == "[0]\nappId=a.desktop\n", "{t:?} {m:?}");
    // With several that fit, it is always the same one: one that the menu shows.
    let files = [entry("a", "NoDisplay=true\nStartupWMClass=x"), entry("c", "StartupWMClass=x"), entry("b", "StartupWMClass=x")];
    let mut theirs = Vec::new();
    for _ in 0..30 {
        let [t, m] = stage.both(&one_window(&files, "x", "", &[]))?.map(|s| saved(&s));
        ensure!(m == ["b.desktop"], "{m:?}");
        theirs.extend(t);
    }
    theirs.sort();
    theirs.dedup();
    println!("KDE's takes any of {theirs:?}");
    ensure!(theirs.len() > 1);
    for words in [&["perl"] as &[&str], &["/usr/bin/perl"], &["perl", "perl"]] {
        let [t, m] = stage.both(&one_window(&[entry("a", "")], "unknown", "", words))?;
        println!("{words:?}: KDE's ends with {:?}, ours with {:?}", t.code, m.code);
        ensure!(t.code.is_some_and(|c| c < 0) && m.code == Some(0), "{:?} {:?}", t.code, m.code);
    }
    Ok(())
}

/// Nothing that windows say can keep somebody from logging out, and without an answer the list stays as it is.
#[test]
#[ignore = "needs KDE's programs"]
fn nothing_hangs() -> Result<()> {
    let stage = Stage::new()?;
    let old = (LIST.to_owned(), What::Text("[0]\nappId=old.desktop\n".into()));
    let mut case = one_window(&[entry("a", ""), old, ("home/pipe.desktop".into(), What::Pipe)], "@/home/pipe.desktop", "", &[]);
    case.compositor.windows.push(Window { program: "a".into(), ..Window::default() });
    let seen = stage.run(true, &case, &stage.start(&case)?)?;
    ensure!(seen.code == Some(0) && saved(&seen) == ["a.desktop"], "{:?} {}", seen.code, seen.complaints);
    case.compositor.is_mute = true;
    let start = Instant::now();
    let seen = stage.run(true, &case, &stage.start(&case)?)?;
    ensure!(seen.code == Some(1) && saved(&seen) == ["old.desktop"] && start.elapsed() < Duration::from_secs(13), "{:?} {} {:?}", seen.code, seen.complaints, start.elapsed());
    println!("a silent compositor: {}", seen.complaints.trim());
    // Without any compositor
    case.variables.push(("WAYLAND_DISPLAY".into(), "/gone".into()));
    let seen = stage.run(true, &case, &stage.start(&case)?)?;
    ensure!(seen.code == Some(1) && saved(&seen) == ["old.desktop"], "{:?} {}", seen.code, seen.complaints);
    Ok(())
}

/// In the real compositor, with real windows. It has to tell us about them although we are no program of KDE's.
#[test]
#[ignore = "needs KDE's programs"]
fn real_windows() -> Result<()> {
    use std::fs::File;
    use std::process::{Command, Stdio};
    use std::thread::sleep;
    let stage = Stage::new()?;
    let log = stage.world.folder.join("log");
    let out = File::create(&log)?;
    let options = ["--virtual", "--no-lockscreen", "--no-global-shortcuts", "--socket", "wayland-real"];
    let mut compositor = stage.world.command("/usr/bin/kwin_wayland").args(options).stdout(out.try_clone()?).stderr(out).spawn()?;
    let mut programs = Vec::new();
    let result = (|| {
        let socket = Path::new("/tmp/wayland-real");
        (0..300).take_while(|_| !socket.exists()).for_each(|_| sleep(Duration::from_millis(100)));
        for name in ["gwenview", "kate", "ark"] {
            programs.push(stage.world.command(&format!("/usr/bin/{name}")).env_remove("LD_PRELOAD").env("WAYLAND_DISPLAY", socket).env("QT_QPA_PLATFORM", "wayland").stdout(Stdio::null()).stderr(Stdio::null()).spawn()?);
        }
        let mut lists = [Vec::new(), Vec::new()];
        for _ in 0..40 {
            sleep(Duration::from_millis(500));
            for (is_ours, list) in [false, true].into_iter().zip(&mut lists) {
                let case = Case { saves: true, ..Case::default() };
                let status = stage.command(is_ours, &case, socket).env("XDG_DATA_DIRS", "/usr/share").stderr(Stdio::null()).status()?;
                ensure!(status.success(), "{status}");
                *list = stage.world.read(LIST).unwrap_or_default().lines().filter_map(|l| l.strip_prefix("appId=").map(str::to_owned)).collect();
                list.sort();
            }
            if lists.iter().all(|l| l.len() == 3) {
                break;
            }
        }
        println!("KDE's: {:?}\nours: {:?}", lists[0], lists[1]);
        ensure!(lists[1] == ["org.kde.ark.desktop", "org.kde.gwenview.desktop", "org.kde.kate.desktop"], "{}", std::fs::read_to_string(&log)?);
        Ok(())
    })();
    for mut child in programs.into_iter().chain([std::mem::replace(&mut compositor, Command::new("true").spawn()?)]) {
        _ = child.kill();
        _ = child.wait();
    }
    _ = compositor.wait();
    result
}

#[test]
#[ignore = "needs KDE's programs"]
fn save_costs() -> Result<()> {
    let windows = ["org.kde.kate", "org.kde.dolphin", "firefox", "org.kde.konsole", "unknown"].map(|p| Window { program: p.into(), ..Window::default() });
    cost(&Case { saves: true, compositor: State { windows: windows.into(), version: 21, is_mute: false, ..State::default() }, ..Case::default() })
}
