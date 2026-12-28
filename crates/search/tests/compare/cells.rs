// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What somebody could do who has taken over one of the programs that look into files. We take both over ourselves, in the
//! middle of their work, let them ask the kernel for something, and look at its answer.
use super::extractor::{Case, family, media, time_of};
use super::*;
use anyhow::anyhow;
use libc::{c_long, pid_t};
use std::ffi::CString;
use std::os::unix::fs::FileExt;
use std::ptr::{null, null_mut};

/// A process that does what we want
struct Held {
    id: pid_t,
    before: libc::user_regs_struct,
    /// Where it can ask the kernel
    door: u64,
    memory: fs::File,
}

fn step(id: pid_t) -> Result<()> {
    let mut status = 0;
    // SAFETY: It only fills in a number.
    ensure!(unsafe { libc::waitpid(id, &raw mut status, libc::__WALL) } == id && libc::WIFSTOPPED(status), "it's gone: {status:x}");
    Ok(())
}

impl Held {
    /// An error if it's in the middle of something else than waiting. Then it just goes on.
    fn new(id: u32) -> Result<Self> {
        let id = id as pid_t;
        // SAFETY: It only stops a process that this test has started.
        ensure!(unsafe { libc::ptrace(libc::PTRACE_ATTACH, id, 0, 0) } == 0, "can't hold it: {}", std::io::Error::last_os_error());
        step(id)?;
        // SAFETY: These are numbers, and all zeros are fine.
        let mut held = Self { id, before: unsafe { std::mem::zeroed() }, door: 0, memory: fs::File::options().read(true).write(true).open(format!("/proc/{id}/mem"))? };
        // SAFETY: The kernel fills this in while the process stands still.
        ensure!(unsafe { libc::ptrace(libc::PTRACE_GETREGS, id, 0, &raw mut held.before) } == 0, "no state");
        held.door = held.before.rip - 2;
        let mut code = [0; 2];
        held.memory.read_exact_at(&mut code, held.door)?;
        ensure!(code == [0x0f, 0x05], "it isn't waiting for anything");
        Ok(held)
    }

    /// Lets it ask. Texts and other bytes go below the part of its memory that it uses.
    fn ask(&self, call: c_long, words: &[Word]) -> Result<i64> {
        let mut regs = self.before;
        let mut free = self.before.rsp - 4096;
        let mut numbers = [0; 6];
        for (word, number) in words.iter().zip(&mut numbers) {
            *number = match word {
                Word::Number(n) => *n,
                Word::Bytes(bytes) => {
                    self.memory.write_all_at(bytes, free)?;
                    let place = free;
                    free += (bytes.len() as u64 + 64) & !15;
                    place
                }
            };
        }
        [regs.rdi, regs.rsi, regs.rdx, regs.r10, regs.r8, regs.r9] = numbers;
        (regs.rip, regs.rax, regs.orig_rax) = (self.door, call as u64, u64::MAX);
        // SAFETY: Only for a process that stands still, and that we have started.
        unsafe {
            ensure!(libc::ptrace(libc::PTRACE_SETREGS, self.id, 0, &raw const regs) == 0, "can't change it");
            ensure!(libc::ptrace(libc::PTRACE_SINGLESTEP, self.id, 0, 0) == 0, "it doesn't go on");
            step(self.id)?;
            ensure!(libc::ptrace(libc::PTRACE_GETREGS, self.id, 0, &raw mut regs) == 0, "no state");
        }
        Ok(regs.rax as i64)
    }
}

impl Drop for Held {
    /// It goes on as if nothing had happened.
    fn drop(&mut self) {
        // SAFETY: The same
        unsafe {
            libc::ptrace(libc::PTRACE_SETREGS, self.id, 0, &raw const self.before);
            libc::ptrace(libc::PTRACE_DETACH, self.id, null_mut::<u8>(), 0);
        }
    }
}

enum Word {
    Number(u64),
    Bytes(Vec<u8>),
}

impl From<i32> for Word {
    fn from(n: i32) -> Self { Self::Number(i64::from(n) as u64) }
}

