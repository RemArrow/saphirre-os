// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a program that looks into other people's files can't do any more, whatever such a file makes of it. Linux has two
//! ways to give something up for good: Landlock is about files, and seccomp about what a program may ask the kernel for.
//! There are two kinds of cells. Our own reader keeps nothing but the files that somebody hands to it. KDE's program needs
//! its libraries, so it may read those, the files of this round, and write into one folder that is thrown away.
use rustix::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use rustix::fs::{Mode, OFlags, open};
use std::ffi::{CString, c_char, c_int, c_long};
use std::io;
use std::path::{Path, PathBuf};
use std::ptr::null;

/// Numbers of files that a program behind a wall can have at once
const FILES: u64 = 1024;
const PROCESSOR: u32 = 0xc000_003e;
/// Stands for the number of the new process in the rules, until somebody knows it.
const ME: u32 = 0x7ead_beef;

/// What the kernel let us do
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walls {
    pub files: bool,
    pub calls: bool,
}

impl From<&[u8]> for Walls {
    fn from(bytes: &[u8]) -> Self { Self { files: bytes.first() == Some(&1), calls: bytes.get(1) == Some(&1) } }
}

impl Walls {
    pub fn bytes(self) -> [u8; 2] { [self.files.into(), self.calls.into()] }

    /// For the log, if a part is missing
    pub fn complaint(self) -> Option<&'static str> {
        match (self.files, self.calls) {
            (true, true) => None,
            (false, true) => Some("This kernel has no Landlock. What reads files could open others as well."),
            (true, false) => Some("This kernel has no seccomp. What reads files could use the network."),
            (false, false) => Some("This kernel has neither Landlock nor seccomp. What reads files isn't locked in."),
        }
    }
}

fn check(result: c_long) -> io::Result<c_long> { if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) } }

// ---- Landlock

mod right {
    pub const RUN: u64 = 1;
    pub const WRITE: u64 = 1 << 1;
    pub const READ: u64 = 1 << 2;
    pub const LIST: u64 = 1 << 3;
    pub const TRUNCATE: u64 = 1 << 14;
    pub const DEVICE: u64 = 1 << 15;
    /// Those that a single file can have. The others are about what is in a folder.
    pub const OF_FILE: u64 = RUN | WRITE | READ | TRUNCATE | DEVICE;
}

#[repr(C)]
struct Handled {
    files: u64,
    network: u64,
    scopes: u64,
}

#[repr(C, packed)]
struct Beneath {
    rights: u64,
    place: RawFd,
}

/// All that this kernel's Landlock can forbid. Each version knows more.
fn handled() -> Option<(Handled, usize)> {
    // SAFETY: It only asks for the version.
    let version = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, null::<Handled>(), 0usize, 1u32) };
    if version < 1 {
        return None;
    }
    let files = match version {
        1 => 13,
        2 => 14,
        3 | 4 => 15,
        _ => 16,
    };
    // Servers and connections with TCP, and then sockets without a name and signals to programs outside
    let size = if version < 4 { 8 } else if version < 6 { 16 } else { 24 };
    Some((Handled { files: (1 << files) - 1, network: 3, scopes: 3 }, size))
}

/// Everything is forbidden but what is in one of these lists.
struct Places<'a> {
    read: &'a [PathBuf],
    write: &'a [PathBuf],
    run: &'a [PathBuf],
}

fn rules(places: &Places) -> io::Result<Option<OwnedFd>> {
    let Some((handled, size)) = handled() else { return Ok(None) };
    // SAFETY: It reads `size` bytes of this, and gives back a new file.
    let rules = unsafe { OwnedFd::from_raw_fd(check(libc::syscall(libc::SYS_landlock_create_ruleset, &raw const handled, size, 0u32))? as RawFd) };
    let all = [(places.read, right::READ | right::LIST), (places.write, !(right::RUN | right::DEVICE)), (places.run, right::RUN | right::READ)];
    for (paths, rights) in all {
        for path in paths {
            // What isn't there needs no right.
            let Ok(place) = open(path, OFlags::PATH | OFlags::CLOEXEC, Mode::empty()) else { continue };
            let rights = rights & handled.files & if path.is_dir() { u64::MAX } else { right::OF_FILE };
            let rule = Beneath { rights, place: place.as_raw_fd() };
            // SAFETY: It reads one rule of this kind.
            check(unsafe { libc::syscall(libc::SYS_landlock_add_rule, rules.as_raw_fd(), 1u32, &raw const rule, 0u32) })?;
        }
    }
    Ok(Some(rules))
}

