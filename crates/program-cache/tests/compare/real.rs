// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! With the programs, menus and kinds of files of the system, and what KDE's library makes of our file
use super::*;
use std::collections::BTreeSet;
use std::io::Write;
use std::time::SystemTime;

fn system() -> Case { Case { variables: vec![("XDG_DATA_DIRS", "/usr/share".into()), ("XDG_CONFIG_DIRS", "/etc/xdg".into()), ("XDG_CURRENT_DESKTOP", "KDE".into())], ..Case::default() } }

fn text(lines: &str) -> What { What::Text(lines.into()) }

/// Every system has these. Without them, ours leaves everything to KDE's program.
fn kinds() -> (String, What) { ("much/mime/packages/freedesktop.org.xml".into(), text("<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\"><mime-type type=\"text/plain\"/></mime-info>")) }

/// The name and the bytes of the cache
fn cache(seen: &Seen) -> Result<(&PathBuf, &Vec<u8>)> {
    // A program that never ends leaves only its lock behind.
    let (name, (_, bytes)) = seen.files.iter().find(|(n, _)| n.to_string_lossy().contains("ksycoca") && !n.to_string_lossy().ends_with(".lock")).context("no cache")?;
    Ok((name, bytes))
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_files() -> Result<()> {
    let long = compare(250, made::make, |seen| cache(seen).map_or(0, |(_, b)| usize::from(b.len() > 1500)))?;
    ensure!(long > 500, "only {long} have something in them");
    Ok(())
}

/// Every language that the system has a name for. For some of them, ours starts KDE's, which needs our order there, too.
#[test]
#[ignore = "needs KDE's programs"]
fn languages() -> Result<()> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for file in fs::read_dir("/usr/share/i18n/locales").into_iter().flatten().flatten() {
        names.insert(file.file_name().to_string_lossy().into_owned());
    }
    names.extend(fs::read_dir("/usr/share/locale")?.flatten().map(|f| f.file_name().to_string_lossy().into_owned()));
    names.extend(["C", "POSIX", "de", "de-DE", "xx_YY", "de_XX", "sr_RS@latin", "sr@ijekavian", "ca@valencia", "zh_Hant_HK", "no_NO", "iw_IL"].map(str::to_owned));
    println!("{} languages", names.len());
    let names: Vec<_> = names.into_iter().collect();
    let left = AtomicU32::new(0);
    let work = |part: &[String]| -> Result<Vec<String>> {
        let (stage, mut bad) = (Stage::new()?, Vec::new());
        for name in part {
            let case = Case { variables: vec![("LANG", name.clone()), ("LD_PRELOAD", ORDER.into())], files: vec![kinds(), ("more/applications/a.desktop".into(), text("[Desktop Entry]\nType=Application\nName=x\nName[de]=y\nExec=a\n"))], ..Case::default() };
            let [theirs, mine] = stage.both(&case)?;
            if theirs != mine {
                bad.push(format!("{name}: {:?} {:?}", cache(&theirs).map(|c| c.0), cache(&mine).map(|c| c.0)));
            }
        }
        left.fetch_add(stage.left.into_inner(), Ordering::Relaxed);
        Ok(bad)
    };
    let bad = thread::scope(|scope| {
        let threads: Vec<_> = names.chunks(names.len().div_ceil(4)).map(|part| scope.spawn({ let work = &work; move || work(part) })).collect();
        threads.into_iter().map(|t| t.join().expect("a thread failed")).collect::<Result<Vec<_>>>()
    })?.concat();
    println!("{left:?} of them are left to KDE's");
    ensure!(bad.is_empty() && left.into_inner() < 60, "{} differ:\n{}", bad.len(), bad.join("\n"));
    Ok(())
}

