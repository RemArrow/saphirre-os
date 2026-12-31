// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{slice, text::Utf16};
use facet_policy::search::{self, Compare, Desktop, Found, How, WORDS, Window};
use std::{array, ffi::c_void};

#[repr(C)]
struct ListedWindow {
    title: Utf16,
    app: Utf16,
    desktops: u64,
    allows: u32,
}

#[repr(C)]
struct ListedDesktop {
    name: Utf16,
    number: u32,
}

#[repr(C)]
struct Search {
    words: [Utf16; WORDS],
    windows: *const ListedWindow,
    windows_len: usize,
    desktops: *const ListedDesktop,
    desktops_len: usize,
    current: isize,
    matches: extern "C" fn(Utf16, How, Utf16) -> bool,
    number: extern "C" fn(Utf16) -> u32,
}

/// Qt tells a text that isn't there from an empty one: only the empty one begins and ends with nothing. So every part of a text
/// that isn't there is this one.
static NO_TEXT: [u16; 1] = [0];

/// # Safety
/// As for `letters`
unsafe fn read<'a>(text: &Utf16) -> &'a [u16] { if text.is_there() { unsafe { text.letters() } } else { &NO_TEXT[..0] } }

fn to_qt(text: &[u16]) -> Utf16 { if text.as_ptr() == NO_TEXT.as_ptr() { Utf16::NONE } else { text.into() } }

impl Compare for Search {
    fn matches(&self, text: &[u16], how: How, part: &[u16]) -> bool { (self.matches)(to_qt(text), how, to_qt(part)) }
    fn number(&self, text: &[u16]) -> u32 { (self.number)(text.into()) }
}

/// # Safety
/// Everything that `all` points to must be there, and all texts in it.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_search(term: Utf16, all: &Search, context: *mut c_void, found: extern "C" fn(*mut c_void, &Found)) {
    let (windows, desktops) = unsafe { (slice(all.windows, all.windows_len), slice(all.desktops, all.desktops_len)) };
    let windows: Vec<_> = windows.iter().map(|window| Window {
        title: unsafe { read(&window.title) },
        app: unsafe { read(&window.app) },
        allows: window.allows,
        desktops: window.desktops,
    }).collect();
    let desktops: Vec<_> = desktops.iter().map(|desktop| Desktop { name: unsafe { read(&desktop.name) }, number: desktop.number }).collect();
    let words = array::from_fn(|word| unsafe { read(&all.words[word]) });
    search::search(unsafe { read(&term) }, &words, &windows, &desktops, usize::try_from(all.current).ok(), all, |one| found(context, &one));
}