// ---- seccomp

#[repr(C)]
#[derive(Clone, Copy)]
struct Step {
    code: u16,
    yes: u8,
    no: u8,
    value: u32,
}

#[repr(C)]
struct Steps {
    count: u16,
    first: *const Step,
}

const LOAD: u16 = 0x20;
const AND: u16 = 0x54;
const IS: u16 = 0x15;
const FROM: u16 = 0x35;
const END: u16 = 0x06;
const ALLOW: u32 = 0x7fff_0000;
const fn refuse(error: c_int) -> u32 { 0x0005_0000 | error as u32 }
const NO: u32 = refuse(libc::EPERM);
/// The C library doesn't have names for these yet. What comes after them, nobody knows.
const SETXATTRAT: c_long = 463;
const REMOVEXATTRAT: c_long = 466;
const FILE_SETATTR: c_long = 469;
const UNKNOWN: u32 = 470;
static REFUSE: u32 = refuse(0);

#[derive(Clone, Copy)]
enum When {
    Always(u32),
    /// Only if these bits of this argument have this value
    If(u32, u32, u32),
}
use When::{Always, If};

const fn step(code: u16, value: u32) -> Step { Step { code, yes: 0, no: 0, value } }

fn filter(calls: &[(c_long, When)], others: u32) -> Vec<Step> {
    // Where the kernel says for which processor this is, and then which call
    let mut all = vec![step(LOAD, 4), Step { yes: 1, ..step(IS, PROCESSOR) }, step(END, NO), step(LOAD, 0)];
    // Newer calls, and the same ones with other numbers, for programs with short addresses
    all.extend([Step { no: 1, ..step(FROM, UNKNOWN) }, step(END, refuse(libc::ENOSYS))]);
    for (call, when) in calls {
        match *when {
            Always(what) => all.extend([Step { no: 1, ..step(IS, *call as u32) }, step(END, what)]),
            If(argument, bits, value) => {
                all.extend([Step { no: 5, ..step(IS, *call as u32) }, step(LOAD, 16 + 8 * argument), step(AND, bits)]);
                all.extend([Step { no: 1, ..step(IS, value) }, step(END, ALLOW), step(END, NO)]);
            }
        }
    }
    all.push(step(END, others));
    all
}

/// Everything that our reader needs. It gets its files already open, so there is nothing about names in here.
fn ours() -> Vec<Step> {
    use libc::*;
    let mut calls: Vec<(c_long, When)> = [
        SYS_read, SYS_write, SYS_close, SYS_fstat, SYS_lseek, SYS_pread64, SYS_recvmsg, SYS_munmap, SYS_mremap, SYS_madvise, SYS_brk, SYS_futex, SYS_exit, SYS_exit_group,
        SYS_rt_sigreturn, SYS_rt_sigaction, SYS_rt_sigprocmask, SYS_sigaltstack, SYS_clock_gettime, SYS_getrandom, SYS_poll, SYS_restart_syscall, SYS_gettid, SYS_getpid,
    ].map(|call| (call, Always(ALLOW))).into();
    // Memory, but none that could be run
    calls.extend([(SYS_mmap, If(2, PROT_EXEC as u32, 0)), (SYS_mprotect, If(2, PROT_EXEC as u32, 0))]);
    filter(&calls, NO)
}

