// SPDX-FileCopyrightText: 2013-2014 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2025 Stefan Brüns <stefan.bruens@rwth-aachen.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The program that looks into files: we once more, see `extractor`. Files from anywhere can make it crash or never end, so
//! it runs by itself. It writes what it finds into the index, and tells us how far it is, all in the way of KDE's
//! baloo_file_extractor.
use crate::index::Id;
use anyhow::{Context, Result, bail};
use async_io::{Async, Timer};
use futures_lite::future;
use rustix::io::Errno;
use std::fs;
use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Duration;

const PROGRAM: &str = "/proc/self/exe";
/// So often we look whether it still gets anywhere.
const LOOK: Duration = Duration::from_secs(20);
/// Whoever works so long on one file won't ever be done. In ticks of the processor's clock, which are hundredths of a second.
const LIMIT: u64 = 5 * 60 * 100;

/// One about a file, with KDE's numbers for how it went
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Started(String),
    Finished { path: String, is_new: bool, result: i32 },
}

/// How a round has ended
#[derive(Debug, PartialEq)]
pub enum End {
    Done,
    /// It's gone, and nothing of this round is in the index. With the file that it was just reading.
    Crashed(Option<String>),
    /// That isn't the fault of a file: there is no index, it's always busy, or nobody can read anything.
    Unable(i32),
}

pub struct Reader {
    child: Child,
    /// It ends when nobody can tell it anything any more.
    orders: Option<ChildStdin>,
    news: Async<ChildStdout>,
    bytes: Vec<u8>,
    is_fast: bool,
}

/// Takes one message from the beginning, if all of it is there. The outer `None` means that something is missing.
pub fn message(bytes: &mut Vec<u8>) -> Option<(u8, String)> {
    let what = *bytes.first()?;
    if what == b'B' {
        bytes.remove(0);
        return Some((what, String::new()));
    }
    let size = u32::from_be_bytes(bytes.get(1..5)?.try_into().ok()?);
    // Qt tells a text that doesn't exist from an empty one.
    let size = if size == u32::MAX { 0 } else { size as usize };
    let text = bytes.get(5..5 + size)?;
    let text = String::from_utf16_lossy(&text.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>());
    bytes.drain(..5 + size);
    Some((what, text))
}

fn event(what: u8, path: String) -> Result<Event> {
    let (is_new, result) = match what {
        b'S' => return Ok(Event::Started(path)),
        b'F' => (true, 0),
        b'U' => (false, 0),
        b's' => (false, 0x100),
        b'm' => (false, 0x110),
        b'M' => (false, 0x115),
        b'l' => (false, 0x120),
        b'i' => (false, 0x400),
        b'f' => (false, 0x410),
        _ => bail!("the reader says {:?}", char::from(what)),
    };
    Ok(Event::Finished { path, is_new, result })
}

impl Reader {
    /// It reads the settings itself, those of the user or others in `settings`.
    pub fn start(is_fast: bool, settings: Option<&Path>) -> Result<Self> {
        let mut command = Command::new(PROGRAM);
        command.arg("extractor");
        if let Some(folder) = settings {
            command.env("XDG_CONFIG_HOME", folder);
        }
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().context("no reader")?;
        let orders = child.stdin.take();
        let news = Async::new(child.stdout.take().context("no output")?)?;
        let mut reader = Self { child, orders, news, bytes: Vec::new(), is_fast };
        reader.order(if is_fast { b"F" } else { b"S" });
        Ok(reader)
    }

    /// If it's gone, we hear of that when we read.
    fn order(&mut self, bytes: &[u8]) { _ = self.orders.as_mut().map(|o| o.write_all(bytes)); }

    /// Without somebody at the computer, it doesn't have to pause.
    pub fn set_fast(&mut self, is_fast: bool) {
        if self.is_fast != is_fast {
            self.is_fast = is_fast;
            self.order(if is_fast { b"F" } else { b"S" });
        }
    }

    /// How long it has used the processor
    fn time(&self) -> Option<u64> {
        let text = fs::read_to_string(format!("/proc/{}/stat", self.child.id())).ok()?;
        // The name comes second, and can have anything in it.
        let mut numbers = text.rsplit_once(')')?.1.split_ascii_whitespace().skip(11).map(|n| n.parse::<u64>().ok());
        Some(numbers.next()?? + numbers.next()??)
    }

    /// Reads these files. `each` hears about every one of them.
    pub async fn read(&mut self, files: &[Id], mut each: impl FnMut(Event)) -> Result<End> {
        let mut order = vec![b'B'];
        order.extend(u32::try_from(files.len())?.to_be_bytes());
        files.iter().for_each(|id| order.extend(id.to_be_bytes()));
        self.order(&order);
        let mut now = None;
        let mut buffer = [0; 4096];
        let mut start = self.time();
        loop {
            while let Some((what, path)) = message(&mut self.bytes) {
                if what == b'B' {
                    return Ok(End::Done);
                }
                let event = event(what, path)?;
                now = if let Event::Started(path) = &event { Some(path.clone()) } else { None };
                each(event);
                start = self.time();
            }
            let news = async { Some(self.news.read_with(|n| rustix::io::read(n, &mut buffer).map_err(Into::into)).await) };
            let late = async {
                Timer::after(LOOK).await;
                None
            };
            match future::or(news, late).await {
                Some(Ok(0)) => break,
                Some(Ok(size)) => self.bytes.extend_from_slice(&buffer[..size]),
                Some(Err(e)) if e.raw_os_error() == Some(Errno::INTR.raw_os_error()) => {}
                Some(Err(e)) => return Err(e.into()),
                None if self.time().zip(start).is_some_and(|(now, start)| now - start > LIMIT) => {
                    eprintln!("Nobody gets through with reading {}.", now.as_deref().unwrap_or("this file"));
                    self.child.kill()?;
                }
                None => {}
            }
        }
        self.orders = None;
        let status = self.child.wait()?;
        Ok(match status.code() {
            Some(code @ (1 | 3 | 4)) => End::Unable(code),
            code => {
                eprintln!("The reader has ended with {}.", code.or(status.signal()).unwrap_or_default());
                End::Crashed(now)
            }
        })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // If it's in the middle of something, it ends by itself after that.
        self.orders = None;
        let pid = self.child.id();
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            blocking::unblock(move || rustix::process::Pid::from_raw(pid.cast_signed()).map(|pid| rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::empty()))).detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_in_pieces() {
        let mut all = vec![b'S', 0, 0, 0, 4, 0, b'/', 0, 0xe4, b'B', b'F', 0xff, 0xff, 0xff, 0xff, b'l', 0, 0, 0, 2, 0];
        assert_eq!(message(&mut all), Some((b'S', "/ä".into())));
        assert_eq!(message(&mut all), Some((b'B', String::new())));
        assert_eq!(message(&mut all), Some((b'F', String::new())));
        assert_eq!(message(&mut all), None);
        all.push(b'x');
        assert_eq!(message(&mut all), Some((b'l', "x".into())));
        assert_eq!((message(&mut all), all.len()), (None, 0));
    }
}
