// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our commands next to KDE's. Each has an index of its own: KDE's that of KDE's service, and ours that of ours. The same
//! words have to give the same answer, to the byte, and the same code at the end.
use super::*;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;

/// The code at the end, the answer, and what else there was to say
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub code: Option<i32>,
    pub answer: String,
    more: String,
}

/// Ours is one program with a name for each command, like in the finished system.
const FOLDERS: [&str; 2] = ["/usr/bin", "/tmp/tools"];

/// One of the commands, KDE's or ours
pub fn command(side: &Side, which: usize, name: &str) -> Command {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        fs::create_dir_all(FOLDERS[1]).expect("folder");
        ["baloosearch6", "balooctl6", "balooshow6"].iter().for_each(|name| symlink(PROGRAMS[1], Path::new(FOLDERS[1]).join(name)).expect("link"));
    });
    let mut command = side.world.command(&format!("{}/{name}", FOLDERS[which]));
    command.arg0(name).stdin(Stdio::null());
    command
}

fn ask(side: &Side, which: usize, name: &str, words: &[OsString], home: &Path) -> Result<Said> {
    let done = command(side, which, name).args(words).current_dir(home).output()?;
    let text = |bytes: &[u8]| bytes.escape_ascii().to_string().replace("\\n", "\n");
    // The cell doesn't see the clock of these tests. KDE's libraries talk about their own problems, and how long something takes is different each time.
    let time = |line: &str| if ["Elapsed: ", "Verstrichen: "].iter().any(|t| line.starts_with(t)) {
        // Only so many digits count.
        let digits: String = line.chars().filter(char::is_ascii_digit).collect();
        line.replace(|c: char| c.is_ascii_digit(), "") + if digits.trim_start_matches('0').len() > 6 { " with too many digits" } else { "" }
    } else {
        line.to_owned()
    };
    let more = text(&done.stderr).split('\n').filter(|l| !["kf.", "qt.", r"ERROR: ld.so: object \'/tmp/clock.so"].iter().any(|t| l.starts_with(t))).map(time).collect::<Vec<_>>().join("\n");
    // KDE's forgets one page of the file.
    let mut answer = text(&done.stdout).split_inclusive('\n').map(|l| if l.starts_with("File Size: ") { "File Size\n" } else { l }).collect::<String>();
    // KDE's shows both in another order each time.
    if answer.contains("Internal Info") || words.iter().any(|w| w.eq_ignore_ascii_case("excludeMimetypes")) {
        let mut lines: Vec<_> = answer.split_inclusive('\n').collect();
        lines.sort_unstable();
        if !answer.contains("Internal Info") {
            lines.dedup();
        }
        answer = lines.concat();
    }
    Ok(Said { code: done.status.code(), answer, more })
}

/// In which language they answer
pub fn speak(sides: &mut [Side; 2], language: &[(String, String)]) {
    for side in sides {
        side.world.variables.retain(|v| v.0 != "LANG");
        side.world.variables.extend_from_slice(language);
    }
}

/// Names that programs stumble over
pub fn odd_names(home: &Path) -> Result<()> {
    let long = format!("{} cat.txt", "x".repeat(240));
    let names = ["..two dots.txt", "no ending", ".hidden cat.txt", ".hidden/cat.txt", "a.b.c.d", "cat\u{301}.txt", "日本語 猫.txt", "🐈 cat.md", &long, "-l", "--", "100% %1.txt", "quote\"'s.txt", "(brackets) [x].txt", "AND OR.txt", "back\\slash.txt", "tab\there.txt", "new\nline cat.txt", "deep/er/and/deeper/cat.txt", "Größe ÄÖÜ/ß cat.txt", " cat ", "http:/cat.txt"];
    for name in names {
        let file = home.join(name);
        fs::create_dir_all(file.parent().context("folder")?)?;
        fs::write(&file, format!("one cat in {name}{END}"))?;
    }
    symlink("..two dots.txt", home.join("link to cat"))?;
    symlink("nowhere", home.join("broken cat"))?;
    symlink("Größe ÄÖÜ", home.join("folder link"))?;
    Ok(())
}

pub fn everything(folder: &Path) -> Result<Vec<PathBuf>> {
    let (mut all, mut next) = (vec![folder.to_owned()], vec![folder.to_owned()]);
    while let Some(folder) = next.pop() {
        for file in fs::read_dir(folder)? {
            let file = file?.path();
            if file.is_symlink() {
                continue;
            }
            if file.is_dir() {
                next.push(file.clone());
            }
            all.push(file);
        }
    }
    all.sort();
    Ok(all)
}