/// What KDE's program mustn't do. It has many libraries, and nobody knows all calls that they need. `last` is the number of
/// the open file that it starts from, and `me` its own number.
fn theirs(last: u32, me: u32, programs: bool) -> Vec<Step> {
    use libc::*;
    let mut calls: Vec<(c_long, When)> = [
        // The network, and other programs that listen. Without a socket, the other calls for them have nothing to work with.
        SYS_socket, SYS_socketpair, SYS_io_uring_setup, SYS_io_uring_enter, SYS_io_uring_register,
        // Other programs
        SYS_kill, SYS_tkill, SYS_rt_sigqueueinfo, SYS_rt_tgsigqueueinfo, SYS_pidfd_send_signal, SYS_pidfd_open, SYS_pidfd_getfd, SYS_ptrace, SYS_process_vm_readv,
        SYS_process_vm_writev, SYS_process_madvise, SYS_kcmp, SYS_shmget, SYS_shmat, SYS_shmctl, SYS_msgget, SYS_msgsnd, SYS_msgctl, SYS_semget, SYS_semop, SYS_semtimedop,
        SYS_semctl, SYS_mq_open, SYS_mq_unlink,
        // Landlock doesn't know these: rights, owners, times and notes of files
        SYS_chmod, SYS_fchmod, SYS_fchmodat, SYS_fchmodat2, SYS_chown, SYS_fchown, SYS_lchown, SYS_fchownat, SYS_setxattr, SYS_lsetxattr, SYS_fsetxattr, SETXATTRAT,
        SYS_removexattr, SYS_lremovexattr, SYS_fremovexattr, REMOVEXATTRAT, SYS_utime, SYS_utimes, SYS_utimensat, SYS_futimesat, FILE_SETATTR,
        // Files that nobody sees, and ways around names
        SYS_memfd_create, SYS_memfd_secret, SYS_open_by_handle_at, SYS_name_to_handle_at,
        // The system
        SYS_mount, SYS_umount2, SYS_pivot_root, SYS_chroot, SYS_unshare, SYS_setns, SYS_open_tree, SYS_move_mount, SYS_fsopen, SYS_fsconfig, SYS_fsmount, SYS_fspick,
        SYS_mount_setattr, SYS_bpf, SYS_perf_event_open, SYS_userfaultfd, SYS_add_key, SYS_request_key, SYS_keyctl, SYS_init_module, SYS_finit_module, SYS_delete_module,
        SYS_kexec_load, SYS_kexec_file_load, SYS_reboot, SYS_swapon, SYS_swapoff, SYS_acct, SYS_quotactl, SYS_syslog, SYS_iopl, SYS_ioperm, SYS_personality,
    ].map(|call| (call, Always(NO))).into();
    // It may stop itself, and change its own limits, not those of others.
    calls.extend([(SYS_tgkill, If(0, u32::MAX, me)), (SYS_prlimit64, If(0, u32::MAX, 0))]);
    if !programs {
        // Threads are fine, processes aren't. The C library uses the older call when there is no newer one.
        calls.extend([(SYS_fork, Always(NO)), (SYS_vfork, Always(NO)), (SYS_clone, If(0, CLONE_THREAD as u32, CLONE_THREAD as u32)), (SYS_clone3, Always(refuse(ENOSYS)))]);
        // It has to start itself once. After that, no open file can get this number any more.
        calls.extend([(SYS_execve, Always(NO)), (SYS_execveat, If(0, u32::MAX, last))]);
    }
    filter(&calls, ALLOW)
}

// ---- Both

/// For a child of ours: it ends with us, and has nothing that's open here.
pub fn belong() -> io::Result<()> {
    // SAFETY: Plain numbers
    unsafe {
        check(libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0).into())?;
        check(libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC)).map(drop)
    }
}

