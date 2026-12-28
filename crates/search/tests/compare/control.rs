// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `balooctl6` and `balooshow6` next to KDE's: what they say, and what happens to the index, the settings and the service.
//! Different on purpose:
//! - `config` keeps a folder on the list that doesn't count because of another one. KDE's forgets it with the next change, so
//!   that it's in the index when the other one goes. Such cases are only looked at from our side.
//! - `index` looks again at a file that has changed since, or that is somewhere else now. KDE's says that it knows it.
//! - `indexSize` counts all pages of the file.
use super::tools::{Asked, change_some, command, everything, german, index_all, odd_names, share_index, show_cost, speak, spread_times};
use super::*;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::process::Child;

const CONTROL: &str = "balooctl6";
const SHOW: &str = "balooshow6";

/// The numbers of files in the index
fn numbers(side: &Side) -> Result<Vec<u64>> { Ok(side.dump()?.keys().filter(|k| k.0 == "idfilename").filter_map(|k| Some(u64::from_ne_bytes(k.1[..].try_into().ok()?))).collect()) }

/// Every path that the index knows
fn paths(side: &Side) -> Result<Vec<PathBuf>> { Ok(paths_of(&side.dump()?).into_iter().map(|(_, path)| path).collect()) }

/// The same with the numbers of the files
fn paths_of(all: &Dump) -> Vec<(Vec<u8>, PathBuf)> {
    let names: BTreeMap<_, _> = all.iter().filter(|(k, _)| k.0 == "idfilename").map(|(k, values)| (&k.1[..], &values[0])).collect();
    names.iter().map(|(id, value)| {
        let (mut next, mut path) = (Some(*value), Vec::new());
        while let Some(value) = next {
            path = [&b"/"[..], &value[8..], &path].concat();
            next = names.get(&value[..8]).copied();
        }
        (id.to_vec(), OsString::from_vec(path).into())
    }).collect()
}

/// What the index knows from before a change, or by another name: its files have these numbers on the disk.
fn old_ones(side: &Side, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let all = side.dump()?;
    let names: BTreeMap<_, _> = paths_of(&all).into_iter().collect();
    let is_old = |file: &&PathBuf| fs::symlink_metadata(file).is_ok_and(|now| {
        let times = [(now.mtime() as u32).to_ne_bytes(), (now.ctime() as u32).to_ne_bytes()].concat();
        let known = names.iter().find(|(id, _)| id[4..] == (now.ino() as u32).to_ne_bytes());
        known.is_some_and(|(id, path)| path != *file || all.get(&("documenttimedb", id.clone())).is_none_or(|t| t[0] != times))
    });
    Ok(files.iter().filter(is_old).cloned().collect())
}

/// Writes into the index that nobody has read some files yet, and that others can't be read. That is hard to bring about.
fn mark(side: &Side, unread: &[u64], failed: &[u64]) -> Result<()> {
    let store = Store::open(&side.data.join("baloo"))?;
    let mut change = store.change()?;
    for (table, ids) in [(store::Table::Unread, unread), (store::Table::Failed, failed)] {
        for id in ids {
            change.put(table, &id.to_ne_bytes(), b"")?;
        }
    }
    change.commit()
}

