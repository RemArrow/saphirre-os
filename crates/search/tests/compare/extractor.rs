// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our program that looks into files, next to KDE's baloo_file_extractor. Both get the same files, an index in which
//! nobody has read them yet, and the same orders. Their answers and all tables of the index have to be the same.
//!
//! Different on purpose:
//! - Files that only KDE's program can read come last in a round. So what is said about one file is compared, and not
//!   which file comes first.
//! - A file that KDE's crashes or hangs with is given up at once, and we go on. KDE's needs the indexer for that, which
//!   starts it again and again until it knows whose fault it was.
use super::*;
use crate::disk::{Disk, Step};
use crate::folders::{Folders, Settings};
use crate::index::{Edit, Id, Known};
use std::os::unix::process::CommandExt;
use std::sync::mpsc;

/// So long a round may take at the most, whoever else needs the processor.
const PATIENCE: Duration = Duration::from_mins(20);
const EXTRACTORS: [&str; 2] = ["/usr/lib/kf6/baloo_file_extractor", "/work/target/release/saphirre-search extractor"];
/// Files, and an index that knows them only from outside
pub struct Case {
    pub world: World,
    pub home: PathBuf,
    pub files: Vec<(Id, String)>,
    base: PathBuf,
}

/// What came of it
pub struct Done {
    /// What it has said about each file, in its order
    pub said: BTreeMap<String, String>,
    pub code: Option<i32>,
    /// It took too long.
    pub was_stopped: bool,
    pub index: Dump,
    pub log: String,
    /// Seconds, processor time in ms, and the most memory in MB, all of its parts together
    pub cost: [f64; 3],
}

/// Everything below a process, and itself
pub fn family(id: u32) -> Vec<u32> {
    let below = fs::read_to_string(format!("/proc/{id}/task/{id}/children")).unwrap_or_default();
    [id].into_iter().chain(below.split_whitespace().filter_map(|c| c.parse().ok()).flat_map(family)).collect()
}

/// Memory that nobody shares with it, in kB
/// How long a process has used the processor, in hundredths of a second
pub fn time_of(process: u32) -> u64 {
    let text = fs::read_to_string(format!("/proc/{process}/stat")).unwrap_or_default();
    text.rsplit_once(')').map_or(0, |(_, rest)| rest.split_ascii_whitespace().skip(11).take(2).filter_map(|n| n.parse::<u64>().ok()).sum())
}

/// The same for it and everything below it
fn work(id: u32) -> Duration { Duration::from_millis(family(id).into_iter().map(time_of).sum::<u64>() * 10) }

fn memory(id: u32) -> u64 {
    let text = fs::read_to_string(format!("/proc/{id}/smaps_rollup")).unwrap_or_default();
    text.lines().filter(|l| l.starts_with("Private")).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum()
}

impl Case {
    /// `fill` puts files into a folder.
    pub fn new(name: &str, settings: &str, fill: impl FnOnce(&Path) -> Result<()>) -> Result<Self> {
        let home = place(name)?.join("home");
        fill(&home)?;
        let mut world = World::new("Europe/Berlin")?;
        world.write("config/baloofilerc", settings)?;
        fs::create_dir_all(world.folder.join("runtime"))?;
        world.variables = vec![("HOME".into(), home.to_string_lossy().into()), ("XDG_RUNTIME_DIR".into(), world.folder.join("runtime").to_string_lossy().into())];
        let base = world.folder.join("base");
        let (disk, store, mut files) = (Disk::new(), Store::open(&base)?, Vec::new());
        let only = Settings::only(vec![home.to_string_lossy().into()], Vec::new(), false);
        let folders = Folders::new(if settings.contains("exclude filters=\n") { only.with_all_names() } else { only }, &[]);
        let mut edit = Edit::new(store.change()?);
        disk.walk(&folders, &home.to_string_lossy(), |step| {
            if let Step::File(found) = step {
                let mut file = disk.file(&found, false);
                // Also empty ones. The indexer wouldn't ask for them.
                file.is_unread = disk::is_file(&found.stat);
                if file.is_unread {
                    files.push((found.id, found.path.to_owned()));
                }
                edit.add(&file, &|path| disk.id_of(path))?;
            }
            Ok(())
        })?;
        edit.commit()?;
        files.sort_by(|a, b| a.1.cmp(&b.1));
        Ok(Self { world, home, files, base })
    }