/// Gives up what is in neither of them. Only asks the kernel, so it can run between two programs.
fn enter(rules: Option<RawFd>, filter: &[Step]) -> io::Result<Walls> {
    let steps = Steps { count: filter.len() as u16, first: filter.as_ptr() };
    // SAFETY: Plain numbers, and `steps` is there during the call.
    unsafe {
        check(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0).into())?;
        let files = match rules {
            Some(rules) => check(libc::syscall(libc::SYS_landlock_restrict_self, rules, 0u32)).map(|_| true)?,
            None => false,
        };
        let calls = libc::syscall(libc::SYS_seccomp, libc::SECCOMP_SET_MODE_FILTER, 0u32, &raw const steps) == 0;
        Ok(Walls { files, calls })
    }
}

fn limit(what: libc::__rlimit_resource_t, most: u64) -> io::Result<()> {
    let limit = libc::rlimit { rlim_cur: most, rlim_max: most };
    // SAFETY: It only reads this.
    check(unsafe { libc::setrlimit(what, &raw const limit) }.into()).map(drop)
}

/// For ourselves. After this, only what is open already can be used, and files that somebody hands to us.
pub fn close_in(memory: u64) -> io::Result<Walls> {
    let rules = rules(&Places { read: &[], write: &[], run: &[] })?;
    limit(libc::RLIMIT_CORE, 0)?;
    limit(libc::RLIMIT_FSIZE, 0)?;
    limit(libc::RLIMIT_AS, memory)?;
    enter(rules.as_ref().map(AsRawFd::as_raw_fd), &ours())
}

/// A program of somebody else, and what it may have
pub struct Cell {
    pub program: PathBuf,
    pub read: Vec<PathBuf>,
    pub write: Vec<PathBuf>,
    /// Programs that it needs itself. Without any, it can't start one.
    pub helpers: Vec<PathBuf>,
    pub variables: Vec<(String, String)>,
    pub memory: u64,
    /// The largest file that it may write
    pub room: u64,
}

/// What a program is started by
fn interpreter() -> PathBuf { Path::new("/lib64/ld-linux-x86-64.so.2").canonicalize().unwrap_or_default() }

impl Cell {
    /// For `pre_exec`: starts the program in its cell, in place of what `Command` would do. Everything that needs memory
    /// happens here, before there are two of us.
    pub fn door(self) -> io::Result<(Walls, impl FnMut() -> io::Result<()> + Send + Sync + 'static)> {
        let run = [vec![self.program.clone(), interpreter()], self.helpers.clone()].concat();
        let rules = rules(&Places { read: &self.read, write: &self.write, run: &run })?;
        let itself = open(&self.program, OFlags::PATH | OFlags::CLOEXEC, Mode::empty())?;
        let mut now = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: It only fills this in.
        check(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut now) }.into())?;
        let last = now.rlim_cur.min(FILES) - 1;
        let name = CString::new(self.program.as_os_str().as_encoded_bytes())?;
        let kept = std::env::vars_os().filter(|(name, _)| !self.variables.iter().any(|(new, _)| **new == *name));
        let new = self.variables.iter().map(|(name, value)| (name.into(), value.into()));
        let variables = kept.chain(new).map(|(name, value)| CString::new([name.as_encoded_bytes(), b"=", value.as_encoded_bytes()].concat())).collect::<Result<Vec<_>, _>>()?;
        // SAFETY: It only reads the number.
        let has_seccomp = unsafe { libc::syscall(libc::SYS_seccomp, libc::SECCOMP_GET_ACTION_AVAIL, 0u32, &raw const REFUSE) } == 0;
        let walls = Walls { files: rules.is_some(), calls: has_seccomp };
        let mut filter = theirs(last as u32, ME, !self.helpers.is_empty());
        let place = filter.iter().position(|s| s.value == ME);
        let mut addresses: Vec<*const c_char> = variables.iter().map(|v| v.as_ptr()).collect();
        addresses.push(null());
        let words = [name.as_ptr(), null()];
        let pointers = Pointers { addresses, words, _texts: (name, variables) };
        let (memory, room) = (self.memory, self.room);
        Ok((walls, move || {
            let Pointers { addresses, words, .. } = &pointers;
            belong()?;
            // SAFETY: Only calls to the kernel, with what was prepared above.
            unsafe {
                check(libc::dup3(itself.as_raw_fd(), last as c_int, libc::O_CLOEXEC).into())?;
                if let Some(step) = place.and_then(|at| filter.get_mut(at)) {
                    step.value = libc::getpid() as u32;
                }
                limit(libc::RLIMIT_CORE, 0)?;
                limit(libc::RLIMIT_DATA, memory)?;
                limit(libc::RLIMIT_FSIZE, room)?;
                limit(libc::RLIMIT_NOFILE, last)?;
                enter(rules.as_ref().map(AsRawFd::as_raw_fd), &filter)?;
                libc::syscall(libc::SYS_execveat, last as c_int, c"".as_ptr(), words.as_ptr(), addresses.as_ptr(), libc::AT_EMPTY_PATH);
            }
            Err(io::Error::last_os_error())
        }))
    }
}