/// No two files are from the same second, also not with those that the index remembers from before. KDE's shows them in an
/// order that is a matter of luck.
pub fn spread_times(home: &Path, random: &mut Random) -> Result<()> {
    let mut times: Vec<u64> = (0..everything(home)?.len() as u64).collect();
    for i in (1..times.len()).rev() {
        times.swap(i, random.below(i as u64 + 1) as usize);
    }
    for (file, n) in everything(home)?.iter().zip(times) {
        fs::File::open(file)?.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_790_000_000 + n * 30_000 + random.below(30_000)))?;
    }
    Ok(())
}

/// Files change, vanish, come, and get other names.
pub fn change_some(home: &Path, random: &mut Random) -> Result<usize> {
    let mut count = 0;
    for file in everything(home)?.into_iter().filter(|f| f.is_file()) {
        match random.below(8) {
            0 => fs::remove_file(&file)?,
            1 => fs::write(&file, format!("another dog, two old cats{END}"))?,
            // It's still what its name says.
            2 => fs::rename(&file, file.with_file_name(format!("renamed {count} dog.{}", file.extension().unwrap_or("txt".as_ref()).to_string_lossy())))?,
            3 => fs::write(file.with_file_name(format!("new {count} one two.md")), format!("three new cats{END}"))?,
            _ => continue,
        }
        count += 1;
    }
    let folder = everything(home)?.into_iter().find(|f| f.is_dir() && f.parent() == Some(home) && f.join("..").exists() && fs::read_dir(f).is_ok_and(|d| d.count() > 3)).context("a full folder")?;
    fs::remove_dir_all(folder)?;
    Ok(count + 1)
}

/// Both services look at everything and rest. They miss less at a start than while they are running.
pub fn index_all(sides: &mut [Side; 2]) -> Result<()> {
    both(sides, |which, side| {
        if side.bus.is_some() {
            side.stop()?;
        }
        side.start(which)?;
        thread::sleep(Duration::from_secs(6));
        side.rest(Duration::from_secs(1))
    })?;
    Ok(())
}

/// Both read KDE's index: no two have their pages in the same order, and KDE's service keeps files that went while it wasn't
/// running.
pub fn share_index(sides: &mut [Side; 2], is_on: bool) {
    let folder = sides[0].data.join("baloo").to_string_lossy().into_owned();
    sides[1].world.variables.retain(|v| v.0 != "BALOO_DB_PATH");
    sides[1].world.variables.extend(is_on.then(|| ("BALOO_DB_PATH".to_owned(), folder)));
}

pub fn german() -> Result<Vec<(String, String)>> {
    ensure!(Command::new("localedef").args(["-i", "de_DE", "-f", "UTF-8", "de_DE.UTF-8"]).status()?.success(), "localedef");
    Ok(vec![("LANG".into(), "de_DE.UTF-8".into())])
}

/// Asks both the same, and keeps what is different.
pub struct Asked<'a> {
    pub sides: &'a mut [Side; 2],
    home: &'a Path,
    count: usize,
    answered: usize,
    failed: usize,
    pub wrong: Vec<String>,
    /// The index of each has another size.
    pub without_sizes: bool,
}

impl<'a> Asked<'a> {
    pub fn new(sides: &'a mut [Side; 2], home: &'a Path) -> Self { Self { sides, home, count: 0, answered: 0, failed: 0, wrong: Vec::new(), without_sizes: false } }

    pub fn ask(&mut self, name: &str, words: &[impl AsRef<OsStr>]) -> Result<Said> {
        let words: Vec<_> = words.iter().map(|w| w.as_ref().to_owned()).collect();
        let [mut kde, mut ours] = both(self.sides, |which, side| ask(side, which, name, &words, self.home))?;
        if self.without_sizes {
            for said in [&mut kde, &mut ours] {
                said.answer = said.answer.split_inclusive('\n').map(|l| if l.starts_with("Current size of index") { "size\n" } else { l }).collect();
            }
        }
        self.count += 1;
        self.answered += usize::from(!kde.answer.is_empty());
        self.failed += usize::from(kde.code != Some(0));
        if kde != ours {
            let line = |said: &Said| format!("{:?}\n{}--\n{}", said.code, said.answer.split_inclusive('\n').take(12).collect::<String>(), said.more);
            self.wrong.push(format!("{name} {words:?}\nKDE's: {}\nours: {}", line(&kde), line(&ours)));
        }
        Ok(kde)
    }

