// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Out;
use std::ffi::{CStr, c_char};
use std::ptr::null;

pub fn or_null(text: Option<&'static CStr>) -> *const c_char { text.map_or(null(), CStr::as_ptr) }

/// A text that somebody reads. Everything about it stays where it is forever.
#[repr(C)]
pub struct Words {
    context: *const c_char,
    text: *const c_char,
    rich: bool,
}

impl From<facet_pages::Words> for Words {
    fn from(words: facet_pages::Words) -> Words { Words { context: or_null(words.context), text: words.text.as_ptr(), rich: words.rich } }
}

impl From<Option<facet_pages::Words>> for Words {
    fn from(words: Option<facet_pages::Words>) -> Words { words.map_or(Words { context: null(), text: null(), rich: false }, Words::from) }
}

#[repr(C)]
pub struct Choice {
    value: i32,
    how: u32,
    name: Words,
    icon: *const c_char,
    tip: *const c_char,
}

impl Choice {
    /// Says if there is one with this number.
    pub fn give(choices: &[facet_pages::Choice], number: usize, to: &mut Out<Choice>) -> bool {
        let Some(choice) = choices.get(number) else { return false };
        to.write(Choice { value: choice.value, how: choice.how as u32, name: choice.name.into(), icon: or_null(choice.icon), tip: or_null(choice.tip) });
        true
    }
}
