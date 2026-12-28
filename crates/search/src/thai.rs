// SPDX-FileCopyrightText: The Qt Company Ltd.
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Thai has no spaces between words, so it takes a dictionary to find them. Qt gets it from libthai if that is there, and
//! only once it meets a Thai letter. We do the same.
use crate::words::Place;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::transmute;
use std::ptr::{NonNull, null};
use std::sync::{LazyLock, Mutex, PoisonError};

type New = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type Find = unsafe extern "C" fn(*mut c_void, *const u8, *mut c_int, usize) -> c_int;

unsafe extern "C" {
    fn dlopen(name: *const c_char, how: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

struct Dictionary {
    state: NonNull<c_void>,
    find: Find,
}

// SAFETY: libthai keeps nothing per thread, and the lock below lets in one at a time.
unsafe impl Send for Dictionary {}

static DICTIONARY: LazyLock<Option<Mutex<Dictionary>>> = LazyLock::new(|| Dictionary::load().map(Mutex::new));

impl Dictionary {
    fn load() -> Option<Self> {
        const LAZY: c_int = 1;
        let find = |library: NonNull<c_void>, name: &CStr| {
            // SAFETY: The library stays open until the program ends.
            NonNull::new(unsafe { dlsym(library.as_ptr(), name.as_ptr()) })
        };
        // SAFETY: Nothing of libthai runs by itself when it's loaded.
        let library = NonNull::new(unsafe { dlopen(c"libthai.so.0".as_ptr(), LAZY) })?;
        // SAFETY: These are the types from thai/thbrk.h. They belong to version 0 of the library.
        let (new, find) = unsafe { (transmute::<*mut c_void, New>(find(library, c"th_brk_new")?.as_ptr()), transmute::<*mut c_void, Find>(find(library, c"th_brk_find_breaks")?.as_ptr())) };
        // SAFETY: Without a path it takes the dictionary that comes with it, and it gives nothing if there is none.
        Some(Self { state: NonNull::new(unsafe { new(null()) })?, find })
    }

    /// Where words end, within the text
    fn ends(&self, text: &[u16]) -> Vec<usize> {
        // In the old Thai alphabet of one byte each, and 0 at the end
        let bytes: Vec<u8> = text.iter().map(|&c| if c <= 0xa0 { c as u8 } else if (0xe01..=0xe5b).contains(&c) { (c - 0xe00 + 0xa0) as u8 } else { 0xff }).chain([0]).collect();
        let mut found = vec![0; text.len()];
        // SAFETY: The text ends with 0, and there is room for as many places as we say.
        let count = unsafe { (self.find)(self.state.as_ptr(), bytes.as_ptr(), found.as_mut_ptr(), found.len()) };
        found.into_iter().take(count.try_into().unwrap_or_default()).filter_map(|at| usize::try_from(at).ok()).filter(|at| *at <= text.len()).collect()
    }
}

/// Loads the dictionary now, for whoever can't open a file later.
#[allow(dead_code, reason = "a test has this file on its own")]
pub fn prepare() { _ = &*DICTIONARY; }

/// Finds the words in a piece that is only Thai, and whatever is between it. There is one more place than there are letters.
pub fn words(text: &[u16], places: &mut [Place]) {
    let Some(dictionary) = &*DICTIONARY else { return };
    let ends = dictionary.lock().unwrap_or_else(PoisonError::into_inner).ends(text);
    places[..text.len()].fill(Place::default());
    places[0] = Place { can_break: true, starts: true, ends: false };
    for &at in &ends {
        places[at] = Place { can_break: true, starts: true, ends: true };
    }
    if let Some(&last) = ends.last() {
        places[last].starts = false;
    }
}