#[test]
#[ignore = "needs KDE's program"]
fn same_controls() -> Result<()> {
    let place = place("controls")?;
    let home = place.join("home");
    let mut random = Random(std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1));
    library(&home, &mut random)?;
    odd_names(&home)?;
    fs::write(home.join("broken.pdf"), "this isn't one")?;
    fs::write(home.join("empty.txt"), "")?;
    fs::write(home.join("song.mp3"), song("A title: with, signs", "Nobody"))?;
    spread_times(&home, &mut random)?;
    let mut sides = [Side::new(&home, "")?, Side::new(&home, "")?];
    let german = german()?;

    let mut asked = Asked::new(&mut sides, &home);
    // Without a service, `suspend`, `resume` and `check` say the same, and ours also why nobody has heard it.
    let without: [&[&str]; 10] = [&["status"], &["status", "."], &["-f", "json", "status"], &["failed"], &["indexSize"], &["index"], &["index", "cat.txt"], &["clear"], &["clear", "cat.txt"], &["purge"]];
    for words in without {
        asked.ask(CONTROL, words)?;
    }
    for words in [&["cat.txt"][..], &["-x", "5"], &["-i", "5"], &["-i", "-d", "0", "5"]] {
        asked.ask(SHOW, words)?;
    }
    asked.end("without an index")?;

    index_all(&mut sides)?;
    share_index(&mut sides, true);
    let fixed: [&[&str]; 33] = [
        &[], &["--help"], &["--help-all"], &["-v"], &["-hv"], &["--no"], &["-f"], &["-fx", "status"], &["nothing"], &["Status"], &["status"], &["status", "-f", "json"], &["status", "-f", "strange"], &["-f=simple", "status", "."], &["-fjson", "status", "nothing"], &["failed"], &["failed", "x"], &["indexSize"],
        &["status", "", ".", "..", "/", "/etc/passwd", "/dev/null", "/nowhere"], &["status", "link to cat", "broken cat", "folder link", "folder link/", "./deep/../deep/er/"], &["config"], &["config", "help"], &["config", "nothing"], &["config", "ls"], &["config", "show", "Hidden"], &["config", "list", "x"], &["config", "add"], &["config", "rm"], &["config", "remove", "x"], &["config", "set"], &["config", "set", "x"], &["config", "set", "Hidden", "yes"], &["config", "ls", "excludeFilters"],
    ];
    let shows: [&[&str]; 19] = [&[], &["--help"], &["--help-all"], &["--version"], &["-v"], &["-hx=1"], &["."], &["nothing"], &["0"], &["12"], &["0x12"], &["-3"], &["1e5"], &[""], &["/etc/passwd"], &["-i", "-d", "5", "7", "x", "-3"], &["-i", "-d", "x", "7"], &["-id5", "0x7"], &["link to cat", "broken cat", "folder link", "folder link/"]];
    let all = everything(&home)?;
    let known = numbers(&sides[0])?;
    let mut asked = Asked::new(&mut sides, &home);
    // Some tables are empty now. People can choose among three kinds of units.
    for kind in 0..4 {
        for side in asked.sides.iter() {
            side.world.write("config/kdeglobals", &format!("[Locale]\nBinaryUnitDialect={kind}\n"))?;
        }
        for words in [["indexSize"], ["status"], ["failed"]] {
            asked.ask(CONTROL, &words)?;
        }
    }
    for side in asked.sides.iter() {
        fs::remove_file(side.world.folder.join("config/kdeglobals"))?;
    }
    for language in [&[][..], &german] {
        speak(asked.sides, language);
        // At first only some, and then more than `failed` shows
        let (unread, failed) = if language.is_empty() { (&known[..known.len() / 5], &known[known.len() / 2..known.len() * 3 / 4]) } else { (&known[..0], &known[..]) };
        mark(&asked.sides[0], unread, failed)?;
        for words in fixed {
            asked.ask(CONTROL, words)?;
        }
        for words in shows {
            asked.ask(SHOW, words)?;
        }
        for _ in 0..150 {
            let files = (0..=random.below(3)).map(|_| {
                let path = random.one(&all);
                // Also with other ways to write a path
                match random.below(4) {
                    0 => path.strip_prefix(&home).map(Path::to_owned).unwrap_or_default().into_os_string(),
                    1 => [path.as_os_str(), OsStr::new("/")].into_iter().collect(),
                    2 => home.join("deep/..").join(&path).into_os_string(),
                    _ => path.into_os_string(),
                }
            }).collect::<Vec<_>>();
            let format = random.one(&["--format=simple", "--format=json", "--format=multiline"]);
            asked.ask(CONTROL, &[&[OsString::from("status"), format.into()][..], &files].concat())?;
            let more: &[&str] = random.one(&[&[][..], &["-x"]]);
            asked.ask(SHOW, &[&more.iter().map(OsString::from).collect::<Vec<_>>()[..], &files].concat())?;
            let id = random.one(&known);
            let (device, inode) = (id as u32, id >> 32);
            let words = random.one(&[vec![id.to_string()], vec![format!("{id:x}")], vec![format!("0x{id:X}"), "-x".into()], vec!["-i".into(), "-d".into(), device.to_string(), inode.to_string()], vec!["-xid".into(), format!("{device:x}g"), inode.to_string()], vec!["-xid".into(), format!("0x{device:x}"), format!("0x{inode:x}")]]);
            asked.ask(SHOW, &words)?;
        }
    }
    asked.end("status and files")?;
    speak(&mut sides, &[]);

    // On a screen, it has colours.
    let screens = both(&mut sides, |which, side| {
        let program = ["/usr/bin/balooshow6", "/tmp/tools/balooshow6"][which];
        Ok(side.world.command("script").args(["-qec", &format!("{program} -x song.mp3"), "/dev/null"]).current_dir(&home).stdin(Stdio::null()).output()?.stdout.escape_ascii().to_string())
    })?;
    let lines = screens.each_ref().map(|s| { let mut lines: Vec<_> = s.split("\\n").collect(); lines.sort_unstable(); lines });
    ensure!(lines[0] == lines[1] && screens[0].contains("\\x1b[0;31m"), "{screens:#?}");
    share_index(&mut sides, false);
    Ok(())
}

