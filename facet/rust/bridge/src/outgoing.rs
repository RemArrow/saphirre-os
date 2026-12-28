// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Data of a Wayland program on its way to an X window. It comes out of a pipe in chunks. If everything fits into one chunk,
//! the window gets it at once. Otherwise it is told that parts follow (INCR), and gets the next one each time it has taken
//! the last one, which it says by deleting the property. An empty part is the end.

use crate::steps::Steps;
use std::collections::VecDeque;

/// The size of a chunk in bytes. An X server takes at least 64 KB at once, with the request around the data.
pub const CHUNK: usize = 63 * 1024;

/// So many chunks may wait, about 16 MB. A window that takes nothing would otherwise fill the memory.
pub const MOST: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Step {
    /// Send the oldest chunk.
    #[default]
    Send,
    /// Say that the data comes in parts.
    Announce,
    /// Say that the property is there.
    Notify,
    /// Don't read until the window has taken something.
    Pause,
    /// Read again.
    Resume,
    /// Stop reading, there is no more.
    StopReading,
    /// Send an empty part.
    SendEnd,
    /// The transfer is over.
    End,
}

#[derive(Debug)]
struct Chunk {
    bytes: Box<[u8]>,
    filled: usize,
}

impl Default for Chunk {
    fn default() -> Self {
        Chunk { bytes: vec![0; CHUNK].into(), filled: 0 }
    }
}

#[derive(Debug, Default)]
pub struct Outgoing {
    /// Read, but not sent yet. All but the last one are full.
    chunks: VecDeque<Chunk>,
    /// The one that is being sent. Its space is used again.
    sent: Option<Chunk>,
    /// The window was told that the data comes in parts.
    parts: bool,
    /// The window has not taken the last part yet.
    untaken: bool,
    /// Nothing more comes out of the pipe.
    over: bool,
    paused: bool,
}

impl Outgoing {
    /// Where the next bytes from the pipe belong. There is always space.
    pub fn space(&mut self) -> &mut [u8] {
        if self.chunks.back().is_none_or(|last| last.filled == CHUNK) {
            let mut new = self.sent.take().unwrap_or_default();
            new.filled = 0;
            self.chunks.push_back(new);
        }
        self.chunks.back_mut().map_or(&mut [], |last| &mut last.bytes[last.filled..])
    }

    /// After reading into that space: `got` bytes, less than none if that failed.
    pub fn read(&mut self, got: isize) -> Steps<Step> {
        let (Ok(got), Some(last)) = (usize::try_from(got), self.chunks.back_mut()) else { return [Step::End].into() };
        last.filled = (last.filled + got).min(CHUNK);
        self.over = got == 0;
        if !self.over && last.filled != CHUNK {
            return Steps::default();
        } else if !self.parts {
            self.untaken = true;
            if self.over {
                return [Step::Send, Step::Notify, Step::End].into();
            }
            self.parts = true;
            return [Step::Announce, Step::Notify].into();
        }
        let mut steps = Steps::default();
        if !self.untaken {
            self.untaken = true;
            steps.push(Step::Send);
        }
        if self.over {
            steps.push(Step::StopReading);
        } else if self.chunks.len() > MOST {
            self.paused = true;
            steps.push(Step::Pause);
        }
        steps
    }

    /// The window took the last part.
    pub fn taken(&mut self) -> Steps<Step> {
        if !self.parts {
            return Steps::default();
        }
        self.untaken = !self.chunks.is_empty();
        if !self.untaken {
            return if self.over { [Step::SendEnd, Step::End].into() } else { Steps::default() };
        }
        let mut steps = Steps::from([Step::Send]);
        if std::mem::take(&mut self.paused) {
            steps.push(Step::Resume);
        }
        steps
    }