/// All programs of the image: the same bytes, and the same answers from KDE's library, which has to like our file.
#[test]
#[ignore = "needs KDE's programs"]
fn real_programs() -> Result<()> {
    let stage = Stage::new()?;
    let own = "[Default Applications]\ntext/plain=org.kde.kwrite.desktop;\nimage/png=org.kde.gwenview.desktop;gone.desktop\nx-scheme-handler/x-own=org.kde.kate.desktop;\n[Added Associations]\ntext/html=org.kde.kate.desktop;\n[Removed Associations]\ntext/plain=org.kde.ark.desktop;org.kde.okular.desktop\n";
    let mut kinds: String = fs::read_to_string("/usr/share/mime/types")?;
    ["x-scheme-handler/http", "x-scheme-handler/x-own", "x-scheme-handler/mailto", "x-scheme-handler/file", "nobody/knows", ""].iter().for_each(|k| kinds += &format!("{k}\n"));
    for (language, files) in [("de_DE.UTF-8", vec![]), ("C.UTF-8", vec![("config/mimeapps.list".to_owned(), text(own))]), ("fr_FR.UTF-8", vec![("data/applications/org.kde.kate.desktop".to_owned(), text("[Desktop Entry]\nType=Application\nName=Mine\nExec=mine\nCategories=Game;\n"))]), ("en_GB.UTF-8", vec![("data/applications/x.desktop".to_owned(), text("[Desktop Entry]\nHidden=true\n"))])] {
        let mut case = Case { files, ..system() };
        case.variables.push(("LANG", language.into()));
        let seen = stage.both(&case)?;
        ensure!(seen[0] == seen[1], "{}", describe(&case, &seen).chars().take(6000).collect::<String>());
        let (name, bytes) = cache(&seen[1])?;
        println!("{language}: the same {} bytes", bytes.len());
        // Now each with its own order. The library asks before each question whether the file is still good.
        let file = stage.world.folder.join(name);
        let mut answers = Vec::new();
        for (side, program) in PROGRAMS.iter().enumerate() {
            fs::remove_file(&file)?;
            let mut command = stage.command(program, &case);
            if side == 0 {
                command.arg0("kbuildsycoca6").arg("--noincremental");
            }
            ensure!(stage.finish(command)?.code == Some(0));
            let before = (fs::read(&file)?, fs::metadata(&file)?.modified()?);
            let list = stage.world.folder.join("kinds");
            fs::write(&list, &kinds)?;
            let mut command = stage.command(READER, &case);
            command.stdin(File::open(&list)?);
            let seen = stage.finish(command)?;
            ensure!(seen.code == Some(0), "{:?} {}", seen.code, stage.complaints());
            ensure!(before == (fs::read(&file)?, fs::metadata(&file)?.modified()?), "side {side}: the library has made a new file");
            answers.push(seen.out);
        }
        let (theirs, mine) = (&answers[0], &answers[1]);
        let differ: Vec<_> = theirs.lines().zip(mine.lines()).filter(|(a, b)| a != b).take(5).collect();
        ensure!(theirs == mine, "{language}: {} and {} lines, {differ:#?}", theirs.lines().count(), mine.lines().count());
        ensure!(theirs.lines().count() > 1000, "{theirs}");
        println!("{language}: the library says the same {} lines", theirs.lines().count());
    }
    ensure!(stage.left.into_inner() == 0, "KDE's program has done the work");
    Ok(())
}

/// With a cache where these tests look for it
fn usual(r: &mut Random) -> Case {
    let mut case = made::make(r);
    case.arguments.clear();
    case.variables.retain(|(name, _)| *name != "KDESYCOCA");
    case
}

