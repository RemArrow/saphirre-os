// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::room;
use crate::text::Utf16;
use facet_policy::decoration::{self, Change};

#[repr(C)]
pub struct Look {
    off: bool,
    plugin: Utf16,
    theme: Utf16,
}

impl Look {
    /// # Safety
    /// See [`Utf16::letters`].
    unsafe fn get(&self) -> decoration::Look<'_> { decoration::Look { off: self.off, plugin: unsafe { self.plugin.letters() }, theme: unsafe { self.theme.letters() } } }
}

/// Writes the buttons to `found`, and returns how many there are.
///
/// # Safety
/// `found` needs room for as many as there are letters.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_decoration_buttons(text: Utf16, found: *mut i32) -> usize {
    let buttons = decoration::buttons(unsafe { text.letters() });
    unsafe { room(found, buttons.len()) }.write_copy_of_slice(&buttons);
    buttons.len()
}

/// # Safety
/// See [`Utf16::letters`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_decoration_borders(name: Utf16) -> i32 { decoration::borders(unsafe { name.letters() }) }

/// # Safety
/// See [`Utf16::letters`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_decoration_change(was: &Look, now: &Look) -> Change { decoration::change(&unsafe { was.get() }, &unsafe { now.get() }) }