/// Files that change under the names that the index knows, and what single files do to it
#[test]
#[ignore = "needs KDE's program"]
fn same_entries() -> Result<()> {
    let place = place("entries")?;
    let (home, outside) = (place.join("home"), place.join("outside"));
    let mut random = Random(std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1));
    library(&home, &mut random)?;
    odd_names(&home)?;
    fs::create_dir_all(outside.join(".hidden/deep"))?;
    for name in ["a cat.txt", ".hidden/dog.md", ".hidden/deep/code.py", "x.o", "empty", "ünï.txt", "new\nline.txt", "comma, dollar $HOME \\back.txt"] {
        fs::write(outside.join(name), if name == "empty" { String::new() } else { format!("one cat, and two dogs{END}") })?;
    }
    fs::write(outside.join("song.mp3"), song("Outside", "Nobody"))?;
    fs::write(outside.join("picture.png"), picture(30, 40))?;
    spread_times(&home, &mut random)?;
    let mut sides = [Side::new(&home, "")?, Side::new(&home, "")?];
    index_all(&mut sides)?;
    both(&mut sides, |_, side| side.stop())?;
    let known = paths(&sides[1])?;
    let mut files: Vec<PathBuf> = known.into_iter().filter(|f| f.is_file()).collect();
    // Ours writes the same as the service. KDE's goes by the name alone, and some of the names are wrong.
    let before = sides[1].dump()?;
    let one = |what: &str| {
        let mut command = command(&sides[1], 1, CONTROL);
        command.arg(what).args(&files).stdout(Stdio::null());
        command
    };
    for has_accident in [true, false] {
        ensure!(one("clear").status()?.success() && sides[1].dump()? != before);
        let (start, mut child) = (Instant::now(), one("index").spawn()?);
        if has_accident {
            // Somebody ends the reader in the middle of its work. Then only the file that it was reading may be missing.
            let children = format!("/proc/{0}/task/{0}/children", child.id());
            let reader = loop {
                if let Some(id) = fs::read_to_string(&children)?.split_whitespace().next().and_then(|id| id.parse().ok()) {
                    break id;
                }
                ensure!(start.elapsed() < Duration::from_secs(20), "no reader");
                thread::sleep(Duration::from_millis(1));
            };
            thread::sleep(Duration::from_millis(70));
            rustix::process::kill_process(rustix::process::Pid::from_raw(reader).context("reader")?, rustix::process::Signal::KILL)?;
        }
        ensure!(child.wait()?.success());
        let (took, now) = (start.elapsed(), sides[1].dump()?);
        let failed: Vec<_> = now.keys().filter(|k| k.0 == "failediddb").map(|k| k.1.clone()).collect();
        let others = |dump: &Dump| dump.iter().filter(|(k, _)| k.0 == "docterms" && !failed.contains(&k.1)).map(|(k, v)| (k.clone(), v.clone())).collect::<Dump>();
        let all = if has_accident { differences(&[others(&before), others(&now)]) } else { differences(&[before.clone(), now]) };
        ensure!(all.is_empty() && failed.len() <= usize::from(has_accident), "{} files again, {} failed, {} differ\n{}", files.len(), failed.len(), all.len(), all[..all.len().min(8)].join("\n"));
        eprintln!("{} files out of the index and into it again after {took:?}, {} failed, 0 differ", files.len(), failed.len());
    }
    // Some of the files are known by other names now, or not there any more.
    eprintln!("{} files change", change_some(&home, &mut random)?);
    let is_right = |file: &PathBuf| file.is_file() && file.extension().is_none_or(|e| ["txt", "md", "mp3", "png", "conf"].iter().any(|right| e == *right));
    files = everything(&home)?.into_iter().filter(is_right).collect();
    files.extend(everything(&outside)?.into_iter().filter(is_right));
    files.extend([home.join("link to cat"), home.join("nothing"), "nothing".into()]);
    // Those that are only in the index
    let known = paths(&sides[0])?;
    let is_empty = |path: &PathBuf| !known.iter().any(|other| other != path && other.starts_with(path));
    files.extend(known.iter().filter(|p| !p.exists() && is_empty(p)).cloned());
    let old = old_ones(&sides[1], &files)?;
    let current: Vec<PathBuf> = files.iter().filter(|f| !old.contains(f)).cloned().collect();
    let mut wrong = Vec::new();
    for round in 0..40 {
        let what = random.one(&["index", "index", "clear"]);
        let files = if what == "index" { &current } else { &files };
        let words: Vec<OsString> = std::iter::once(what.into()).chain((0..=random.below(6)).map(|_| random.one(files).into_os_string())).collect();
        let mut asked = Asked::new(&mut sides, &home);
        asked.ask(CONTROL, &words)?;
        wrong.append(&mut asked.wrong);
        let all = differences(&both(&mut sides, |_, side| side.dump())?);
        if !all.is_empty() {
            wrong.push(format!("round {round}, {words:?}: {} differ\n{}", all.len(), all.iter().take(8).cloned().collect::<Vec<_>>().join("\n")));
            // So that the next round begins with the same again
            fs::copy(sides[0].data.join("baloo/index"), sides[1].data.join("baloo/index"))?;
        }
    }
    eprintln!("40 rounds with single files, {} differ", wrong.len());
    ensure!(wrong.is_empty(), "{}", wrong[..wrong.len().min(8)].join("\n\n"));

    // Ours looks at all others again, and then nothing about them is old.
    let done = command(&sides[1], 1, CONTROL).arg("index").args(&old).output()?;
    let left = old_ones(&sides[1], &old)?;
    let missing: Vec<_> = { let known = paths(&sides[1])?; old.iter().filter(|f| !known.contains(f)).collect() };
    ensure!(done.status.success() && !old.is_empty() && left.is_empty() && missing.is_empty(), "{left:?} are still old, {missing:?} are missing");
    eprintln!("{} files that have changed are in our index again", old.len());

    // A folder goes with everything in it. In KDE's, what was inside stays without a place.
    let folder = home.join("deep");
    let left = both(&mut sides, |which, side| {
        let done = command(side, which, CONTROL).arg("clear").arg(&folder).output()?;
        ensure!(done.status.success());
        let all = side.dump()?;
        let has = |id: &[u8]| id == [0; 8] || all.contains_key(&("idfilename", id.to_vec()));
        Ok(all.iter().filter(|(k, v)| k.0 == "idfilename" && !has(&v[0][..8])).count())
    })?;
    ensure!(left[0] > 0 && left[1] == 0, "{left:?} files have no place");
    Ok(())
}