    /// Does something to the index that both begin with.
    pub fn edit(&self, work: impl FnOnce(&mut Edit) -> Result<()>) -> Result<()> {
        let store = Store::open(&self.base)?;
        let mut edit = Edit::new(store.change()?);
        work(&mut edit)?;
        edit.commit()
    }

    pub fn ids(&self) -> Vec<Id> { self.files.iter().map(|f| f.0).collect() }

    pub fn command(&self, which: usize, data: &Path) -> Command {
        let mut command = self.world.command(EXTRACTORS[which]);
        command.env("BALOO_DB_PATH", data).env_remove("LD_PRELOAD").env_remove("CLOCK");
        command
    }

    /// Lets one of them read these files, in rounds of 40, as the indexer does it. Whoever works longer than `limit` on a
    /// round is stopped. On a busy computer it may wait much longer than that, so waiting doesn't count until `PATIENCE`.
    pub fn run(&self, which: usize, files: &[Id], is_fast: bool, limit: Duration) -> Result<Done> { self.run_with(which, files, is_fast, limit, |_| {}, |_| {}) }


    /// Ours, on a kernel that doesn't know some calls
    pub fn run_without(&self, calls: &[libc::c_long], files: &[Id]) -> Result<Done> { self.run_beside(calls, files, |_| {}) }