/// Texts for C, with the addresses of each
struct Pointers {
    addresses: Vec<*const c_char>,
    words: [*const c_char; 2],
    _texts: (CString, Vec<CString>),
}

// SAFETY: Nobody changes the texts, and they stay where they are as long as this exists.
unsafe impl Send for Pointers {}
// SAFETY: The same
unsafe impl Sync for Pointers {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::os::unix::net::UnixStream;
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    /// What the kernel would do with a call
    fn decide(steps: &[Step], processor: u32, call: u32, arguments: [u64; 6]) -> u32 {
        let (mut at, mut now) = (0, 0);
        loop {
            let Step { code, yes, no, value } = steps[at];
            at += 1;
            match code {
                LOAD => now = match value { 0 => call, 4 => processor, _ => arguments[(value as usize - 16) / 8] as u32 },
                AND => now &= value,
                IS => at += usize::from(if now == value { yes } else { no }),
                FROM => at += usize::from(if now >= value { yes } else { no }),
                END => return value,
                _ => panic!("nobody knows {code}"),
            }
        }
    }

    #[test]
    fn calls() {
        let (ours, theirs) = (ours(), theirs(1023, 77, false));
        let ask = |steps: &[Step], call: c_long, first: u64, third: u64| decide(steps, PROCESSOR, call as u32, [first, 0, third, 0, 0, 0]);
        let allowed: Vec<u32> = (0..600).filter(|call| decide(&ours, PROCESSOR, *call, [0; 6]) == ALLOW).collect();
        assert_eq!(allowed.len(), 26);
        for call in [libc::SYS_open, libc::SYS_openat, libc::SYS_openat2, libc::SYS_socket, libc::SYS_connect, libc::SYS_sendmsg, libc::SYS_sendto, libc::SYS_execve, libc::SYS_clone, libc::SYS_clone3, libc::SYS_fork, libc::SYS_dup2, libc::SYS_ioctl, libc::SYS_prctl] {
            assert_eq!(ask(&ours, call, 0, 0), NO, "{call}");
        }
        assert_eq!([ask(&ours, libc::SYS_mmap, 0, 3), ask(&ours, libc::SYS_mmap, 0, 5), ask(&ours, libc::SYS_mprotect, 0, 1), ask(&ours, libc::SYS_mprotect, 0, 1 << 32 | 4)], [ALLOW, NO, ALLOW, NO]);
        // KDE's may open what Landlock lets it, and have threads, but no processes.
        assert_eq!([ask(&theirs, libc::SYS_openat, 0, 0), ask(&theirs, libc::SYS_mmap, 0, 5), ask(&theirs, libc::SYS_clone, 0x3d_0f00, 0), ask(&theirs, libc::SYS_clone, 17, 0)], [ALLOW, ALLOW, ALLOW, NO]);
        assert_eq!([ask(&theirs, libc::SYS_execve, 0, 0), ask(&theirs, libc::SYS_execveat, 1023, 0), ask(&theirs, libc::SYS_execveat, 0, 0), ask(&theirs, libc::SYS_clone3, 0, 0)], [NO, ALLOW, NO, refuse(libc::ENOSYS)]);
        assert_eq!([ask(&theirs, libc::SYS_tgkill, 77, 0), ask(&theirs, libc::SYS_tgkill, 78, 0), ask(&theirs, libc::SYS_prlimit64, 0, 0), ask(&theirs, libc::SYS_prlimit64, 78, 0)], [ALLOW, NO, ALLOW, NO]);
        for steps in [&ours, &theirs] {
            // Programs for older processors, and other numbers for the same calls
            assert_eq!([decide(steps, 0x4000_0003, 0, [0; 6]), ask(steps, 0x4000_0000 | libc::SYS_socket, 0, 0), ask(steps, 470, 0, 0)], [NO, refuse(libc::ENOSYS), refuse(libc::ENOSYS)]);
        }
        // With the tools for old Office documents, processes are allowed, and still no network.
        let tools = super::theirs(1023, 77, true);
        assert_eq!([ask(&tools, libc::SYS_execve, 0, 0), ask(&tools, libc::SYS_clone, 17, 0), ask(&tools, libc::SYS_socket, 0, 0)], [ALLOW, ALLOW, NO]);
    }

