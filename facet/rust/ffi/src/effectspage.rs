// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use facet_pages::effects::{Effects, Entry};

/// Yes and no are 1 and 0, and everything else means that nobody says anything.
fn said(number: i32) -> Option<bool> { [Some(false), Some(true)].get(usize::try_from(number).ok()?).copied().flatten() }

#[unsafe(no_mangle)]
extern "C" fn facet_effectspage_new() -> Box<Effects> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_effectspage_free(_effects: Option<Box<Effects>>) {}

/// # Safety
/// See [`Utf16::letters`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_effectspage_add(effects: &mut Effects, name: Utf16, group: Utf16, by_default: i32, by_itself: i32, entry: i32) {
    unsafe { effects.add(name.letters(), group.letters(), by_default != 0, by_itself != 0, said(entry)) }
}

#[unsafe(no_mangle)]
extern "C" fn facet_effectspage_keep(effects: &mut Effects, before: &Effects) { effects.keep(before); }

#[unsafe(no_mangle)]
extern "C" fn facet_effectspage_status(effects: &Effects, row: usize) -> i32 { effects.status(row) }

#[unsafe(no_mangle)]
extern "C" fn facet_effectspage_needs_save(effects: &Effects) -> bool { effects.needs_save() }

#[unsafe(no_mangle)]
extern "C" fn facet_effectspage_set(effects: &mut Effects, row: usize, status: i32) { effects.set(row, status); }

#[unsafe(no_mangle)]
extern "C" fn facet_effectspage_rival(effects: &mut Effects, row: usize, from: usize) -> isize { effects.rival(row, from).map_or(-1, |row| row as isize) }

#[unsafe(no_mangle)]
extern "C" fn facet_effectspage_save(effects: &mut Effects, row: usize, system: i32) -> i32 {
    match effects.save(row, said(system)) {
        Entry::Stays => -2,
        Entry::Goes => -1,
        Entry::Is(on) => on.into(),
    }
}

#[unsafe(no_mangle)]
extern "C" fn facet_effectspage_fallback(effects: &Effects, row: usize, system: i32) -> i32 { effects.fallback(row, said(system)).unwrap_or(-1) }

#[unsafe(no_mangle)]
extern "C" fn facet_effectspage_is_default(effects: &Effects, row: usize, system: i32) -> bool { effects.is_default(row, said(system)) }
