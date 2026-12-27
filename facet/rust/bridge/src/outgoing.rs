// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Data of a Wayland program on its way to an X window. It comes out of a pipe in chunks. If everything fits into one chunk,
//! the window gets it at once. Otherwise it is told that parts follow (INCR), and gets the next one each time it has taken
//! the last one, which it says by deleting the property. An empty part is the end.

use crate::steps::Steps;

/// The size of a chunk in bytes. An X server takes at least 64 KB at once, with the request around the data.
pub const CHUNK: usize = 63 * 1024;

/// What the window is told to expect. The specification asks for a little more than what comes.
pub const ANNOUNCED: u32 = 1024 + CHUNK as u32;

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
    /// Stop reading, there is no more.
    StopReading,
    /// Send an empty part.
    SendEnd,
    /// The transfer is over.
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Outgoing {
    /// The window was told that the data comes in parts.
    pub parts: bool,
    /// The window has not taken the last part yet.
    pub untaken: bool,
}

impl Outgoing {
    /// After reading from the pipe: `got` bytes, less than none if that failed. The newest chunk has `filled` bytes now.
    pub fn read(&mut self, got: isize, filled: usize) -> Steps<Step> {
        let over = got == 0;
        if got < 0 {
            return [Step::End].into();
        } else if !over && filled != CHUNK {
            return Steps::default();
        } else if !self.parts {
            if over {
                self.untaken = true;
                return [Step::Send, Step::Notify, Step::End].into();
            }
            *self = Outgoing { parts: true, untaken: true };
            return [Step::Announce, Step::Notify].into();
        }
        let mut steps = Steps::default();
        if !self.untaken {
            self.untaken = true;
            steps.push(Step::Send);
        }
        if over {
            steps.push(Step::StopReading);
        }
        steps
    }

    /// The window took the last part. `reading` says whether more can come out of the pipe, `waiting` whether a chunk is here.
    pub fn taken(&mut self, reading: bool, waiting: bool) -> Steps<Step> {
        if !self.parts {
            return Steps::default();
        }
        self.untaken = false;
        if waiting {
            self.untaken = true;
            [Step::Send].into()
        } else if reading {
            Steps::default()
        } else {
            [Step::SendEnd, Step::End].into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends `sizes` one read after the other, while the window takes a part whenever `takes` says so after a read.
    fn send(sizes: &[usize], takes: impl Fn(usize) -> bool) -> (Vec<Step>, Vec<usize>) {
        let (mut it, mut chunks, mut told, mut sent, mut reading) = (Outgoing::default(), Vec::<usize>::new(), vec![], vec![], true);
        let mut run = |steps: Steps<Step>, chunks: &mut Vec<usize>, reading: &mut bool| {
            for &step in steps.as_slice() {
                told.push(step);
                match step {
                    Step::Send => sent.push(chunks.remove(0)),
                    Step::StopReading => *reading = false,
                    _ => {}
                }
            }
        };
        for (i, &size) in sizes.iter().chain(&[0]).enumerate() {
            if chunks.last().is_none_or(|&last| last == CHUNK) {
                chunks.push(0);
            }
            *chunks.last_mut().unwrap() += size;
            let filled = *chunks.last().unwrap();
            run(it.read(size as isize, filled), &mut chunks, &mut reading);
            if takes(i) && it.untaken {
                run(it.taken(reading, !chunks.is_empty()), &mut chunks, &mut reading);
            }
        }
        while it.parts {
            let steps = it.taken(reading, !chunks.is_empty());
            run(steps, &mut chunks, &mut reading);
            if steps.as_slice().contains(&Step::End) {
                break;
            }
        }
        (told, sent)
    }

    #[test]
    fn little_goes_at_once() {
        assert_eq!(send(&[10, 20], |_| false), (vec![Step::Send, Step::Notify, Step::End], vec![30]));
        assert_eq!(send(&[], |_| false), (vec![Step::Send, Step::Notify, Step::End], vec![0]));
    }

    #[test]
    fn much_goes_in_parts() {
        let (told, sent) = send(&[CHUNK, 5], |_| false);
        assert_eq!(told, [Step::Announce, Step::Notify, Step::StopReading, Step::Send, Step::Send, Step::SendEnd, Step::End]);
        assert_eq!(sent, [CHUNK, 5]);
        for pattern in 0..32 {
            let (told, sent) = send(&[CHUNK, 100, CHUNK - 100, 7], |i| pattern >> i & 1 == 1);
            assert_eq!(sent.iter().sum::<usize>(), 2 * CHUNK + 7, "{pattern}");
            assert_eq!(told.last(), Some(&Step::End));
            assert_eq!(told.iter().filter(|&&step| step == Step::End).count(), 1);
        }
    }

    #[test]
    fn a_failure_ends_it() {
        assert_eq!(Outgoing::default().read(-1, 0).as_slice(), [Step::End]);
    }

    #[test]
    fn a_property_of_somebody_else_means_nothing() {
        let mut it = Outgoing::default();
        assert_eq!(it.taken(true, true).count, 0);
        assert_eq!(it, Outgoing::default());
    }
}