    /// The oldest chunk, for the step that sends it. It stays until more is read.
    pub fn oldest(&mut self) -> &[u8] {
        self.sent = self.chunks.pop_front();
        self.sent.as_ref().map_or(&[], |chunk| &chunk.bytes[..chunk.filled])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One transfer, with what was done and sent.
    #[derive(Default)]
    struct Run {
        it: Outgoing,
        told: Vec<Step>,
        sent: Vec<u8>,
        next: u8,
    }

    impl Run {
        fn follow(&mut self, steps: Steps<Step>) {
            for &step in steps.as_slice() {
                self.told.push(step);
                if step == Step::Send {
                    self.sent.extend_from_slice(self.it.oldest());
                }
            }
        }

        /// A read of up to so many bytes. Answers how many there was space for.
        fn read(&mut self, size: usize) -> usize {
            let space = self.it.space();
            let size = size.min(space.len());
            for byte in &mut space[..size] {
                *byte = self.next;
                self.next = self.next.wrapping_add(7);
            }
            let steps = self.it.read(size as isize);
            self.follow(steps);
            size
        }

        fn take(&mut self) {
            let steps = self.it.taken();
            self.follow(steps);
        }
    }

    /// Sends `sizes` one read after the other, while the window takes a part whenever `takes` says so after a read.
    fn send(sizes: &[usize], takes: impl Fn(usize) -> bool) -> Run {
        let mut run = Run::default();
        for (i, &size) in sizes.iter().chain(&[0]).enumerate() {
            assert_eq!(run.read(size), size);
            if takes(i) && run.it.untaken {
                run.take();
            }
        }
        for _ in 0..10 {
            if run.told.last() != Some(&Step::End) {
                run.take();
            }
        }
        let expected: Vec<u8> = (0..sizes.iter().sum::<usize>()).map(|i| (i as u8).wrapping_mul(7)).collect();
        assert!(run.sent == expected, "{} bytes of {}", run.sent.len(), expected.len());
        assert_eq!(run.told.iter().filter(|&&step| step == Step::End).count(), 1);
        run
    }

    #[test]
    fn little_goes_at_once() {
        assert_eq!(send(&[10, 20], |_| false).told, [Step::Send, Step::Notify, Step::End]);
        assert_eq!(send(&[], |_| false).told, [Step::Send, Step::Notify, Step::End]);
    }

    #[test]
    fn much_goes_in_parts() {
        let told = send(&[CHUNK, 5], |_| false).told;
        assert_eq!(told, [Step::Announce, Step::Notify, Step::StopReading, Step::Send, Step::Send, Step::SendEnd, Step::End]);
        for pattern in 0..32 {
            let run = send(&[CHUNK, 100, CHUNK - 100, 7], |i| pattern >> i & 1 == 1);
            assert_eq!(run.told.last(), Some(&Step::End), "{pattern}");
        }
    }

    #[test]
    fn a_window_that_takes_nothing_does_not_fill_the_memory() {
        let mut run = Run::default();
        while !run.told.contains(&Step::Pause) {
            assert_eq!(run.read(CHUNK), CHUNK);
            assert!(run.it.chunks.len() <= MOST + 1);
        }
        assert_eq!(run.told, [Step::Announce, Step::Notify, Step::Pause]);
        run.take();
        assert_eq!(run.told[3..], [Step::Send, Step::Resume]);
        run.take();
        assert_eq!(run.told[5..], [Step::Send]);
    }

    #[test]
    fn what_a_program_says_is_not_believed() {
        assert_eq!(Outgoing::default().read(5).as_slice(), [Step::End]);
        let mut it = Outgoing::default();
        it.space();
        assert_eq!(it.read(isize::MAX).as_slice(), [Step::Announce, Step::Notify]);
        assert_eq!(it.oldest().len(), CHUNK);
        assert_eq!(it.oldest().len(), 0);
        it.space();
        assert_eq!(it.read(-1).as_slice(), [Step::End]);
    }

    #[test]
    fn a_property_of_somebody_else_means_nothing() {
        let mut run = Run::default();
        run.read(10);
        run.take();
        assert_eq!(run.told, []);
        run.read(0);
        assert_eq!(run.sent.len(), 10);
    }
}