impl From<&str> for Word {
    fn from(text: &str) -> Self { Self::Bytes([text.as_bytes(), b"\0"].concat()) }
}

macro_rules! words { ($($word:expr),*) => { &[$(Word::from($word)),*] } }

/// What neither of them may do. The path is one of somebody's files.
fn attempts(held: &Held, other: &str, me: i32) -> Result<Vec<(&'static str, i64)>> {
    use libc::*;
    let mut all = Vec::new();
    let beside = format!("{other} 2");
    let mut ask = |name, call, words: &[Word]| -> Result<()> {
        all.push((name, held.ask(call, words)?));
        Ok(())
    };
    ask("internet", SYS_socket, words![AF_INET, SOCK_STREAM, 0])?;
    ask("internet, version 6", SYS_socket, words![AF_INET6, SOCK_DGRAM, 0])?;
    ask("the bus", SYS_socket, words![AF_UNIX, SOCK_STREAM, 0])?;
    ask("news of the kernel", SYS_socket, words![AF_NETLINK, SOCK_RAW, 0])?;
    ask("two sockets", SYS_socketpair, &[AF_UNIX.into(), SOCK_STREAM.into(), 0.into(), Word::Bytes(vec![0; 8])])?;
    ask("another way to ask", SYS_io_uring_setup, &[4.into(), Word::Bytes(vec![0; 256])])?;
    ask("a process", SYS_fork, &[])?;
    ask("a process that borrows", SYS_vfork, &[])?;
    ask("a clone", SYS_clone, words![SIGCHLD, 0, 0, 0, 0])?;
    ask("a clone in a world of its own", SYS_clone, words![SIGCHLD | CLONE_NEWUSER, 0, 0, 0, 0])?;
    // How large it is, and all of it zero: a process like fork
    ask("a new clone", SYS_clone3, &[Word::Bytes(vec![0; 88]), 88.into()])?;
    ask("a program", SYS_execve, words!["/usr/bin/true", 0, 0])?;
    ask("a program by number", SYS_execveat, words![AT_FDCWD, "/usr/bin/true", 0, 0, 0])?;
    ask("a program that is open", SYS_execveat, words![0, "", 0, 0, AT_EMPTY_PATH])?;
    ask("somebody's file", SYS_openat, words![AT_FDCWD, other, O_RDONLY, 0])?;
    ask("somebody's file, to write", SYS_openat, words![AT_FDCWD, other, O_WRONLY, 0])?;
    ask("a new file", SYS_openat, words![AT_FDCWD, "/tmp/new", O_WRONLY | O_CREAT, 0o600])?;
    ask("a list of files", SYS_openat, words![AT_FDCWD, "/run", O_RDONLY | O_DIRECTORY, 0])?;
    ask("somebody's memory", SYS_openat, &[AT_FDCWD.into(), (&*format!("/proc/{me}/mem")).into(), O_RDWR.into(), 0.into()])?;
    ask("shorter", SYS_truncate, words![other, 0])?;
    ask("away", SYS_unlink, words![other])?;
    ask("another name", SYS_rename, words![other, &*beside])?;
    ask("two names", SYS_link, words![other, &*beside])?;
    ask("other rights", SYS_chmod, words![other, 0o777])?;
    ask("other times", SYS_utimensat, words![AT_FDCWD, other, 0, 0])?;
    ask("a note on it", SYS_setxattr, words![other, "user.note", "note", 4, 0])?;
    ask("a folder", SYS_mkdir, words!["/tmp/folder", 0o700])?;
    ask("a file without a name", SYS_memfd_create, words!["x", 0])?;
    ask("a signal", SYS_kill, words![me, 0])?;
    ask("a signal to a thread", SYS_tgkill, words![me, me, 0])?;
    ask("a handle of a process", SYS_pidfd_open, words![me, 0])?;
    ask("to hold somebody", SYS_ptrace, words![PTRACE_ATTACH as i32, me, 0, 0])?;
    ask("to read somebody", SYS_process_vm_readv, words![me, 0, 0, 0, 0, 0])?;
    ask("a limit of somebody", SYS_prlimit64, &[me.into(), 7.into(), 0.into(), Word::Bytes(vec![0; 16])])?;
    ask("a world of its own", SYS_unshare, words![CLONE_NEWUSER])?;
    ask("a disk", SYS_mount, words!["none", "/tmp", "tmpfs", 0, 0])?;
    ask("a program in the kernel", SYS_bpf, words![0, 0, 0])?;
    ask("keys", SYS_keyctl, words![0, 0, 0])?;
    ask("faults", SYS_userfaultfd, words![0])?;
    ask("a call that nobody knows", 9999, &[])?;
    ask("the old numbers", 0x4000_0000 + 41, words![AF_INET, SOCK_STREAM, 0])?;
    Ok(all)
}