    /// The same, while somebody else does something to it again and again
    pub fn run_beside(&self, calls: &[libc::c_long], files: &[Id], beside: impl FnMut(u32)) -> Result<Done> {
        let step = |code, value, no| libc::sock_filter { code, jt: 0, jf: no, k: value };
        let mut steps = vec![step(0x20, 0, 0)];
        calls.iter().for_each(|call| steps.extend([step(0x15, *call as u32, 1), step(0x06, 0x0005_0000 | libc::ENOSYS as u32, 0)]));
        steps.push(step(0x06, 0x7fff_0000, 0));
        self.run_with(1, files, true, Duration::from_mins(5), |command| {
            // SAFETY: Two calls to the kernel, in the child that becomes our program
            unsafe {
                command.pre_exec(move || {
                    let all = libc::sock_fprog { len: steps.len() as u16, filter: steps.as_ptr().cast_mut() };
                    let is_done = libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0 && libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &raw const all) == 0;
                    if is_done { Ok(()) } else { Err(std::io::Error::last_os_error()) }
                });
            }
        }, beside)
    }

    fn run_with(&self, which: usize, files: &[Id], is_fast: bool, limit: Duration, prepare: impl FnOnce(&mut Command), mut beside: impl FnMut(u32)) -> Result<Done> {
        let data = self.world.folder.join(["kde", "ours"][which]);
        _ = fs::remove_dir_all(&data);
        fs::create_dir_all(&data)?;
        fs::copy(self.base.join("index"), data.join("index"))?;
        let log = data.join("log");
        let mut command = self.command(which, &data);
        prepare(&mut command);
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(fs::File::create(&log)?).spawn()?;
        let start = Instant::now();
        let (mut orders, mut news) = child.stdin.take().zip(child.stdout.take()).context("pipes")?;
        let (tell, hear) = mpsc::channel();
        thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(size) = news.read(&mut buffer) {
                if size == 0 || tell.send(buffer[..size].to_vec()).is_err() {
                    break;
                }
            }
        });
        let (mut order, mut bytes, mut most, mut was_stopped) = (Vec::new(), Vec::new(), 0, false);
        orders.write_all(if is_fast { b"F" } else { b"S" })?;
        'rounds: for round in files.chunks(40) {
            let mut all = vec![b'B'];
            all.extend((round.len() as u32).to_be_bytes());
            round.iter().for_each(|id| all.extend(id.to_be_bytes()));
            if orders.write_all(&all).is_err() {
                break;
            }
            let (start, before) = (Instant::now(), work(child.id()));
            loop {
                while let Some((what, path)) = message(&mut bytes) {
                    if what == 'B' {
                        continue 'rounds;
                    }
                    order.push((what, path));
                }
                beside(child.id());
                match hear.recv_timeout(Duration::from_millis(20)) {
                    Ok(more) => bytes.extend(more),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break 'rounds,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        most = most.max(family(child.id()).into_iter().map(memory).sum());
                        if work(child.id()).saturating_sub(before) > limit || start.elapsed() > PATIENCE.max(limit) {
                            child.kill()?;
                            was_stopped = true;
                            break 'rounds;
                        }
                    }
                }
            }
        }
        most = most.max(family(child.id()).into_iter().map(memory).sum());
        let time = start.elapsed();
        drop(orders);
        // SAFETY: Plain numbers, and the kernel fills them in. Nobody else waits for this child.
        let (status, used) = unsafe {
            let (mut status, mut used, mut tries) = (0, std::mem::zeroed::<libc::rusage>(), 0);
            while libc::wait4(child.id().cast_signed(), &raw mut status, libc::WNOHANG, &raw mut used) == 0 {
                tries += 1;
                ensure!(tries < 6000, "{} doesn't end", EXTRACTORS[which]);
                thread::sleep(Duration::from_millis(10));
            }
            (status, used)
        };
        let ms = |t: libc::timeval| t.tv_sec as f64 * 1000. + t.tv_usec as f64 / 1000.;
        let mut said = BTreeMap::<String, String>::new();
        order.into_iter().for_each(|(what, path)| said.entry(path).or_default().push(what));
        let index = dump(&data)?;
        Ok(Done {
            said, index, was_stopped,
            code: libc::WIFEXITED(status).then(|| libc::WEXITSTATUS(status)),
            log: fs::read_to_string(&log)?,
            cost: [time.as_secs_f64(), ms(used.ru_utime) + ms(used.ru_stime), most as f64 / 1024.],
        })
    }

    /// What the commands around the search say about both indexes, KDE's and ours. Those are what people see.
    pub fn check_shown(&self, words: &[&str]) -> Result<()> {
        let folder = self.world.folder.join("tools");
        fs::create_dir_all(&folder)?;
        for (name, words) in [("balooshow6", [&["-x"], &self.files.iter().map(|f| &*f.1).collect::<Vec<_>>()[..]].concat()), ("baloosearch6", words.to_vec())] {
            _ = std::os::unix::fs::symlink(PROGRAMS[1], folder.join(name));
            let mut all = Vec::new();
            for (program, data) in [("/usr/bin", "kde"), ("/usr/bin", "ours")].into_iter().chain([(&*folder.to_string_lossy(), "kde"), (&*folder.to_string_lossy(), "ours")]) {
                let done = self.world.command(&format!("{program}/{name}")).arg0(name).args(&words).env("BALOO_DB_PATH", self.world.folder.join(data)).env_remove("LD_PRELOAD").stdin(Stdio::null()).output()?;
                let text = String::from_utf8_lossy(&done.stdout).into_owned();
                // KDE's has another order each time.
                let mut lines: Vec<String> = text.lines().filter(|l| !l.starts_with("Elapsed")).map(Into::into).collect();
                lines.sort_unstable();
                ensure!(done.status.success() && lines.len() > 1, "{program}/{name} says about {data}: {text} {}", String::from_utf8_lossy(&done.stderr));
                all.push(lines);
            }
            println!("{name}: {} lines", all[0].len());
            ensure!(all.iter().all(|l| *l == all[0]), "{name} says something else: {all:?}");
        }
        Ok(())
    }

    /// Both, and everything about them has to be the same.
    pub fn compare(&self, files: &[Id], is_fast: bool) -> Result<[Done; 2]> {
        let (kde, ours) = thread::scope(|scope| {
            let kde = scope.spawn(|| self.run(0, files, is_fast, Duration::from_secs(120)));
            let ours = self.run(1, files, is_fast, Duration::from_secs(300));
            (kde.join().expect("thread"), ours)
        });
        let all = [kde.context("KDE's")?, ours.context("ours")?];
        self.check(&all)?;
        Ok(all)
    }

    pub fn check(&self, all: &[Done; 2]) -> Result<()> { self.check_without(all, &[]) }

    /// Without these files, which KDE's doesn't come to an end with
    pub fn check_without(&self, all: &[Done; 2], without: &[String]) -> Result<()> {
        let [kde, ours] = all;
        let mut wrong: Vec<String> = kde.said.keys().chain(ours.said.keys()).collect::<BTreeSet<_>>().into_iter().filter(|p| kde.said.get(*p) != ours.said.get(*p) && !without.contains(p)).map(|p| format!("{p}: KDE's says {:?} and ours {:?}", kde.said.get(p), ours.said.get(p))).collect();
        if kde.code != ours.code {
            wrong.push(format!("They end with {:?} and {:?}", kde.code, ours.code));
        }
        let count = different([&kde.index, &ours.index]).len();
        let all = [known(&kde.index), known(&ours.index)];
        let nothing = About::default();
        for (id, name) in self.files.iter().filter(|f| !without.contains(&f.1)) {
            let [kde, ours] = [0, 1].map(|which: usize| all[which].get(id).unwrap_or(&nothing));
            let show = |a: &About, b: &About| a.iter().filter(|(word, about)| b.get(*word) != Some(about)).take(8).map(|(word, about)| format!("{} {about}", String::from_utf8_lossy(word))).collect::<Vec<_>>().join(", ");
            if kde != ours {
                wrong.push(format!("{name}:\n  KDE's: {}\n  ours:  {}", show(kde, ours), show(ours, kde)));
            }
        }
        if count > 0 && wrong.is_empty() && without.is_empty() {
            wrong = different([&kde.index, &ours.index]).into_iter().take(20).map(|l| l.chars().take(1500).collect()).collect();
        }
        wrong.truncate(30);
        ensure!(wrong.is_empty(), "{count} differences in the index\n{}\nKDE's log: {}\nOurs: {}", wrong.join("\n"), end_of(&kde.log), end_of(&ours.log));
        Ok(())
    }
}