    #[test]
    fn complaints() {
        for (files, calls, is) in [(true, true, None), (false, true, Some("no Landlock")), (true, false, Some("no seccomp")), (false, false, Some("neither"))] {
            let walls = Walls::from(&Walls { files, calls }.bytes()[..]);
            assert_eq!(walls, Walls { files, calls });
            assert!(is.map_or(walls.complaint().is_none(), |is| walls.complaint().is_some_and(|c| c.contains(is))));
        }
        assert_eq!(Walls::from(&[][..]), Walls { files: false, calls: false });
    }

    /// Only does something in a process of its own, which the next test starts.
    #[test]
    fn a_reader() -> io::Result<()> {
        let Some(folder) = std::env::var_os("LOCKED_IN") else { return Ok(()) };
        let mut open = File::open(Path::new(&folder).join("open"))?;
        let mut log = File::options().append(true).open(Path::new(&folder).join("open"))?;
        let walls = close_in(1 << 30)?;
        let refused = |what: io::Result<()>| what.is_err_and(|e| [libc::EPERM, libc::EACCES].contains(&e.raw_os_error().unwrap_or_default()));
        let all = [
            walls.files, walls.calls,
            refused(File::open("/etc/passwd").map(drop)), refused(File::create(Path::new(&folder).join("new")).map(drop)), refused(std::fs::remove_file(Path::new(&folder).join("open"))),
            refused(std::fs::read_dir("/").map(drop)), refused(UnixStream::pair().map(drop)), refused(TcpStream::connect("127.0.0.1:9").map(drop)), refused(Command::new("/usr/bin/true").spawn().map(drop)),
            // Files have no room to grow.
            log.write_all(b"more").is_err(),
        ];
        let mut text = String::new();
        open.read_to_string(&mut text)?;
        println!("{text}: {all:?}");
        Ok(())
    }

    #[test]
    fn locked_in() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        std::fs::write(folder.path().join("open"), "what was open")?;
        let mut command = Command::new(std::env::current_exe()?);
        // Writing more than a file may have ends a program, unless it doesn't care.
        // SAFETY: One call to the kernel
        unsafe { command.pre_exec(|| if libc::signal(libc::SIGXFSZ, libc::SIG_IGN) == libc::SIG_ERR { Err(io::Error::last_os_error()) } else { Ok(()) }) };
        let done = command.args(["--exact", "extractor::sandbox::tests::a_reader", "--nocapture", "--test-threads=1"]).env("LOCKED_IN", folder.path()).output()?;
        let text = String::from_utf8_lossy(&done.stdout);
        assert!(text.contains(&format!("what was open: {:?}", [true; 10])), "{text}{}", String::from_utf8_lossy(&done.stderr));
        assert_eq!(std::fs::read(folder.path().join("open"))?, b"what was open");
        Ok(())
    }
}
