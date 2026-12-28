// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where numbers come from: files of the kernel, and programs that write lines.
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};

/// A file of the kernel's that stays open. Every read makes it anew.
pub struct Watched {
    file: Option<File>,
    text: Vec<u8>,
}

impl Watched {
    pub fn new(path: impl AsRef<Path>) -> Self { Self { file: File::open(path).ok(), text: vec![0; 1024] } }

    /// Empty if it can't be read.
    pub fn read(&mut self) -> &str {
        let mut len = 0;
        if let Some(file) = &self.file {
            while let Ok(more @ 1..) = file.read_at(&mut self.text[len..], len as u64) {
                len += more;
                if len == self.text.len() {
                    self.text.resize(2 * len, 0);
                }
            }
        }
        str::from_utf8(&self.text[..len]).unwrap_or_default()
    }

    pub fn number(&mut self) -> Option<i64> { self.read().trim().parse().ok() }
}

/// A short file, once.
pub fn line(path: impl AsRef<Path>) -> Option<String> { Some(fs::read_to_string(path).ok()?.trim().to_owned()) }

/// A program that writes faster than we read would hold us up for good, and one that never ends its line would fill the memory.
const MOST: usize = 1 << 20;

/// A program that writes lines until it's dropped.
pub struct Helper {
    child: Child,
    out: ChildStdout,
    rest: Vec<u8>,
}

impl Helper {
    pub fn start(program: &Path, arguments: &[&str]) -> Option<Self> {
        let mut child = Command::new(program).args(arguments).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().inspect_err(|e| eprintln!("{}: {e}", program.display())).ok()?;
        let out = child.stdout.take()?;
        fcntl_setfl(&out, fcntl_getfl(&out).ok()? | OFlags::NONBLOCK).ok()?;
        Some(Self { child, out, rest: Vec::new() })
    }

    /// Whatever is left to read is there already.
    pub fn ended(&mut self) -> bool { !matches!(self.child.try_wait(), Ok(None)) }

    /// What it has written since the last time, without waiting.
    pub fn lines(&mut self) -> Vec<String> {
        let mut part = [0; 4096];
        while self.rest.len() < MOST && let Ok(len @ 1..) = self.out.read(&mut part) {
            self.rest.extend(&part[..len]);
        }
        let end = self.rest.iter().rposition(|&b| b == b'\n').map_or(0, |at| at + 1);
        if end == 0 && self.rest.len() >= MOST {
            self.rest.clear();
        }
        String::from_utf8_lossy(&self.rest.drain(..end).collect::<Vec<_>>()).lines().map(Into::into).collect()
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_file_that_grows() {
        let path = std::env::temp_dir().join(format!("saphirre-watched-{}", std::process::id()));
        fs::write(&path, "5\n").unwrap();
        let mut w = Watched::new(&path);
        assert_eq!(w.number(), Some(5));
        fs::write(&path, "x".repeat(5000)).unwrap();
        assert_eq!((w.read().len(), w.number()), (5000, None));
        fs::remove_file(&path).unwrap();
        assert_eq!(Watched::new(&path).read(), "");
    }

    #[test]
    fn programs_without_an_end() {
        for (program, argument) in [("yes", "nonsense"), ("cat", "/dev/zero"), ("true", ""), ("sleep", "60")] {
            let mut h = Helper::start(&Path::new("/usr/bin").join(program), &[argument]).unwrap();
            let start = Instant::now();
            for _ in 0..8 {
                assert!(h.lines().iter().all(|l| program == "yes" && "nonsense".ends_with(&**l)), "{program}");
                assert!(h.rest.len() < MOST + 4096, "{program}");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(start.elapsed() < Duration::from_secs(5), "{program}");
        }
    }

    #[test]
    fn lines_of_a_program() {
        let mut h = Helper::start(Path::new("/bin/sh"), &["-c", "echo one; printf 'two\nthr'; sleep 0.1; echo ee; exec sleep 100"]).unwrap();
        let (mut all, start) = (Vec::new(), Instant::now());
        while all.len() < 3 && start.elapsed() < Duration::from_secs(5) {
            all.extend(h.lines());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(all, ["one", "two", "three"]);
        drop(h);
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(Helper::start(Path::new("/nothing"), &[]).is_none());
    }
}