/// The settings that a command wrote. When nothing is left in them, KDE's wants to remove the file, but an empty one stays.
fn settings(side: &Side) -> Option<String> { side.world.read("config/baloofilerc").filter(|text| !text.is_empty()) }

const VERSION: &str = "exclude filters version";

/// The folders on the list of those that don't belong into the index, as they are written down
fn without(side: &Side) -> BTreeSet<String> {
    let text = settings(side).unwrap_or_default();
    let list = text.lines().find(|l| l.starts_with("exclude folders")).and_then(|l| l.split_once('=')).map_or("", |(_, list)| list);
    list.split(',').filter(|one| !one.is_empty()).map(|one| one.trim_end_matches('/').to_owned()).collect()
}

/// Ours goes on with KDE's settings.
fn follow(sides: &[Side; 2]) -> Result<()> {
    let mut text = settings(&sides[0]).unwrap_or_default();
    if text.contains("\nexclude filters") && !text.contains(VERSION) {
        text = text.replacen("[General]\n", &format!("[General]\n{VERSION}=9\n"), 1);
    }
    sides[1].world.write("config/baloofilerc", &text)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_config() -> Result<()> {
    let mut random = Random(std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1));
    let german = german()?;
    let (mut count, mut kept) = (0, 0);
    for round in 0..4 {
        let home = place(&format!("config-{round}"))?.join("home");
        for file in ["a.txt", "b.o", "c.md", ".hidden/x.txt", "docs/one.md", "docs/two.o", "docs/old/three.txt", "Ünï/ß.txt", "node_modules/m.js", "x y/z.py", "po/de.po", "long name/x.txt"] {
            let file = home.join(file);
            fs::create_dir_all(file.parent().context("folder")?)?;
            fs::write(&file, format!("some text{END}\n"))?;
        }
        let start = ["", "[General]\nexclude filters=*.md,po\nexclude filters version=9\nindex hidden folders=true\n", "[General]\nfolders[$e]=$HOME/docs,$HOME/gone/\nexclude folders[$e]=$HOME/docs/old\nexclude mimetypes=text/plain\n", "[General]\nonly basic indexing=true\nexclude filters=\nexclude filters version=9\n[Basic Settings]\nIndexing-Enabled=true\n"][round];
        let mut sides = [Side::new(&home, start)?, Side::new(&home, start)?];
        let heard = both(&mut sides, |_, side| {
            let (bus, all) = (side.world.session.connect()?, Arc::new(Mutex::new(Vec::new())));
            let (messages, heard) = (MessageIterator::for_match_rule(MatchRule::builder().msg_type(zbus::message::Type::Signal).interface("org.kde.kconfig.notify")?.build(), &bus, Some(10_000))?, all.clone());
            thread::spawn(move || {
                for message in messages.flatten() {
                    let news = message.body().deserialize::<BTreeMap<String, Vec<Vec<u8>>>>();
                    heard.lock().expect("list").push(format!("{:?} {news:?}", message.header().path().map(ToString::to_string)));
                }
            });
            Ok((bus, all))
        })?;
        let folder = home.to_string_lossy().into_owned();
        // KDE's service forgets folders directly below the root, such as /opt.
        let folders = ["$HOME", "$HOME/docs", "$HOME/docs/", "docs", "docs/old//", "docs/../docs", ".", "x y", "Ünï", "nothing", "a.txt", ".hidden", "$HOME/docs/old", "", "/etc/xdg", "long name", "node_modules", "gone", "/etc/skel/"];
        let values = ["*.md", "*.o", "po", "x,*.y", "a b", "", "*.txt", "*~", "ü*", "\\"];
        let kinds = ["text/plain", "text/css", "application/xml", "application/x-ipynb+json", "image/png", ""];
        if round % 2 == 1 {
            speak(&mut sides, &german);
        }
        let mut wrong = Vec::new();
        for _ in 0..120 {
            count += 1;
            let what = random.one(&["add", "add", "rm", "remove", "set", "ls", "show", "list"]);
            let mut words = vec!["config".to_owned(), what.into()];
            match what {
                "set" => words.extend([random.one(&["hidden", "contentIndexing", "CONTENTindexing", "Hidden"]), random.one(&["yes", "no", "1", "0", "TRUE", "False", "y", "N", "maybe", ""])].map(Into::into)),
                "ls" | "show" | "list" => words.push(random.one(&["hidden", "contentindexing", "includeFolders", "EXCLUDEFOLDERS", "excludeFilters", "excludeMimetypes"]).into()),
                _ => match random.below(5) {
                    0 => words.extend(["excludeFilters".into(), random.one(&values).into()]),
                    1 => words.extend(["excludeMimetypes".into(), random.one(&kinds).into()]),
                    2 => words.push(random.one(&["includeFolders", "excludeFolders", "excludeFilters", "excludeMimetypes"]).into()),
                    _ => {
                        let value = random.one(&folders);
                        words.extend([random.one(&["includeFolders", "excludeFolders", "excludefolders"]).into(), if random.below(2) == 0 { value.replace("$HOME", &folder) } else { value.into() }]);
                    }
                },
            }
            if words.len() > 3 && words[2].to_lowercase().ends_with("folders") {
                let shown = command(&sides[0], 0, CONTROL).args(["config", "ls", "excludeFolders"]).output()?.stdout;
                let before = without(&sides[1]);
                if before.len() + 1 != String::from_utf8_lossy(&shown).lines().count() {
                    kept += 1;
                    let wait = || thread::sleep(Duration::from_millis(100));
                    wait();
                    let sizes = heard.each_ref().map(|(_, all)| all.lock().expect("list").len());
                    both(&mut sides, |which, side| Ok(command(side, which, CONTROL).args(&words).current_dir(&home).output()?))?;
                    let lost: Vec<_> = before.difference(&without(&sides[1])).cloned().collect();
                    if lost.len() > usize::from(what.starts_with('r') && words[2].to_lowercase().starts_with('e')) {
                        wrong.push(format!("{words:?}: {lost:?} are gone"));
                    }
                    follow(&sides)?;
                    wait();
                    heard.iter().zip(sizes).for_each(|((_, all), size)| all.lock().expect("list").truncate(size));
                    continue;
                }
            }
            let mut asked = Asked::new(&mut sides, &home);
            asked.ask(CONTROL, &words)?;
            wrong.append(&mut asked.wrong);
            // KDE's writes these in another order each time.
            let calm = |text: Option<String>| text.map(|t| t.lines().filter(|l| !l.starts_with(VERSION)).map(|l| l.strip_prefix("exclude mimetypes=").map_or(l.to_owned(), |list| { let mut all: Vec<_> = list.split(',').collect(); all.sort_unstable(); all.dedup(); format!("exclude mimetypes={}", all.join(",")) })).collect::<Vec<_>>().join("\n"));
            let now = [0, 1].map(|i| calm(settings(&sides[i])));
            if now[0] != now[1] {
                wrong.push(format!("{words:?}: {} and\n{}", now[0].as_deref().unwrap_or("nothing"), now[1].as_deref().unwrap_or("nothing")));
                follow(&sides)?;
            }
        }
        thread::sleep(Duration::from_millis(500));
        // Ours also says that nobody should add anything to the list of filters.
        let version = format!(", {:?}", VERSION.as_bytes());
        let heard = heard.map(|(_, all)| std::mem::take(&mut *all.lock().expect("list")).into_iter().map(|h| h.replace(&version, "")).collect::<Vec<_>>());
        ensure!(wrong.is_empty(), "round {round}: {} differ\n{}", wrong.len(), wrong[..wrong.len().min(8)].join("\n\n"));
        ensure!(heard[0] == heard[1], "round {round}: {heard:#?}");
        // The service understands them in the same way.
        index_all(&mut sides)?;
        let all = differences(&both(&mut sides, |_, side| side.dump())?);
        ensure!(all.is_empty(), "round {round}: {} differ\n{}\n{}", all.len(), settings(&sides[0]).unwrap_or_default(), all.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
        eprintln!("round {round}: {} signals, {} files in the index with these settings", heard[0].len(), numbers(&sides[0])?.len());
    }
    eprintln!("{count} commands for the settings, 0 differ, {kept} with a folder that KDE's forgets");
    Ok(())
}

/// What only ours does: two at the same time, and settings that nobody may change
#[test]
#[ignore = "needs KDE's program"]
fn settings_stay_whole() -> Result<()> {
    let home = place("together")?.join("home");
    let side = Side::new(&home, "[General]\nonly basic indexing[$i]=true\n[Basic Settings]\nIndexing-Enabled[$i]=true\n")?;
    let all: Vec<String> = (0..12).map(|n| format!("*.together{n}")).collect();
    let children = all.iter().map(|one| Ok(command(&side, 1, CONTROL).args(["config", "add", "excludeFilters", one]).spawn()?)).collect::<Result<Vec<_>>>()?;
    for mut child in children {
        ensure!(child.wait()?.success());
    }
    let text = settings(&side).context("settings")?;
    ensure!(all.iter().all(|one| text.contains(&format!("{one},")) || text.contains(&format!("{one}\n"))), "{text}");
    for (words, is_fine) in [(&["config", "set", "contentIndexing", "yes"][..], false), (&["config", "set", "contentIndexing", "no"], true), (&["disable"], false), (&["config", "set", "hidden", "yes"], true)] {
        let done = command(&side, 1, CONTROL).args(words).output()?;
        ensure!(done.status.success() == is_fine && done.stderr.is_empty() == is_fine, "{words:?}: {done:?}");
    }
    Ok(())
}

/// Lets the bus start the service, as in a session. KDE's `disable` starts it to end it, and it ends without its name. If that
/// isn't a mistake for the bus, nobody can start it again for half a minute.
fn can_start(side: &Side, which: usize) -> Result<()> {
    let mut variables: Vec<String> = side.world.command(PROGRAMS[which]).get_envs().filter_map(|(name, value)| Some(format!("{}={}", name.to_str()?, value?.to_str()?))).collect();
    variables.sort();
    side.world.write("services/org.kde.baloo.service", &format!("[D-BUS Service]\nName={NAME}\nExec=/usr/bin/sh -c \"/usr/bin/env {} {}; exit 1\"\n", variables.join(" "), PROGRAMS[which]))
}

/// What the service is doing once it has settled. Nothing if it isn't there.
fn settled(bus: &Connection) -> Result<Option<i32>> {
    let proxy = zbus::blocking::fdo::DBusProxy::new(bus)?;
    let (start, mut before, mut since) = (Instant::now(), None, Instant::now());
    loop {
        let now = if proxy.name_has_owner(NAME.try_into()?)? { state(bus).ok() } else { None };
        if now != before {
            (before, since) = (now, Instant::now());
        }
        if since.elapsed() > Duration::from_millis(1500) && now.is_none_or(|s| s <= 1) {
            return Ok(now);
        }
        ensure!(start.elapsed() < Duration::from_secs(60), "still busy with {now:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_switches() -> Result<()> {
    let home = place("switches")?.join("home");
    library(&home, &mut Random(4))?;
    let mut sides = [Side::new(&home, "")?, Side::new(&home, "")?];
    let buses = both(&mut sides, |which, side| {
        can_start(side, which)?;
        side.world.session.connect()
    })?;
    let steps = [
        "status", "disable", "status", "enable", "status", "enable", "suspend", "status", "check", "resume", "status", "purge", "status", "disable", "disable", "status", "purge", "enable", "suspend", "purge", "status", "check", "resume", "disable", "enable",
    ];
    let mut wrong = Vec::new();
    for step in steps {
        let mut asked = Asked::new(&mut sides, &home);
        // The index of each is a little different in size.
        asked.without_sizes = true;
        let said = asked.ask(CONTROL, &[step])?;
        wrong.append(&mut asked.wrong);
        let now = both(&mut sides, |which, _| settled(&buses[which]))?;
        eprintln!("{step}: {:?}, then {now:?}", said.answer);
        if now[0] != now[1] {
            wrong.push(format!("after {step}: {now:?}"));
        }
        let all = both(&mut sides, |_, side| Ok(if side.data.join("baloo/index").exists() { Some(side.dump()?) } else { None }))?;
        match all {
            [Some(kde), Some(ours)] => {
                let all = differences(&[kde, ours]);
                if !all.is_empty() {
                    wrong.push(format!("after {step}: {} differ in the index\n{}", all.len(), all.iter().take(5).cloned().collect::<Vec<_>>().join("\n")));
                }
            }
            all => if all[0].is_some() != all[1].is_some() { wrong.push(format!("after {step}: only one has an index")) },
        }
        let now = [0, 1].map(|i| settings(&sides[i]));
        if now[0] != now[1] {
            wrong.push(format!("after {step}: {now:#?}"));
        }
    }
    ensure!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    Ok(())
}

/// Somebody who watches, and what they have seen
fn watch(side: &Side, which: usize) -> Result<Child> {
    let open = |name: &str| fs::File::create(side.world.folder.join(name));
    Ok(command(side, which, CONTROL).arg("monitor").stdout(open("answer")?).stderr(open("more")?).spawn()?)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_monitor() -> Result<()> {
    let home = place("monitor")?.join("home");
    fs::write(home.join("first.txt"), "one two")?;
    let mut sides = [Side::new(&home, "")?, Side::new(&home, "")?];
    let mut all = Vec::new();
    for start_first in [true, false] {
        if start_first {
            both(&mut sides, |which, side| {
                side.start(which)?;
                thread::sleep(Duration::from_secs(6));
                side.rest(Duration::from_secs(1))
            })?;
        }
        let watchers = both(&mut sides, |which, side| watch(side, which))?;
        thread::sleep(Duration::from_secs(2));
        if !start_first {
            both(&mut sides, |which, side| {
                side.start(which)?;
                thread::sleep(Duration::from_secs(6));
                side.rest(Duration::from_secs(1))
            })?;
        }
        for (name, text) in [("a new one.txt", "three"), ("empty.txt", ""), ("broken.pdf", "this isn't one"), ("ü/deep.md", "x")] {
            if text.is_empty() && !start_first {
                // Our service looks at it once more, and KDE's doesn't.
                continue;
            }
            let file = home.join(name);
            fs::create_dir_all(file.parent().context("folder")?)?;
            fs::write(&file, format!("{text}{}", if text.is_empty() { String::new() } else { start_first.to_string() }))?;
            thread::sleep(Duration::from_secs(1));
            both(&mut sides, |_, side| side.rest(Duration::from_secs(1)))?;
        }
        both(&mut sides, |_, side| call(side.bus(), SCHEDULER, "suspend", &()).map(drop).map_err(Into::into))?;
        thread::sleep(Duration::from_secs(1));
        both(&mut sides, |_, side| {
            call(side.bus(), SCHEDULER, "resume", &())?;
            side.rest(Duration::from_secs(1))?;
            side.stop()
        })?;
        thread::sleep(Duration::from_secs(1));
        for mut watcher in watchers {
            // Ours, from above. It never ends by itself.
            ensure!(watcher.try_wait()?.is_none(), "it's gone");
            watcher.kill()?;
            watcher.wait()?;
        }
        let texts = both(&mut sides, |_, side| Ok(["answer", "more"].map(|f| side.world.read(f).unwrap_or_default().lines().filter(|l| !l.starts_with("kf.")).collect::<Vec<_>>().join("\n"))))?;
        eprintln!("{}\n--\n{}", texts[0][0], texts[0][1]);
        if texts[0] != texts[1] {
            all.push(format!("{texts:#?}"));
        }
    }
    ensure!(all.is_empty(), "{}", all.join("\n"));
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_control_cost() -> Result<()> {
    let home = place("control-cost")?.join("home");
    library(&home, &mut Random(3))?;
    let mut sides = [Side::new(&home, "")?, Side::new(&home, "")?];
    index_all(&mut sides)?;
    for (name, words) in [(CONTROL, &["status"][..]), (CONTROL, &["status", "."]), (CONTROL, &["indexSize"]), (CONTROL, &["config", "ls", "includeFolders"]), (SHOW, &["-x", "."])] {
        show_cost(&sides, &home, name, words)?;
    }
    Ok(())
}