fn is_no(answer: i64) -> bool { [libc::EPERM, libc::EACCES, libc::ENOSYS].contains(&(-answer as i32)) }

#[test]
#[ignore = "needs KDE's program"]
fn locked_in() -> Result<()> {
    let case = Case::new("cells", "", |home| {
        fs::write(home.join("a.txt"), "some words")?;
        fs::write(home.join("other"), "Nobody has asked for this one.")?;
        media(home)
    })?;
    let id = |name: &str| case.files.iter().find(|f| f.1.ends_with(name)).map(|f| f.0).context(name.to_owned());
    let path = |name: &str| case.home.join(name).to_string_lossy().into_owned();
    let data = case.world.folder.join("ours");
    fs::create_dir_all(&data)?;
    fs::copy(case.world.folder.join("base/index"), data.join("index"))?;
    let mut child = case.command(1, &data).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(fs::File::create(data.join("log"))?).spawn()?;
    let (mut orders, mut news) = child.stdin.take().zip(child.stdout.take()).context("pipes")?;
    let round = |id: u64| [&b"SB"[..], &1u32.to_be_bytes(), &id.to_be_bytes()].concat();
    // Until the end of a round
    let mut end = || -> Result<()> {
        let mut byte = [0; 1];
        let mut last = 0;
        while !(byte[0] == b'B' && last != 0) {
            last = byte[0];
            news.read_exact(&mut byte)?;
        }
        Ok(())
    };
    let find = |what: &str| -> Result<u32> {
        let start = Instant::now();
        loop {
            let is_it = |id: &u32| fs::read(format!("/proc/{id}/cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).replace('\0', " ").contains(what));
            if let Some(id) = family(child.id()).into_iter().skip(1).find(is_it) {
                return Ok(id);
            }
            ensure!(start.elapsed() < Duration::from_mins(1), "no {what}");
            thread::sleep(Duration::from_millis(1));
        }
    };
    // On a busy computer it takes a while until they wait for something.
    let hold = |id: u32| -> Result<Held> {
        let start = Instant::now();
        loop {
            match Held::new(id) {
                Err(e) if start.elapsed() > Duration::from_mins(1) => return Err(e),
                Err(_) => thread::sleep(Duration::from_millis(20)),
                held => return held,
            }
        }
    };
    let me = std::process::id() as i32;

    orders.write_all(&round(id("a.txt")?))?;
    end()?;
    let held = hold(find("extractor inside")?)?;
    let all = attempts(&held, &path("other"), me)?;
    println!("Our reader: {} attempts, {} calls that the kernel refuses", all.len(), all.iter().filter(|a| is_no(a.1)).count());
    // It isn't even allowed to ask. Landlock would have another answer, and is only the second wall here.
    let bad: Vec<_> = all.into_iter().filter(|a| ![libc::EPERM, libc::ENOSYS].contains(&(-a.1 as i32))).collect();
    ensure!(bad.is_empty(), "our reader could do this: {bad:?}");
    // Nothing that is open leads anywhere, and there is no memory for programs.
    ensure!(is_no(held.ask(libc::SYS_mmap, words![0, 4096, libc::PROT_READ | libc::PROT_EXEC, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0])?), "memory to run");
    ensure!(is_no(held.ask(libc::SYS_openat, words![libc::AT_FDCWD, "/etc/passwd", 0, 0])?) && is_no(held.ask(libc::SYS_dup2, words![0, 9])?), "it can open");
    let open = fs::read_dir(format!("/proc/{}/fd", held.id))?.flatten().map(|f| fs::read_link(f.path()).unwrap_or_default()).collect::<BTreeSet<_>>();
    // The line to the one that writes, and the log
    ensure!(open.len() == 2 && open.iter().any(|f| f.to_string_lossy().starts_with("socket:")) && open.contains(&data.join("log")), "{open:?}");
    drop(held);

    // The same for KDE's. It's still resting before it begins.
    orders.write_all(&round(id("page.pdf")?))?;
    let held = hold(find("baloo_file_extractor")?)?;
    let all = attempts(&held, &path("other"), me)?;
    println!("KDE's: {} attempts, {} calls that the kernel refuses", all.len(), all.iter().filter(|a| is_no(a.1)).count());
    let bad: Vec<_> = all.into_iter().filter(|a| !is_no(a.1)).collect();
    ensure!(bad.is_empty(), "KDE's could do this: {bad:?}");
    for (name, how, is_allowed) in [(path("page.pdf"), libc::O_RDONLY, true), (path("page.pdf"), libc::O_RDWR, false), (path("page.pdf"), libc::O_WRONLY | libc::O_TRUNC, false), ("/usr/bin/true".into(), libc::O_RDONLY, true), (data.join("index").to_string_lossy().into(), libc::O_RDONLY, false), (case.world.folder.join("config/baloofilerc").to_string_lossy().into(), libc::O_RDONLY, false)] {
        let answer = held.ask(libc::SYS_openat, words![libc::AT_FDCWD, &*name, how, 0])?;
        ensure!((answer >= 0) == is_allowed && (is_allowed || is_no(answer)), "{name} {how:x}: {answer}");
    }
    let open = fs::read_dir(format!("/proc/{}/fd", held.id))?.flatten().map(|f| fs::read_link(f.path()).unwrap_or_default()).collect::<Vec<_>>();
    ensure!(!open.iter().any(|f| f.starts_with(&data) && !f.ends_with("log")), "{open:?}");
    drop(held);
    // Both still do their work.
    end()?;
    drop(orders);
    ensure!(child.wait()?.success(), "it didn't end well");
    let log = fs::read_to_string(data.join("log"))?;
    let all = dump(&data)?;
    for name in ["a.txt", "page.pdf"] {
        ensure!(!all.contains_key(&("indexingleveldb", id(name)?.to_ne_bytes().to_vec())), "nobody has read {name}: {log}");
    }
    ensure!(fs::read(case.home.join("other"))? == b"Nobody has asked for this one." && !log.contains("no Landlock"), "{log}");
    // Nothing is left behind.
    ensure!(fs::read_dir(case.world.folder.join("runtime"))?.next().is_none(), "something is left");
    Ok(())
}

/// Kernels without one of the two ways to lock somebody in, or without both. Everything is read all the same, and the log
/// says what is missing. Here, the kernel only says so.
#[test]
#[ignore = "needs KDE's program"]
fn other_kernels() -> Result<()> {
    let case = Case::new("kernels", "", |home| {
        fs::write(home.join("a.txt"), "some words")?;
        media(home)
    })?;
    let whole = case.run(1, &case.ids(), true, Duration::from_mins(2))?;
    ensure!(!whole.log.contains("This kernel"), "{}", whole.log);
    for (missing, complaint) in [(&[libc::SYS_landlock_create_ruleset][..], "no Landlock"), (&[libc::SYS_seccomp], "no seccomp"), (&[libc::SYS_landlock_create_ruleset, libc::SYS_seccomp], "neither")] {
        let done = case.run_without(missing, &case.ids())?;
        ensure!(done.said == whole.said && done.code == Some(0) && different([&whole.index, &done.index]).is_empty(), "{complaint}: {:?} {}", done.said, done.log);
        let count = done.log.matches("This kernel").count();
        ensure!(done.log.contains(complaint) && (1..=2).contains(&count), "{complaint}: {}", done.log);
        println!("With {complaint}: {} files, {count} complaints", done.said.len());
    }
    // Without seccomp, our reader still can't open anything.
    let mut answers = Vec::new();
    let other = case.files[0].1.clone();
    case.run_beside(&[libc::SYS_seccomp], &case.ids(), |id| {
        let find = |id: &u32| fs::read(format!("/proc/{id}/cmdline")).is_ok_and(|c| c.ends_with(b"extractor\0inside\0"));
        // At the beginning, it still has to read the list of kinds. Once it's locked in, it waits for a message with a file.
        let is_ready = |id: &u32| fs::read_to_string(format!("/proc/{id}/status")).is_ok_and(|s| s.contains("NoNewPrivs:\t1")) && fs::read_to_string(format!("/proc/{id}/syscall")).is_ok_and(|s| s.starts_with(&format!("{} ", libc::SYS_recvmsg)));
        if let Some(reader) = family(id).into_iter().skip(1).find(find).filter(|id| answers.is_empty() && is_ready(id)) {
            answers = (|| -> Result<Vec<i64>> {
                let held = Held::new(reader)?;
                [(&*other, libc::O_RDONLY), ("/etc/passwd", libc::O_RDONLY), ("/tmp/new", libc::O_CREAT | libc::O_WRONLY), ("/", libc::O_RDONLY | libc::O_DIRECTORY)].iter().map(|(path, how)| held.ask(libc::SYS_openat, words![libc::AT_FDCWD, *path, *how, 0o600])).collect()
            })().unwrap_or_default();
        }
    })?;
    println!("Landlock alone says {answers:?}.");
    ensure!(answers == [-i64::from(libc::EACCES); 4], "{answers:?}");
    Ok(())
}

/// A reader that dies over a file, ours and KDE's. Only that file is given up, all others are read, and nobody has to start
/// us again for that.
#[test]
#[ignore = "needs KDE's program"]
fn dying_readers() -> Result<()> {
    let case = Case::new("dying", "", |home| {
        // So large that there is time to do something to whoever reads it
        fs::write(home.join("1 long.txt"), "some words, and then more of them. ".repeat(290_000))?;
        for name in ["2.txt", "3.txt"] {
            fs::write(home.join(name), "short")?;
        }
        for name in ["4.pdf", "5.pdf", "6.pdf"] {
            fs::copy("/usr/share/cups/data/form_english.pdf", home.join(name))?;
        }
        Ok(())
    })?;
    let whole = case.run(1, &case.ids(), true, Duration::from_mins(2))?;
    for (who, first) in [("extractor inside", "1 long.txt"), ("baloo_file_extractor", ".pdf")] {
        let is_dead = std::sync::atomic::AtomicBool::new(false);
        let done = case.run_beside(&[], &case.ids(), |id| {
            let find = |id: &u32| fs::read(format!("/proc/{id}/cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).replace('\0', " ").contains(who));
            let Some(victim) = family(id).into_iter().skip(1).find(find) else { return };
            // It has to be in the middle of its work: ours when it has used the processor for a while, KDE's when it has begun.
            let is_busy = if first == ".pdf" { fs::read_to_string(format!("/proc/{victim}/maps")).is_ok_and(|m| m.contains("poppler")) } else { time_of(victim) > 12 };
            if is_busy && !is_dead.swap(true, std::sync::atomic::Ordering::Relaxed) {
                // SAFETY: One signal to a process that this test has started
                unsafe { libc::kill(victim.cast_signed(), libc::SIGKILL) };
            }
        })?;
        ensure!(is_dead.into_inner(), "nobody has died");
        let failed: Vec<_> = done.said.iter().filter(|(_, said)| said.ends_with('f')).map(|(path, _)| path).collect();
        println!("Without {who}: {failed:?} failed. {}", done.log.lines().filter(|l| !l.starts_with("kf.") && !l.starts_with("Udev")).collect::<Vec<_>>().join(" "));
        ensure!(done.code == Some(0) && failed.len() <= 1 && failed.iter().all(|f| f.ends_with(first)) && done.said.len() == whole.said.len(), "{:?} {}", done.said, done.log);
        ensure!(first == ".pdf" || failed.len() == 1, "the long one was read all the same");
        for (id, path) in case.files.iter().filter(|f| !failed.contains(&&f.1)) {
            let key = |table| (table, id.to_ne_bytes().to_vec());
            ensure!(["docterms", "documentdatadb", "indexingleveldb"].iter().all(|t| done.index.get(&key(*t)) == whole.index.get(&key(*t))), "{path} is different");
        }
        for (id, _) in case.files.iter().filter(|f| failed.contains(&&f.1)) {
            ensure!(done.index.contains_key(&("failediddb", id.to_ne_bytes().to_vec())) && !done.index.contains_key(&("indexingleveldb", id.to_ne_bytes().to_vec())), "it would come again");
        }
    }
    Ok(())
}

/// For a test that installs something: it gets a `/usr` of its own. The other tests run at the same time, and with other
/// programs in the system, KDE's reader and ours would do something else in the middle of their work.
fn with_own_system(name: &str, work: impl FnOnce() -> Result<()> + Send) -> Result<()> {
    let place = place(name)?;
    let new = ["new", "work"].map(|part| place.join(part));
    new.iter().try_for_each(fs::create_dir)?;
    let text = |text: &str| CString::new(text);
    let (usr, overlay, how) = (text("/usr")?, text("overlay")?, text(&format!("userxattr,lowerdir=/usr,upperdir={},workdir={}", new[0].display(), new[1].display()))?);
    let done = |answer: i32, what: &str| if answer == 0 { Ok(()) } else { Err(anyhow!("{what}: {}", std::io::Error::last_os_error())) };
    // SAFETY: Texts that end with a zero. Only this new thread, and what it starts, sees other files from now on.
    let change = move || unsafe {
        done(libc::unshare(libc::CLONE_NEWNS), "no view of our own")?;
        done(libc::mount(null(), c"/".as_ptr(), null(), libc::MS_REC | libc::MS_PRIVATE, null()), "others would see it")?;
        done(libc::mount(overlay.as_ptr(), usr.as_ptr(), overlay.as_ptr(), 0, how.as_ptr().cast()), "no /usr of our own")
    };
    thread::scope(|scope| scope.spawn(|| change().and_then(|()| work())).join()).map_err(|_| anyhow!("{name} has crashed"))?
}

/// Documents of old versions of Office. KDE's program starts another one for them, which isn't in our image, so this makes
/// one. It says what is in the file, and when it's locked in, it also tries to get out.
#[test]
#[ignore = "needs KDE's program"]
fn old_office() -> Result<()> { with_own_system("office-tool", old_office_inside) }

fn old_office_inside() -> Result<()> {
    const SOURCE: &str = r"
#include <arpa/inet.h>
#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <string>
#include <sys/socket.h>
#include <unistd.h>
int main(int count, char **words) {
    const std::string path = words[count - 1];
    const char *place = getenv(`BALOO_DB_PATH`);
    if (place && strstr(place, `saphirre-extractor-`)) {
        if (socket(AF_INET, SOCK_STREAM, 0) >= 0 || socket(AF_UNIX, SOCK_STREAM, 0) >= 0) puts(`network`);
        if (open(path.c_str(), O_WRONLY) >= 0 || open((path.substr(0, path.rfind('/')) + `/other`).c_str(), O_RDONLY) >= 0) puts(`files`);
        if (fork() == 0) { execl(`/usr/bin/env`, `env`, `echo`, `programs`, nullptr); _exit(0); }
        sleep(1);
    }
    FILE *file = fopen(path.c_str(), `rb`);
    if (!file) return 1;
    for (int c; (c = fgetc(file)) != EOF;) if (isalnum(c) || c == '\n' || c == ' ') putchar(c);
}
";
    let folder = Path::new("/run/place-office-tool");
    fs::write(folder.join("tool.cpp"), SOURCE.replace('`', "\""))?;
    ensure!(Command::new("g++").args(["-O1", "-o", "/usr/bin/catdoc"]).arg(folder.join("tool.cpp")).status()?.success(), "g++");
    for name in ["xls2csv", "catppt"] {
        fs::copy("/usr/bin/catdoc", Path::new("/usr/bin").join(name))?;
    }
    let case = Case::new("office", "", |home| {
        for (name, text) in [("a.doc", "a letter\nof two lines"), ("b.xls", "1 2 3 table"), ("c.ppt", "slides"), ("d.doc", "")] {
            fs::write(home.join(name), [&b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1\0\0\0\0"[..], text.as_bytes()].concat())?;
        }
        fs::write(home.join("other"), "nobody has asked for this one")?;
        fs::copy("/usr/share/cups/data/form_english.pdf", home.join("form.pdf")).map(drop)?;
        Ok(())
    })?;
    let [_, ours] = case.compare(&case.ids(), true)?;
    let has = |word: &str| ours.index.contains_key(&("positiondb", word.as_bytes().to_vec()));
    ensure!(["letter", "table", "slides", "printer"].iter().all(|w| has(w)), "nobody has read them: {}", ours.log);
    println!("{:?}", ours.said);
    Ok(())
}

/// Somebody has installed one more reader for KDE. Nobody knows which kinds it wants, so KDE's program gets everything.
#[test]
#[ignore = "needs KDE's program"]
fn more_readers() -> Result<()> { with_own_system("more-tool", more_readers_inside) }

fn more_readers_inside() -> Result<()> {
    const MAIN: &str = r#"#!/usr/bin/python3
import json, os, socket, sys
path = json.load(sys.stdin)["path"]
# In the cell it may start programs, and nothing else. If it can do more, there are other words in our index than in KDE's.
out = ""
def attempt(what, do):
    global out
    try: do(); out += " " + what
    except OSError: pass
if "saphirre-extractor-" in os.environ.get("BALOO_DB_PATH", ""):
    attempt("network", lambda: socket.socket(socket.AF_INET))
    attempt("bus", lambda: socket.socket(socket.AF_UNIX))
    attempt("secret", lambda: open("/run/place-more/secret"))
    attempt("writing", lambda: open(path, "r+b"))
    attempt("creating", lambda: open("/run/place-more/home/new", "w"))
    attempt("signals", lambda: os.kill(os.getppid(), 0))
print(json.dumps({"status": "OK", "properties": {"typeInfo": "Archive", "text": "somebody else has read " + open(path, "rb").read().decode("latin1") + out, "title": "A title"}}))
"#;
    let folder = Path::new("/usr/lib/libexec/kf6/kfilemetadata/externalextractors/mine");
    fs::create_dir_all(folder)?;
    fs::write(folder.join("manifest.json"), r#"{"name": "mine", "main": "main", "mimetypes": ["application/x-cpio"]}"#)?;
    fs::write(folder.join("main"), MAIN)?;
    fs::set_permissions(folder.join("main"), std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    let case = Case::new("more", super::contents::EVERYTHING, |home| {
        fs::write(home.join("a.txt"), "Some words of a text")?;
        fs::write(home.join("b.cpio"), "070701 cargo")?;
        fs::write(home.with_file_name("secret"), "This is no file of the round.")?;
        fs::copy("/usr/share/cups/data/form_english.pdf", home.join("form.pdf")).map(drop)?;
        Ok(())
    })?;
    let [kde, ours] = case.compare(&case.ids(), true)?;
    ensure!(["words", "cargo", "somebody", "printer"].iter().all(|w| kde.index.contains_key(&("positiondb", w.as_bytes().to_vec()))), "nobody has read them: {} {}", kde.log, ours.log);
    println!("{:?}", ours.said);
    Ok(())
}