/// All words of a file with their places, and what programs show about it
type About = BTreeMap<Vec<u8>, String>;

fn known(index: &Dump) -> BTreeMap<Id, About> {
    let mut all = BTreeMap::<Id, About>::new();
    for ((table, key), values) in index {
        let id = key.first_chunk().map_or(0, |id| Id::from_ne_bytes(*id));
        match *table {
            "docterms" => codec::read_words(&values[0]).into_iter().for_each(|word| _ = all.entry(id).or_default().entry(word).or_default()),
            "positiondb" => codec::read_places(&values[0]).into_iter().for_each(|(id, places)| _ = all.entry(id).or_default().insert(key.clone(), format!("{places:?}"))),
            "documentdatadb" | "indexingleveldb" | "failediddb" => _ = all.entry(id).or_default().insert(table.as_bytes().to_vec(), String::from_utf8_lossy(&values[0]).into()),
            _ => {}
        }
    }
    all
}

fn end_of(log: &str) -> String { log.lines().rev().take(20).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n") }

fn message(bytes: &mut Vec<u8>) -> Option<(char, String)> {
    let what = char::from(*bytes.first()?);
    if what == 'B' {
        bytes.remove(0);
        return Some((what, String::new()));
    }
    let size = u32::from_be_bytes(*bytes.get(1..5)?.first_chunk()?);
    let size = if size == u32::MAX { 0 } else { size as usize };
    let text: Vec<u16> = bytes.get(5..5 + size)?.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
    bytes.drain(..5 + size);
    Some((what, String::from_utf16_lossy(&text)))
}

fn run(program: &str, words: &[&str]) -> Result<()> {
    let done = Command::new(program).args(words).stdin(Stdio::null()).output()?;
    ensure!(done.status.success(), "{program} {words:?}: {}", String::from_utf8_lossy(&done.stderr));
    Ok(())
}

/// Files that need KDE's libraries
pub fn media(home: &Path) -> Result<()> {
    let to = |name: &str| home.join(name).to_string_lossy().into_owned();
    fs::copy("/usr/share/cups/data/default-testpage.pdf", home.join("page.pdf"))?;
    fs::copy("/usr/share/cups/data/form_english.pdf", home.join("form.pdf"))?;
    let tone = ["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=1", "-metadata", "title=A tone", "-metadata", "artist=Somebody Else", "-metadata", "album=Tönë"];
    for name in ["tone.flac", "tone.wav", "tone.mp3", "tone.opus", "tone.ogg"] {
        run("ffmpeg", &[&tone[..], &[&to(name)]].concat())?;
    }
    let film = ["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=duration=1:size=64x48:rate=5"];
    for name in ["film.mkv", "film.webm", "film.avi"] {
        run("ffmpeg", &[&film[..], &["-metadata", "title=A film", &to(name)]].concat())?;
    }
    for name in ["photo.jpg", "photo.png", "photo.tiff", "photo.webp", "photo.gif", "photo.bmp"] {
        run("ffmpeg", &[&film[..], &["-frames:v", "1", "-update", "1", &to(name)]].concat())?;
    }
    for name in ["photo.jpg", "photo.png", "photo.tiff", "photo.webp"] {
        run("exiv2", &["-M", "set Exif.Photo.DateTimeOriginal 2024:05:06 07:08:09", "-M", "set Exif.Image.Model A camera", "-M", "set Exif.Photo.FNumber 28/10", "-M", "set Exif.Image.ImageDescription A cat", &to(name)])?;
    }
    Ok(())
}

/// All answers and all orders: files that are gone, unwanted, of a kind that nobody wants, too large, unreadable,
/// empty, with another content than their name says, and changed meanwhile
#[test]
#[ignore = "needs KDE's program"]
fn same_reader() -> Result<()> {
    let settings = "[General]\nindex hidden folders=true\nexclude folders[$e]=$HOME/not here\n";
    let case = Case::new("reader", settings, |home| {
        for folder in ["not here", ".hidden", "deep/er", "leftover.d"] {
            fs::create_dir_all(home.join(folder))?;
        }
        for (name, text) in [("a.txt", "Some words of a text"), ("not here/a.txt", "words"), (".hidden/b.txt", "hidden words"), ("deep/er/ä ö.txt", "Größe"), ("code.c", "int main() {}"), ("no ending", "just text"), ("no ending either", "<?xml version=\"1.0\"?><a>text</a>"), ("empty.txt", ""), ("empty", ""), ("gone.txt", "soon gone"), ("old.tmp", "unwanted name"), ("lie.pdf", "This isn't a PDF."), ("lie.jpg", "Neither is this a photo."), ("lie.txt", "\0\x01\x02 binary"), ("mail.mbox", "From: somebody\n\nHello"), ("other.txt", "another file will be here"), ("script.sh", "#!/bin/sh\necho hello"), ("data.json", "{\"a\": 1}"), ("closed.txt", "Nobody may read this."), ("changed.txt", "text"), ("known.txt", "text"), ("renamed.txt", "text"), ("link.txt", "text")] {
            fs::write(home.join(name), text)?;
        }
        fs::write(home.join("large.txt"), "words ".repeat(1_800_000))?;
        fs::write(home.join("large.mbox"), "From: somebody\n".repeat(700_000))?;
        fs::write(home.join("almost large.txt"), &"x\n".repeat(5 << 20)[1..])?;
        fs::copy("/usr/share/cups/data/form_english.pdf", home.join("dot."))?;
        run("bsdtar", &["-caf", &home.join("some.zip").to_string_lossy(), "-C", "/usr/share/licenses", "."])?;
        media(home)
    })?;
    let id = |name: &str| case.files.iter().find(|f| f.1.ends_with(name)).map(|f| f.0).context(name.to_owned());
    fs::remove_file(case.home.join("gone.txt"))?;
    fs::remove_file(case.home.join("link.txt"))?;
    std::os::unix::fs::symlink("a.txt", case.home.join("link.txt"))?;
    // The same name, but another file
    fs::write(case.home.join("new"), "new")?;
    fs::rename(case.home.join("new"), case.home.join("other.txt"))?;
    let known = id("known.txt")?;
    // Somebody has read this one before, and nobody could read that one.
    case.edit(|edit| {
        edit.set_content(known, &[(b"old".to_vec(), vec![1, 2])].into(), b"{\"M\":\"text/x-old\"}")?;
        edit.want_read(known, edit.times(known)?)?;
        edit.give_up(id("changed.txt")?)?;
        edit.want_read(id("changed.txt")?, edit.times(id("changed.txt")?)?)
    })?;
    let mut files = case.ids();
    // Nobody knows this file.
    files.push(0x1234_5678_9abc_def0);
    for is_fast in [true, false] {
        let [_, ours] = case.compare(&files, is_fast)?;
        println!("{} files, {}: {:?}", files.len(), ours.said.len(), ours.said.values().collect::<BTreeSet<_>>());
        ensure!(ours.said.values().map(|s| &**s).collect::<BTreeSet<_>>() == ["SF", "Si", "i", "l", "m", "s"].into(), "{:?}", ours.said);
        println!("Ours: {}", ours.log);
        case.check_shown(&["somebody"])?;
    }
    // One without anything in it, and one that comes twice
    case.compare(&[], true)?;
    let one = id("a.txt")?;
    case.compare(&[one, one], true).map(drop)
}
