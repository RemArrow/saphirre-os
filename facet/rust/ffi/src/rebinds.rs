// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, slice, text::Utf16};
use facet_keys::rebinds::{self, Added, Answer, Codes, Rebinds, Source};
use facet_keys::symbols::MOST;

#[unsafe(no_mangle)]
extern "C" fn facet_rebinds_new() -> Box<Rebinds> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_rebinds_free(_all: Option<Box<Rebinds>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_rebinds_clear(all: &mut Rebinds) { all.clear(); }

/// # Safety
/// The texts must still be there, and as many words as `count` says.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rebinds_add(all: &mut Rebinds, source: Source, device: Utf16, button: Utf16, mode: Utf16, words: *const Utf16, count: usize, keys: &[u32; 2]) -> Added {
    let words: Vec<_> = unsafe { slice(words, count) }.iter().map(|word| unsafe { word.letters() }).collect();
    unsafe { all.add(source, device.letters(), button.letters(), mode.letters(), &words, *keys) }
}

/// # Safety
/// The text must still be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rebinds_answer(all: &Rebinds, source: Source, device: Utf16, button: u32, mode: u32, pressed: bool, turned: f64) -> Answer {
    all.answer(source, unsafe { device.letters() }, button, mode, pressed, turned)
}

/// # Safety
/// As [`facet_rebinds_answer`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rebinds_hold(all: &mut Rebinds, source: Source, device: Utf16, button: u32, sent: &Answer) { all.hold(source, unsafe { device.letters() }, button, *sent); }

/// # Safety
/// As [`facet_rebinds_answer`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rebinds_release(all: &mut Rebinds, source: Source, device: Utf16, button: u32, sent: &mut Out<Answer>) -> bool {
    all.release(source, unsafe { device.letters() }, button).map(|answer| sent.write(answer)).is_some()
}

#[unsafe(no_mangle)]
extern "C" fn facet_rebinds_let_go(all: &mut Rebinds, sent: &mut Out<Answer>) -> bool { all.let_go().map(|answer| sent.write(answer)).is_some() }

#[unsafe(no_mangle)]
extern "C" fn facet_rebinds_turn(start: &mut f64, position: f64, turned: &mut f64) -> bool { rebinds::turn(start, position).map(|way| *turned = way).is_some() }

#[unsafe(no_mangle)]
extern "C" fn facet_rebinds_modifier(key: u32) -> u32 { rebinds::modifier(key).unwrap_or(0) }

#[unsafe(no_mangle)]
extern "C" fn facet_rebinds_symbols(key: u32, symbols: &mut [u32; MOST]) -> usize {
    symbols.iter_mut().zip(rebinds::symbols(key)).map(|(place, symbol)| *place = symbol).count()
}

#[unsafe(no_mangle)]
extern "C" fn facet_rebinds_codes(key: u32, code: u32, level: u32) -> Codes { rebinds::codes(key, code, level) }
