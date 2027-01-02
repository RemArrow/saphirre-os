// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Data of an X window on its way to a Wayland program. The window puts it into a property of ours, at once or in parts
//! (INCR), and we write it into the program's pipe, as fast as the program reads. Deleting the property asks for the next
//! part, and an empty one is the end.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Next {
    /// Wait.
    #[default]
    Nothing,
    /// Take the property and delete it.
    Take,
    /// Look at the property and leave it there.
    Look,
    /// Write what is left of the property into the pipe.
    Write,
    /// Go on writing when there is space in the pipe.
    WriteLater,
    /// Stop writing, and delete the property, for the next part to come.
    Ask,
    /// The transfer is over.
    End,
    /// The same, because the window could not give what we wanted.
    Refused,
    /// The same, because the window told us only now what it has.
    TooLate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Incoming {
    pub length: usize,
    /// How much of `length` is written.
    pub written: usize,
    /// The window has answered.
    pub answered: bool,
    pub parts: bool,
}

impl Incoming {
    /// The window has answered, with a property if it `has` one. `targets` says that it only listed what it has.
    pub fn answer(&mut self, has: bool, targets: bool) -> Next {
        if !has {
            Next::Refused
        } else if targets {
            Next::TooLate
        } else if self.answered {
            // It answers twice, so something is wrong with it
            Next::End
        } else {
            self.answered = true;
            Next::Take
        }
    }

    /// The property has a new value.
    pub fn changed(&self) -> Next {
        // Without an announcement before, the parts would mean nothing
        if self.parts && self.answered { Next::Look } else { Next::Nothing }
    }

    /// The property is here, with `length` bytes. `parts` says that it announces parts, `first` that it is the first look.
    pub fn arrived(&mut self, length: usize, parts: bool, first: bool) -> Next {
        if first {
            self.parts = parts;
            if parts {
                return Next::Nothing;
            }
        } else if length == 0 {
            return Next::End;
        }
        (self.length, self.written) = (length, 0);
        Next::Write
    }

    /// `length` bytes went into the pipe: none if it is full, less than none if that failed.
    pub fn wrote(&mut self, length: isize) -> Next {
        let Ok(length) = usize::try_from(length) else { return Next::End };
        self.written = (self.written + length).min(self.length);
        match (self.written == self.length, self.parts) {
            (false, _) => Next::WriteLater,
            (true, true) => Next::Ask,
            (true, false) => Next::End,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_at_once() {
        let mut it = Incoming::default();
        assert_eq!(it.changed(), Next::Nothing);
        assert_eq!(it.answer(true, false), Next::Take);
        assert_eq!(it.arrived(100, false, true), Next::Write);
        assert_eq!(it.wrote(60), Next::WriteLater);
        assert_eq!((it.written, it.changed()), (60, Next::Nothing));
        assert_eq!(it.wrote(40), Next::End);
    }

    #[test]
    fn in_parts() {
        let mut it = Incoming::default();
        assert_eq!(it.answer(true, false), Next::Take);
        assert_eq!(it.arrived(4, true, true), Next::Nothing);
        for _ in 0..3 {
            assert_eq!(it.changed(), Next::Look);
            assert_eq!(it.arrived(50, false, false), Next::Write);
            assert_eq!(it.wrote(50), Next::Ask);
        }
        assert_eq!(it.arrived(0, false, false), Next::End);
    }

    #[test]
    fn the_pipe_is_still_full() {
        let mut it = Incoming::default();
        it.answer(true, false);
        it.arrived(4, true, true);
        assert_eq!(it.arrived(50, false, false), Next::Write);
        assert_eq!(it.wrote(50), Next::Ask);
        assert_eq!(it.arrived(50, false, false), Next::Write);
        assert_eq!(it.wrote(0), Next::WriteLater);
        assert_eq!((it.written, it.wrote(50)), (0, Next::Ask));
    }

    #[test]
    fn nothing_at_all_is_written_too() {
        let mut it = Incoming::default();
        it.answer(true, false);
        assert_eq!(it.arrived(0, false, true), Next::Write);
        assert_eq!(it.wrote(0), Next::End);
    }

    #[test]
    fn what_ends_it_early() {
        assert_eq!(Incoming::default().answer(false, true), Next::Refused);
        assert_eq!(Incoming::default().answer(true, true), Next::TooLate);
        let mut it = Incoming::default();
        it.answer(true, false);
        assert_eq!(it.answer(true, false), Next::End);
        assert_eq!(it.wrote(-1), Next::End);
    }
}
