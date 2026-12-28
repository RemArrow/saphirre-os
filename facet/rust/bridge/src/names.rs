// SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What X and Wayland call the same things. X has a number for each name, an atom, and which one is only known when Xwayland runs.

use crate::selection::NONE;
use std::ffi::CStr;

/// The types of data that have a name of their own in X. All others have the same one in both worlds.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct TypeNames {
    pub utf8: u32,
    pub text: u32,
    pub uris: u32,
    pub moz_url: u32,
    pub netscape_url: u32,
}

impl TypeNames {
    fn table(&self) -> [(u32, &'static [&'static CStr]); 5] {
        [
            (self.utf8, &[c"text/plain;charset=utf-8"]),
            (self.text, &[c"text/plain"]),
            (self.uris, &[c"text/uri-list", c"text/x-uri"]),
            (self.moz_url, &[c"text/x-moz-url"]),
            (self.netscape_url, &[c"_NETSCAPE_URL"]),
        ]
    }

    /// The types an atom stands for, or none if it is the name of the type itself.
    pub fn types(&self, atom: u32) -> Option<&'static [&'static CStr]> {
        if atom == NONE {
            return Some(&[]);
        }
        self.table().into_iter().find(|&(name, _)| name == atom).map(|(_, types)| types)
    }

    /// The atom for a type, or none if it has the name of the type itself. The letters are UTF-16.
    pub fn atom(&self, kind: &[u16]) -> Option<u32> {
        if kind.is_empty() {
            return Some(NONE);
        }
        let is = |name: &CStr| name.to_bytes().iter().copied().map(u16::from).eq(kind.iter().copied());
        self.table().into_iter().find(|(_, types)| types.iter().any(|name| is(name))).map(|(atom, _)| atom)
    }
}

/// What can happen to something that is dropped. The numbers are those of Wayland.
pub mod action {
    pub const NONE: u32 = 0;
    pub const COPY: u32 = 1;
    pub const MOVE: u32 = 2;
}

/// The messages of a drag in X (the XDND protocol), and what can happen when it ends.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct DragNames {
    pub enter: u32,
    pub position: u32,
    pub status: u32,
    pub leave: u32,
    pub drop: u32,
    pub finished: u32,
    pub copy: u32,
    pub to_move: u32,
}

impl DragNames {
    /// X can also ask the person what to do. We don't, so that is nothing.
    pub fn action(&self, atom: u32) -> u32 {
        if atom == self.copy {
            action::COPY
        } else if atom == self.to_move {
            action::MOVE
        } else {
            action::NONE
        }
    }

    pub fn atom(&self, action: u32) -> u32 {
        match action {
            action::COPY => self.copy,
            action::MOVE => self.to_move,
            _ => NONE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPES: TypeNames = TypeNames { utf8: 1, text: 2, uris: 3, moz_url: 4, netscape_url: 5 };

    fn atom(name: &str) -> Option<u32> {
        TYPES.atom(&name.encode_utf16().collect::<Vec<_>>())
    }

    #[test]
    fn both_ways() {
        for known in 1..=5 {
            for name in TYPES.types(known).unwrap() {
                assert_eq!(atom(name.to_str().unwrap()), Some(known));
            }
        }
        assert_eq!(TYPES.types(3).unwrap(), [c"text/uri-list", c"text/x-uri"]);
    }

    #[test]
    fn others_keep_their_name() {
        assert_eq!(TYPES.types(6), None);
        for name in ["image/png", "text/plai", "text/plain;", "TEXT/PLAIN", "text/plain\0", "\u{174}ext/plain"] {
            assert_eq!(atom(name), None, "{name}");
        }
    }

    #[test]
    fn nothing_is_nothing() {
        assert_eq!(TYPES.types(NONE), Some(&[][..]));
        assert_eq!(atom(""), Some(NONE));
        // An X server that has no atom for a type doesn't make it mean nothing
        assert_eq!(TypeNames { text: NONE, ..TYPES }.types(NONE), Some(&[][..]));
    }

    #[test]
    fn actions() {
        let names = DragNames { copy: 8, to_move: 9, ..Default::default() };
        assert_eq!([8, 9, 10, 0].map(|atom| names.action(atom)), [action::COPY, action::MOVE, action::NONE, action::NONE]);
        assert_eq!([0, 1, 2, 3, 4].map(|action| names.atom(action)), [NONE, 8, 9, NONE, NONE]);
    }
}
