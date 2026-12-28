// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{room, slice};
use facet_gpu::choice::{self, Card, Found};
use std::ffi::c_void;

/// # Safety
/// `cards` must point to `count` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_cards_best(cards: *const Card, count: usize) -> usize { choice::best(unsafe { slice(cards, count) }) }

/// Writes the places of the cards in the list, the most important one first.
///
/// # Safety
/// `cards` must point to `count` of them, and `order` needs room for as many numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_cards_order(cards: *const Found, count: usize, order: *mut usize) {
    let (cards, places) = unsafe { (slice(cards, count), room(order, count)) };
    for (place, card) in places.iter_mut().zip(choice::order(cards)) {
        place.write(card);
    }
}

/// # Safety
/// `text` must point to `len` letters, and `found` has to take `context`.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_paths_split(text: *const u8, len: usize, context: *mut c_void, found: unsafe extern "C" fn(*mut c_void, *const u8, usize)) {
    choice::paths(unsafe { slice(text, len) }, |path| unsafe { found(context, path.as_ptr(), path.len()) });
}