    pub fn end(self, what: &str) -> Result<()> {
        eprintln!("{what}: {} calls, {} with an answer, {} that end with a mistake, {} differ", self.count, self.answered, self.failed, self.wrong.len());
        ensure!(self.wrong.is_empty(), "{what}: {} differ\n{}", self.wrong.len(), self.wrong[..self.wrong.len().min(12)].join("\n\n"));
        Ok(())
    }
}

/// Options in all the ways to write them
fn options(random: &mut Random, folders: &[PathBuf]) -> Vec<OsString> {
    let mut all: Vec<OsString> = Vec::new();
    for _ in 0..random.below(4) {
        let folder = random.one(folders).into_os_string();
        let number = random.one(&["0", "1", "2", "5", "20", "1000", "-1", "-3", "x", "", " 4", "+3", "99999999999"]);
        let (short, long, value): (&str, &str, OsString) = match random.below(12) {
            0..=2 => ("l", "limit", number.into()),
            3 | 4 => ("o", "offset", number.into()),
            5 | 6 => ("t", "type", random.one(&["Audio", "image", "TEXT", "Folder", "archive", "Document", "video", "spreadsheet", "presentation", "", "thing"]).into()),
            7 | 8 => ("d", "directory", folder),
            9 => ("s", "sort", random.one(&["auto", "time", "none", "none", "size", ""]).into()),
            10 => ("scope", "scope", random.one(&["filename", "content", "metadata", "filename,content", "Content,,x", "nothing", "", "metadata,filename"]).into()),
            _ => {
                all.push(random.one(&["-i", "--id", "--id", "-i", "-ii", "--listScopes", "-x", "--no", "--id=1"]).into());
                continue;
            }
        };
        let join = |start: String| OsString::from_vec([start.as_bytes(), value.as_bytes()].concat());
        match random.below(5) {
            0 => all.push(join(format!("--{long}="))),
            1 if short.len() == 1 => all.push(join(format!("-i{short}"))),
            2 if short.len() == 1 => all.push(join(format!("-{short}="))),
            3 if short.len() == 1 => all.extend([format!("-{short}").into(), value]),
            _ => all.extend([format!("--{long}").into(), value]),
        }
    }
    all
}

/// Sometimes the search is one word, and sometimes several.
fn words(random: &mut Random, text: &str) -> Vec<OsString> { if random.below(2) == 0 { vec![text.into()] } else { text.split(' ').map(Into::into).collect() } }

