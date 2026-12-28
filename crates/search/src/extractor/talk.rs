// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the two halves of the extractor say to each other. The one that looks into files may have been taken over by one
//! of them, so the other one believes nothing that it says: sizes, words and texts are looked at before anybody uses them.
use super::found::MOST_WORDS;
use crate::index::Words;
use anyhow::{Context, Result, bail, ensure};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::io::Errno;
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage, SendFlags, recvmsg, sendmsg};
use std::fs;
use std::io::{IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

/// No answer is longer: that many words, with their places.
const MOST: usize = 256 << 20;
/// What programs show about a file
pub const MOST_ABOUT: usize = 16 << 20;
/// Longer words don't fit into the index.
const LONGEST: usize = crate::store::LONGEST_KEY;

/// How long a process has used the processor, in ticks of its clock, which are hundredths of a second
pub fn time_of(process: u32) -> Option<u64> {
    let text = fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
    // The name comes second, and can have anything in it.
    let mut numbers = text.rsplit_once(')')?.1.split_ascii_whitespace().skip(11).map(|n| n.parse::<u64>().ok());
    Some(numbers.next()?? + numbers.next()??)
}

/// How long somebody may work on one file. We have the lowest priority, so on a busy computer everything takes much longer
/// than it uses the processor. Both have an end.
pub struct Patience {
    process: u32,
    used: u64,
    since: Instant,
    /// In ticks
    work: u64,
    wait: Duration,
}

impl Patience {
    pub fn new(process: u32, work: Duration, wait: Duration) -> Self { Self { process, used: time_of(process).unwrap_or(0), since: Instant::now(), work: work.as_secs() * 100, wait } }

    /// Looks how it goes. An error if it takes too long.
    pub fn check(&self) -> Result<()> {
        ensure!(self.since.elapsed() < self.wait, "no answer");
        ensure!(time_of(self.process).is_none_or(|now| now.saturating_sub(self.used) <= self.work), "it doesn't get through");
        Ok(())
    }

    /// Waits until there is something to read. An error if it takes too long.
    pub fn wait(&self, line: BorrowedFd<'_>) -> Result<()> {
        // It's looked at often in the beginning, for whoever is in a hurry with a short limit.
        let mut pause = Duration::from_millis(50);
        loop {
            let time = Timespec::try_from(pause.min(self.wait.saturating_sub(self.since.elapsed())))?;
            match poll(&mut [PollFd::from_borrowed_fd(line, PollFlags::IN)], Some(&time)) {
                Ok(0) | Err(Errno::INTR) => self.check()?,
                Ok(_) => return Ok(()),
                Err(e) => return Err(e.into()),
            }
            pause = (pause * 2).min(Duration::from_secs(5));
        }
    }
}

/// Only with `write`, because the reader may not ask for anything else.
fn write(line: &UnixStream, mut bytes: &[u8]) -> Result<()> {
    while !bytes.is_empty() {
        match rustix::io::write(line, bytes) {
            Ok(size) => bytes = &bytes[size..],
            Err(Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// One message: what it is about, how long it is, and the rest. A file goes with the first byte.
pub fn send(line: &UnixStream, what: u8, bytes: &[u8], file: Option<BorrowedFd<'_>>) -> Result<()> {
    let head = [&[what][..], &u32::try_from(bytes.len())?.to_le_bytes()].concat();
    if let Some(file) = file {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut with = SendAncillaryBuffer::new(&mut space);
        let files = [file];
        ensure!(with.push(SendAncillaryMessage::ScmRights(&files)), "no room for a file");
        let sent = loop {
            match sendmsg(line, &[IoSlice::new(&head)], &mut with, SendFlags::NOSIGNAL) {
                Err(Errno::INTR) => {}
                sent => break sent?,
            }
        };
        write(line, &head[sent..])?;
    } else {
        write(line, &head)?;
    }
    write(line, bytes)
}

/// Fills all of it. Nothing if the other side has ended before the first byte.
fn fill(line: &UnixStream, mut bytes: &mut [u8], patience: Option<&Patience>) -> Result<bool> {
    let mut is_first = true;
    while !bytes.is_empty() {
        if let Some(patience) = patience {
            patience.wait(line.as_fd())?;
        }
        match rustix::io::read(line, &mut *bytes) {
            Ok(0) if is_first => return Ok(false),
            Ok(0) => bail!("it ended in the middle"),
            Ok(size) => {
                bytes = &mut bytes[size..];
                is_first = false;
            }
            Err(Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(true)
}

/// What it is about, the rest of it, and a file
type Message = (u8, Vec<u8>, Option<OwnedFd>);

/// The next message, and the file that came with it. Nothing if the other side has ended.
pub fn receive(line: &UnixStream, patience: Option<&Patience>) -> Result<Option<Message>> {
    if let Some(patience) = patience {
        patience.wait(line.as_fd())?;
    }
    let mut what = [0];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut with = RecvAncillaryBuffer::new(&mut space);
    let got = loop {
        match recvmsg(line, &mut [IoSliceMut::new(&mut what)], &mut with, RecvFlags::CMSG_CLOEXEC) {
            Err(Errno::INTR) => {}
            // It ended without having read everything.
            Err(Errno::CONNRESET) => return Ok(None),
            got => break got?,
        }
    };
    if got.bytes == 0 {
        return Ok(None);
    }
    let file = with.drain().find_map(|m| if let RecvAncillaryMessage::ScmRights(mut files) = m { files.next() } else { None });
    let mut size = [0; 4];
    ensure!(fill(line, &mut size, patience)?, "no size");
    let size = u32::from_le_bytes(size) as usize;
    ensure!(size <= MOST, "{size} bytes are too much");
    let mut bytes = Vec::new();
    // Memory only for what has really come
    while bytes.len() < size {
        let start = bytes.len();
        bytes.resize(size.min(start + (1 << 20)), 0);
        ensure!(fill(line, &mut bytes[start..], patience)?, "it ended in the middle");
    }
    Ok(Some((what[0], bytes, file)))
}

/// The words of a file, and what programs show about it, as JSON
#[derive(Debug, Default, PartialEq)]
pub struct Content {
    pub words: Words,
    pub about: Vec<u8>,
}

fn take<'a>(bytes: &mut &'a [u8], size: usize) -> Result<&'a [u8]> {
    let (first, rest) = bytes.split_at_checked(size).context("too short")?;
    *bytes = rest;
    Ok(first)
}

fn number(bytes: &mut &[u8]) -> Result<usize> { Ok(u32::from_le_bytes(take(bytes, 4)?.try_into()?) as usize) }

impl Content {
    pub fn pack(&self, bytes: &mut Vec<u8>) {
        let number = |bytes: &mut Vec<u8>, n: usize| bytes.extend((n as u32).to_le_bytes());
        number(bytes, self.about.len());
        bytes.extend(&self.about);
        number(bytes, self.words.len());
        for (word, places) in &self.words {
            number(bytes, word.len());
            bytes.extend(word);
            number(bytes, places.len());
            places.iter().for_each(|place| bytes.extend(place.to_le_bytes()));
        }
    }

    /// Takes one from the beginning, and looks whether all of it is something that belongs into an index.
    pub fn unpack(bytes: &mut &[u8]) -> Result<Self> {
        let size = number(bytes)?;
        ensure!(size <= MOST_ABOUT, "{size} bytes about a file");
        let about = take(bytes, size)?.to_vec();
        let (mut words, mut all) = (Words::new(), 0);
        for _ in 0..number(bytes)? {
            let size = number(bytes)?;
            let word = take(bytes, size)?;
            // Smaller bytes stand between the words of a file there.
            ensure!((1..=LONGEST).contains(&word.len()) && word.iter().all(|b| *b > 1), "{:?} isn't a word", word.escape_ascii().to_string());
            let count = number(bytes)?;
            all += count.max(1);
            ensure!(all <= MOST_WORDS, "too many words");
            let places: Vec<u32> = take(bytes, count * 4)?.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
            ensure!(places.is_sorted_by(|a, b| a < b), "places without an order");
            ensure!(words.insert(word.to_vec(), places).is_none(), "a word comes twice");
        }
        Ok(Self { words, about })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn content(words: &[(&str, &[u32])], about: &str) -> Content { Content { words: words.iter().map(|(w, p)| (w.as_bytes().to_vec(), p.to_vec())).collect(), about: about.into() } }

    #[test]
    fn there_and_back() -> Result<()> {
        let all = [content(&[("X20-3", &[]), ("ä", &[1, 7, 9])], r#"{"20":3}"#), Content::default()];
        let mut bytes = Vec::new();
        all.iter().for_each(|c| c.pack(&mut bytes));
        let mut rest = &bytes[..];
        assert_eq!([Content::unpack(&mut rest)?, Content::unpack(&mut rest)?], all);
        assert!(rest.is_empty() && Content::unpack(&mut rest).is_err());
        // Whatever is missing, nobody reads beyond the end.
        for end in 0..bytes.len() - 8 {
            assert!(Content::unpack(&mut &bytes[..end]).is_err(), "{end}");
        }
        Ok(())
    }

    #[test]
    fn lies() {
        let is_wrong = |c: Content| {
            let mut bytes = Vec::new();
            c.pack(&mut bytes);
            Content::unpack(&mut &bytes[..]).is_err()
        };
        assert!(is_wrong(content(&[("a\0b", &[])], "")) && is_wrong(content(&[("", &[])], "")) && is_wrong(content(&[(&"a".repeat(512), &[])], "")));
        assert!(is_wrong(content(&[("a", &[3, 2])], "")) && is_wrong(content(&[("a", &[2, 2])], "")));
        // A number of places that needs more memory than there is
        assert!(Content::unpack(&mut &[&[0; 4][..], &[1, 0, 0, 0], &[1, 0, 0, 0], b"a", &[0xff; 4], &[0; 64]].concat()[..]).is_err());
        assert!(Content::unpack(&mut &[0xff; 64][..]).is_err());
    }

    #[test]
    fn files_go_along() -> Result<()> {
        let (here, there) = UnixStream::pair()?;
        let mut file = tempfile::tempfile()?;
        file.write_all(b"text")?;
        send(&here, b'L', b"name", Some(file.as_fd()))?;
        send(&here, b'R', &[7; 70], None)?;
        let (what, bytes, file) = receive(&there, None)?.context("nothing")?;
        assert_eq!((what, &bytes[..]), (b'L', &b"name"[..]));
        let mut text = [0; 9];
        assert_eq!(rustix::io::pread(file.context("no file")?, &mut text, 0)?, 4);
        assert!(matches!(receive(&there, None)?, Some((b'R', bytes, None)) if bytes == [7; 70]));
        drop(here);
        assert!(receive(&there, None)?.is_none());
        Ok(())
    }

    #[test]
    fn nobody_waits_for_ever() -> Result<()> {
        let (here, there) = UnixStream::pair()?;
        let patience = |wait| Patience::new(std::process::id(), Duration::from_secs(1000), Duration::from_millis(wait));
        assert!(receive(&there, Some(&patience(50))).is_err());
        // One that says a little now and then doesn't get more time for that.
        (&here).write_all(&[b'A', 200, 0, 0, 0, 1, 2])?;
        assert!(receive(&there, Some(&patience(50))).is_err());
        (&here).write_all(&[b'A', 255, 255, 255, 255])?;
        assert!(receive(&there, Some(&patience(1000))).is_err());
        Ok(())
    }
}