/// The library reads our file for made-up programs as well, says the same as with KDE's, and doesn't make a new one unless
/// it does that with KDE's, too. With some menus, it ends with a crash then, or never does. That is the same for both.
#[test]
#[ignore = "needs KDE's programs"]
fn library_likes_it() -> Result<()> {
    let (mut stage, mut r, mut had, mut renewed, mut crashes, mut alone) = (Stage::new()?, Random(seed() * 31 + 5), 0, 0, 0, 0);
    stage.patience = Duration::from_secs(10);
    for _ in 0..200 {
        let case = usual(&mut r);
        stage.prepare(&case)?;
        let mut all = Vec::new();
        for side in 0..2 {
            let seen = stage.run(side, &case)?;
            let Ok((name, _)) = cache(&seen) else {
                ensure!(side == 0, "{:?} {} {}", seen.code, stage.complaints(), describe(&case, &[Seen::default(), Seen::default()]));
                break;
            };
            let file = stage.world.folder.join(name);
            let before = (fs::read(&file)?, fs::metadata(&file)?.modified()?);
            let mut command = stage.command(READER, &case);
            command.env("QT_LOGGING_RULES", "kf.service.sycoca.debug=true");
            let seen = stage.finish(command)?;
            let is_new = before != (fs::read(&file)?, fs::metadata(&file)?.modified()?) || stage.complaints().contains("Recreating");
            all.push((seen.code, if seen.code == Some(0) { seen.out } else { String::new() }, is_new, stage.complaints()));
        }
        if all.is_empty() {
            // KDE's program has crashed.
            alone += 1;
            continue;
        }
        let of = |n: usize| (&all[n].0, &all[n].1, &all[n].2);
        if all[0].0 != Some(0) && all[1].0 == Some(0) {
            // KDE's program hasn't made a file at all, and the library neither.
            alone += 1;
            continue;
        }
        let differ: Vec<_> = all[0].1.lines().zip(all[1].1.lines()).filter(|(a, b)| a != b).take(3).collect();
        ensure!(of(0) == of(1), "{} {:?} {:?}\n{differ:#?}\n{}\n{}", describe(&case, &[Seen::default(), Seen::default()]), (all[0].0, all[0].2), (all[1].0, all[1].2), all[0].3, all[1].3);
        if all[1].2 && renewed < 6 {
            println!("a new file with both, {:?}, {:?}: {}", all[1].0, case.variables, all[1].3.lines().filter(|l| ["changed", "future", "Recreating"].iter().any(|w| l.contains(w))).collect::<Vec<_>>().join("\n"));
        }
        renewed += usize::from(all[1].2);
        crashes += usize::from(all[1].0 != Some(0));
        had += all[1].1.lines().count();
    }
    println!("{had} lines, {renewed} times a new file with both, {crashes} times a crash of the library with both, and {alone} times only without our file, {:?} left to KDE's", stage.left);
    ensure!(stage.left.into_inner() < 25 && had > 1500 && renewed < 20 && crashes + alone < 20);
    Ok(())
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_words() -> Result<()> {
    let stage = Stage::new()?;
    for (language, arguments) in ["C.UTF-8", "de_DE.UTF-8"].iter().flat_map(|l| [&["--help"] as &[&str], &["-h"], &["--help-all"], &["--version"], &["-v"], &["--author"], &["--license"], &["--gone"], &["--track"], &["--menutest", "--gone"], &["--noincremental", "word"], &["--track", "a", "--testmode"], &["--menutest"]].map(|a| (l, a))) {
        let case = Case { arguments: arguments.iter().map(Into::into).collect(), variables: vec![("LANG", (*language).into())], ..system() };
        stage.prepare(&case)?;
        let mut all = Vec::new();
        for side in 0..2 {
            let seen = stage.run(side, &case)?;
            // Which files are broken is said in other words.
            let complaints = stage.complaints();
            all.push((seen, complaints.lines().filter(|l| !l.contains("kf.service")).map(str::to_owned).collect::<Vec<_>>()));
        }
        ensure!(all[0].1.first() == all[1].1.first() && all[0].0 == all[1].0, "{language} {arguments:?}:\n{}\n{}\n{:?}\n{:?}", all[0].0.out, all[1].0.out, all[0].1, all[1].1);
    }
    Ok(())
}

/// Whatever is in the folders, ours ends, and what is right in there counts.
#[test]
#[ignore = "needs KDE's programs"]
fn nothing_hangs() -> Result<()> {
    let mut stage = Stage::new()?;
    // A build for looking for mistakes is slow.
    stage.patience = Duration::from_secs(if cfg!(debug_assertions) { 60 } else { 20 });
    let good = ("more/applications/good.desktop".to_owned(), text("[Desktop Entry]\nType=Application\nName=Good one\nExec=a\nMimeType=text/plain;\n"));
    let menu = |inside: &str| text(&format!("<Menu>\n<Name>A</Name>\n<DefaultAppDirs/>\n<Include>\n<All/>\n</Include>\n{inside}</Menu>\n"));
    let deep = format!("{}{}", "<Menu><Name>x</Name>".repeat(100_000), "</Menu>".repeat(100_000));
    let wide: String = (0..20_000).map(|n| format!("<Menu><Name>n{n}</Name><Include><All/></Include></Menu>")).collect();
    let not = format!("<Include>{}{}</Include>", "<Not>".repeat(150), "</Not>".repeat(150));
    let any: Vec<u8> = b"<Menu>".iter().copied().chain((0..=255).cycle()).take(100_000).collect();
    let cases: Vec<(&str, Vec<(String, What)>)> = vec![
        ("pipes", vec![("more/applications/a.desktop".into(), What::Pipe), ("config/mimeapps.list".into(), What::Pipe), ("config/kdeglobals".into(), What::Pipe), ("system/menus/b.menu".into(), What::Pipe), ("system/menus/applications.menu".into(), menu("<MergeFile>b.menu</MergeFile>")), ("more/desktop-directories/a.directory".into(), What::Pipe), ("more/mime/packages/a".into(), What::Pipe)]),
        ("devices", vec![("more/applications/a.desktop".into(), What::Link("/dev/zero".into())), ("config/mimeapps.list".into(), What::Link("/dev/zero".into())), ("system/menus/b.menu".into(), What::Link("/dev/zero".into())), ("system/menus/applications.menu".into(), menu("<MergeFile>b.menu</MergeFile>")), ("config/kdeglobals".into(), What::Link("/dev/zero".into()))]),
        ("a menu in itself", vec![("system/menus/applications.menu".into(), menu("<MergeFile>applications.menu</MergeFile><MergeFile>b.menu</MergeFile>")), ("system/menus/b.menu".into(), menu("<MergeFile>applications.menu</MergeFile><MergeFile>b.menu</MergeFile>"))]),
        ("a missing file", vec![("system/menus/applications.menu".into(), menu("<DefaultMergeDirs/>")), ("system/menus/applications-merged/a.menu".into(), menu("<MergeFile>gone.menu</MergeFile>")), ("system/menus/applications-merged/b.menu".into(), menu("<MergeFile>gone.menu</MergeFile>"))]),
        ("many files", (0..30).map(|n| (format!("system/menus/{}.menu", if n == 0 { "applications".into() } else { n.to_string() }), menu(&format!("<MergeFile>{}.menu</MergeFile>", n + 1).repeat(2)))).collect()),
        ("a folder in itself", vec![("system/menus/applications.menu".into(), menu("<LegacyDir>@/home/old</LegacyDir><AppDir>@/home/old</AppDir>")), ("home/old/up".into(), What::Link("@/home/old".into())), ("home/old/again".into(), What::Link("@/home/old".into())), ("more/mime/up".into(), What::Link("..".into())), ("more/mime/again".into(), What::Link(".".into()))]),
        ("a deep menu", vec![("system/menus/applications.menu".into(), menu(&deep))]),
        ("a wide menu", vec![("system/menus/applications.menu".into(), menu(&wide))]),
        ("many marks", vec![("system/menus/applications.menu".into(), menu(&format!("<Layout{}/>", (0..300_000).map(|n| format!(" a{n}=''")).collect::<String>())))]),
        ("a wide layout", vec![("system/menus/applications.menu".into(), menu(&format!("<DefaultLayout>{}</DefaultLayout>{}", "<Merge type='all'/>".repeat(100_000), (0..7900).map(|n| format!("<Menu><Name>n{n}</Name></Menu>")).collect::<String>())))]),
        ("a long name", vec![("system/menus/applications.menu".into(), menu(&format!("<Menu><Name>{}</Name>{}</Menu>", "n".repeat(4_000_000), (0..7900).map(|n| format!("<Menu><Name>n{n}</Name></Menu>")).collect::<String>())))]),
        ("a deep move", vec![("system/menus/applications.menu".into(), menu(&format!("<Menu><Name>x</Name></Menu>{}", format!("<Move><Old>x</Old><New>{}x</New></Move><Move><Old>a</Old><New>x</New></Move>", "a/".repeat(190)).repeat(1000))))]),
        ("nothing but not", vec![("system/menus/applications.menu".into(), menu(&not))]),
        ("no menu", vec![("system/menus/applications.menu".into(), What::Pipe)]),
        ("a broken menu", vec![("system/menus/applications.menu".into(), What::Text(any.clone()))]),
        ("no text", vec![("system/menus/b.menu".into(), What::Text(any.clone())), ("system/menus/applications.menu".into(), menu("<MergeFile>b.menu</MergeFile>")), ("more/applications/a.desktop".into(), What::Text((0..=255).cycle().take(100_000).collect())), ("config/mimeapps.list".into(), What::Text(vec![0xff; 100_000]))]),
    ];
    let mut bad = Vec::new();
    let pipes = cases[0].1.clone();
    for (name, mut files) in cases {
        files.extend([good.clone(), kinds()]);
        let case = Case { files, ..Case::default() };
        stage.prepare(&case)?;
        let start = Instant::now();
        let seen = stage.run(1, &case)?;
        println!("{name}: {:?} after {:.2} s", seen.code, start.elapsed().as_secs_f64());
        let has_good = cache(&seen).is_ok_and(|(_, b)| b.windows(16).any(|w| w == b"\0G\0o\0o\0d\0 \0o\0n\0e"));
        // Programs are found through the menu, with KDE's as well.
        if seen.code != Some(0) || has_good == ["no menu", "a broken menu"].contains(&name) {
            bad.push(name);
        }
    }
    ensure!(bad.is_empty(), "{bad:?}");
    // Many menus with all of many programs need more memory than there is: with KDE's, it makes a file of gigabytes. Ours ends
    // then, and what was there stays.
    let all: String = (0..7900).map(|n| format!("<Menu><Name>n{n}</Name><Include><All/></Include></Menu>")).collect();
    let mut files = vec![("system/menus/applications.menu".into(), menu(&all)), good, kinds()];
    files.extend((0..2000).map(|n| (format!("more/applications/{}{n}.desktop", "a".repeat(200)), text("[Desktop Entry]\nType=Application\nName=a\nExec=a\n"))));
    let case = Case { files, ..Case::default() };
    stage.prepare(&case)?;
    stage.patience = Duration::from_secs(200);
    let (start, seen) = (Instant::now(), stage.run(1, &case)?);
    println!("a menu for gigabytes: {:?} after {:.2} s", seen.code, start.elapsed().as_secs_f64());
    ensure!(seen.code.is_some_and(|c| c < 0) && !seen.files.keys().any(|f| f.to_string_lossy().ends_with('=')));
    ensure!(stage.left.load(Ordering::Relaxed) == 0, "KDE's program has done the work");
    // What is left to KDE's program ends as well.
    stage.prepare(&Case { files: pipes, ..Case::default() })?;
    let (start, seen) = (Instant::now(), stage.run(1, &Case::default())?);
    println!("a pipe for KDE's program: {:?} after {:.2} s: {}", seen.code, start.elapsed().as_secs_f64(), stage.complaints());
    ensure!(seen.code == Some(1) && stage.complaints().contains("it hangs"));
    Ok(())
}

/// Whether the file is still good: the same as KDE's library thinks, whatever has changed
#[test]
#[ignore = "needs KDE's programs"]
fn same_checks() -> Result<()> {
    let (mut stage, mut r, mut renewed, mut crashes) = (Stage::new()?, Random(seed() * 53 + 11), [0; 2], 0);
    stage.patience = Duration::from_secs(10);
    let root = stage.world.folder.clone();
    for _ in 0..200 {
        let case = usual(&mut r);
        stage.prepare(&case)?;
        let Ok(file) = cache(&stage.run(1, &case)?).map(|(name, _)| root.join(name)) else {
            // Ours has left it to KDE's, and that has crashed.
            ensure!(cache(&stage.run(0, &case)?).is_err());
            continue;
        };
        // The times are in thousandths of a second.
        thread::sleep(Duration::from_millis(3));
        let mut said = Vec::new();
        for _ in 0..r.below(3) {
            let name = r.one(&["data/applications", "more/applications", "more/applications/deep", "more/mime", "much/mime/packages", "config", "system/menus", "system/menus/deep", "home/apps", "data/desktop-directories", "config/mimeapps.list", "system/mimeapps.list", "data/applications/mimeapps.list", "config/kde-mimeapps.list", "much/applications"]);
            let path = root.join(name);
            let what = r.below(4);
            match what {
                0 if path.is_dir() => fs::write(path.join("new"), "")?,
                0 if path.parent().is_some_and(Path::is_dir) => fs::write(&path, "")?,
                1 if path.is_dir() => fs::remove_dir_all(&path)?,
                1 => _ = fs::remove_file(&path),
                2 if path.exists() => File::open(&path)?.set_modified(SystemTime::now() - Duration::from_secs(r.one(&[0, 100_000])))?,
                3 if !path.is_file() => fs::create_dir_all(path.join("inside"))?,
                _ => continue,
            }
            said.push((name, what));
        }
        let mut bytes = fs::read(&file)?;
        if r.below(12) == 0 {
            // An older kind of file
            bytes[3] = 1;
            said.push(("version", 0));
        }
        let mut is_new = Vec::new();
        for side in 0..2 {
            fs::write(&file, &bytes)?;
            let before = fs::metadata(&file)?;
            let seen = stage.finish(if side == 0 { stage.command(READER, &case) } else { let mut c = stage.command(PROGRAMS[1], &case); c.arg("--check"); c })?;
            if side == 0 && seen.code != Some(0) {
                // A menu that is gone makes KDE's library take the usual one, and that takes in this one again, for ever.
                crashes += 1;
                break;
            }
            ensure!(seen.code == Some(0), "{:?} {}", seen.code, stage.complaints());
            let now = fs::metadata(&file)?;
            is_new.push(std::os::unix::fs::MetadataExt::ino(&before) != std::os::unix::fs::MetadataExt::ino(&now));
        }
        if is_new.is_empty() {
            continue;
        }
        ensure!(is_new[0] == is_new[1], "{said:?}: {is_new:?} {}", describe(&case, &[Seen::default(), Seen::default()]));
        renewed[usize::from(is_new[0])] += 1;
    }
    println!("{renewed:?} still good and new, {crashes} times KDE's library crashed, {:?} left to KDE's", stage.left);
    ensure!(stage.left.into_inner() < 25 && renewed.iter().all(|n| *n > 30) && crashes < 20);
    Ok(())
}

/// If somebody else writes the file for ever, ours gives up, and what was there stays.
#[test]
#[ignore = "needs KDE's programs"]
fn waits_for_others() -> Result<()> {
    let mut stage = Stage::new()?;
    stage.patience = Duration::from_secs(80);
    let case = Case { variables: vec![("KDESYCOCA", "@/cache/file".into())], files: vec![kinds()], ..Case::default() };
    stage.prepare(&case)?;
    stage.run(1, &case)?;
    let [file, lock] = ["cache/file", "cache/file.lock"].map(|f| stage.world.folder.join(f));
    let before = fs::read(&file)?;
    // As Qt does it
    let mut held = File::create(&lock)?;
    writeln!(held, "{}\ncompare\n{}", std::process::id(), fs::read_to_string("/proc/sys/kernel/hostname")?.trim())?;
    held.lock()?;
    let start = Instant::now();
    let seen = stage.finish(stage.command(PROGRAMS[1], &case))?;
    ensure!(seen.code == Some(255) && fs::read(&file)? == before && (55..70).contains(&start.elapsed().as_secs()), "{:?} after {:?}", seen.code, start.elapsed());
    Ok(())
}

const PEAK: &str = r#"
#include <stdio.h>
#include <stdlib.h>
__attribute__((destructor)) static void end(void) {
    char line[256];
    long all = 0, own = 0, n;
    FILE *in = fopen("/proc/self/status", "r"), *out = fopen(getenv("PEAK"), "w");
    while (in && fgets(line, sizeof line, in)) {
        if (sscanf(line, "VmHWM: %ld", &n) == 1) all = n;
        if (sscanf(line, "RssAnon: %ld", &n) == 1) own = n;
    }
    if (out) fprintf(out, "%ld kB, %ld kB of its own", all, own), fclose(out);
}"#;

/// With all programs of the image. KDE's is measured with and without reading everything again.
#[test]
#[ignore = "needs KDE's programs"]
fn costs() -> Result<()> {
    let stage = Stage::new()?;
    let [source, library, peak] = ["peak.c", "peak.so", "peak"].map(|f| stage.world.folder.join(f));
    fs::write(&source, PEAK)?;
    ensure!(Command::new("gcc").args(["-shared", "-fPIC", "-o"]).args([&library, &source]).status()?.success(), "no gcc");
    let case = system();
    stage.prepare(&case)?;
    for (side, program, argument) in [("KDE's, everything", PROGRAMS[0], Some("--noincremental")), ("KDE's, nothing new", PROGRAMS[0], None), ("ours", PROGRAMS[1], None)] {
        stage.run(1, &case)?;
        let mut times = Vec::new();
        for _ in 0..30 {
            let start = Instant::now();
            ensure!(stage.command(program, &case).args(argument).stderr(Stdio::null()).status()?.success());
            times.push(start.elapsed());
        }
        times.sort();
        ensure!(stage.command(program, &case).args(argument).stderr(Stdio::null()).env("LD_PRELOAD", &library).env("PEAK", &peak).status()?.success());
        println!("{side}: {:.1} ms, {}", times[times.len() / 2].as_secs_f64() * 1000., fs::read_to_string(&peak)?);
    }
    Ok(())
}