#[test]
#[ignore = "needs KDE's program"]
pub fn same_searches() -> Result<()> {
    const NAME: &str = "baloosearch6";
    let home = place("searches")?.join("home");
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut random = Random(seed);
    library(&home, &mut random)?;
    odd_names(&home)?;
    spread_times(&home, &mut random)?;
    let settings = "[General]\nindex hidden folders=true\n";
    let mut sides = [Side::new(&home, settings)?, Side::new(&home, settings)?];
    let german = german()?;

    // Without an index
    let mut asked = Asked::new(&mut sides, &home);
    for words in [&["cat"][..], &["-i", "cat"], &["-d", "/nowhere", "cat"]] {
        asked.ask(NAME, words)?;
    }
    asked.end("without an index")?;

    let fixed: [&[&str]; 50] = [
        &[], &["--help"], &["-h"], &["--help-all"], &["--help", "--help-all"], &["--version"], &["-v"], &["-hv"], &["--listTypes"], &["--listScopes"], &["--listProperties"], &["--listTypes", "--listProperties"], &["--listTypes", "cat"], &["-l"], &["cat", "--limit"], &["--id=3"], &["--id=3", "--help=4"],
        &["-hx=1"], &["-x=l"], &["-x=i"], &["-i=l"], &["--no", "--nothing"], &["--no", "cat", "-l"], &["---"], &["--=1"], &["-"], &["--"], &["--", "-l"], &["--", "--help"], &["cat", "--", "--help"], &[""], &["", "-t", "text"], &["", "-d", "."], &["", "-t", "folder", "-d", "Größe ÄÖÜ"], &["-t", "nothing", "cat"],
        &["-s", "nothing", "cat"], &["-s", "nothing"], &["-t", "nothing", "-s", "nothing", "-d", "/nowhere", "cat"], &["-d", "cat.txt", "cat"], &["-d", "folder link", "cat"], &["-d", "folder link/", "cat"], &["-d", "/", "cat"], &["-d", "//", "cat"], &["-d", "", "cat"], &["-d", "deep/../deep//er", "cat"], &["-d", "..", "cat"],
        &["cat", "-i", "dog"], &["-l", "3", "-l", "2", "cat"], &["--scope", "filename", "--scope", "content", "cat"], &["a (b"],
    ];
    for round in ["at first", "after changes"] {
        if round != "at first" {
            eprintln!("{} files change", change_some(&home, &mut random)?);
            spread_times(&home, &mut random)?;
        }
        index_all(&mut sides)?;
        share_index(&mut sides, round != "at first");
        let mut folders: Vec<_> = everything(&home)?.into_iter().filter(|f| f.is_dir()).collect();
        folders.extend(["", ".", "/", "..", "/nowhere", "folder link", "no ending", "deep/er/", "/run/", "./deep"].map(Into::into));
        let mut asked = Asked::new(&mut sides, &home);
        for language in [&[][..], &german] {
            speak(asked.sides, language);
            for words in fixed {
                asked.ask(NAME, words)?;
            }
            asked.ask(NAME, &[OsStr::from_bytes(b"cat \xff")])?;
            for _ in 0..1000 {
                let text = question(&mut random, &home.to_string_lossy());
                // With two open brackets, KDE's takes the OR in the inner one for the outer one, too.
                if text.matches('(').count() >= text.matches(')').count() + 2 {
                    continue;
                }
                let (mut all, mut more) = (options(&mut random, &folders), words(&mut random, &text));
                if random.below(3) == 0 {
                    std::mem::swap(&mut all, &mut more);
                }
                all.append(&mut more);
                asked.ask(NAME, &all)?;
            }
        }
        asked.end(round)?;
    }
    Ok(())
}

/// Runs a command to its end: how long it took, the time on the processor in µs, and the most memory in kB
fn measure(mut command: Command) -> Result<[u64; 3]> {
    unsafe extern "C" {
        fn wait4(id: i32, status: *mut i32, options: i32, usage: *mut [i64; 18]) -> i32;
    }
    let start = Instant::now();
    #[allow(clippy::zombie_processes, reason = "wait4 waits for it, and says more than Rust does")]
    let child = command.stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let (mut status, mut usage) = (0, [0; 18]);
    // SAFETY: It's our child, nobody else waits for it, and the C library's structure has 18 numbers.
    let done = unsafe { wait4(child.id() as i32, &mut status, 0, &mut usage) };
    ensure!(done == child.id() as i32 && status == 0, "it ends with {status}");
    let took = start.elapsed().as_micros() as u64;
    Ok([took, (usage[0] * 1_000_000 + usage[1] + usage[2] * 1_000_000 + usage[3]) as u64, usage[4] as u64])
}

/// Half of the calls take less than this. Each of the two goes first as often as the other one.
pub fn show_cost(sides: &[Side; 2], home: &Path, name: &str, words: &[&str]) -> Result<()> {
    let mut all = [Vec::new(), Vec::new()];
    for round in 0..42 {
        for which in [round % 2, 1 - round % 2] {
            let mut command = command(&sides[which], which, name);
            command.args(words).current_dir(home);
            all[which].push(measure(command)?);
        }
    }
    let [kde, ours] = all.map(|all| [0, 1, 2].map(|i| {
        let mut one: Vec<_> = all.iter().map(|a| a[i]).collect();
        one.sort_unstable();
        one[one.len() / 2]
    }));
    eprintln!("{name} {words:?}: (µs, µs on the processor, most kB) {kde:?} for KDE's, {ours:?} for ours");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_search_cost() -> Result<()> {
    let home = place("search-cost")?.join("home");
    library(&home, &mut Random(3))?;
    let mut sides = [Side::new(&home, "")?, Side::new(&home, "")?];
    index_all(&mut sides)?;
    for words in [&["cat"][..], &["-t", "audio", "cat OR dog"], &["--listProperties"]] {
        show_cost(&sides, &home, "baloosearch6", words)?;
    }
    Ok(())
}
