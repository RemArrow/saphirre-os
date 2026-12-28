// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, room, slice};
use facet_geometry::Rect;
use facet_gpu::copy::{self, Card, Memory, Offer, Picture, Way};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawCard {
    alignment: u64,
    has_alignment: bool,
    is_internal: bool,
    is_real: bool,
    is_nvidia: bool,
    is_intel: bool,
    is_amd: bool,
    has_vulkan: bool,
}

impl From<&RawCard> for Card {
    fn from(card: &RawCard) -> Self {
        let &RawCard { alignment, has_alignment, is_internal, is_real, is_nvidia, is_intel, is_amd, has_vulkan } = card;
        Self { is_internal, is_real, is_nvidia, is_intel, is_amd, has_vulkan, alignment: has_alignment.then_some(alignment) }
    }
}

#[repr(C)]
pub struct Route {
    alignment: u64,
    len: usize,
    memories: [Memory; 3],
    is_double: bool,
}

impl From<copy::Route> for Route {
    fn from(route: copy::Route) -> Self {
        let mut memories = [Memory::Source; 3];
        let len = route.memories.len().min(memories.len());
        memories[..len].copy_from_slice(&route.memories[..len]);
        Self { alignment: route.alignment, len, memories, is_double: route.is_double }
    }
}

/// What the user wants: less than 0 for nothing in particular, 0 for no.
fn setting(number: i32) -> Option<bool> { (number >= 0).then_some(number != 0) }

#[unsafe(no_mangle)]
extern "C" fn facet_copy_to_display(source: &RawCard, target: &RawCard, has_software: bool) -> Route { copy::to_display(&source.into(), &target.into(), has_software).into() }

#[unsafe(no_mangle)]
extern "C" fn facet_copy_to_drawing(source: &RawCard, target: &RawCard, has_software: bool, modifier: u64) -> Route {
    copy::to_drawing(&source.into(), &target.into(), has_software, modifier).into()
}

#[unsafe(no_mangle)]
extern "C" fn facet_copy_may_use_vulkan(card: &RawCard, other: &RawCard, to_processor: bool, is_shared: bool, wanted: i32) -> bool {
    copy::may_use_vulkan(&card.into(), &other.into(), to_processor, is_shared, setting(wanted))
}

#[unsafe(no_mangle)]
extern "C" fn facet_copy_prefers_linear(card: &RawCard, wanted: i32) -> bool { copy::prefers_linear(&card.into(), setting(wanted)) }

#[repr(C)]
pub struct RawOffer {
    modifiers: *const u64,
    len: usize,
    format: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Offers {
    data: *const RawOffer,
    len: usize,
}

impl Offers {
    /// # Safety
    /// See [`slice`], for the offers and for the modifiers in each.
    unsafe fn get<'a>(self) -> Vec<Offer<'a>> {
        let all = unsafe { slice(self.data, self.len) };
        all.iter().map(|offer| Offer { format: offer.format, modifiers: unsafe { slice(offer.modifiers, offer.len) } }).collect()
    }
}

/// Writes the format and its modifiers, and returns how many of them there are, which is 0 if there is no format.
///
/// # Safety
/// The offers must point to what they say, and `modifiers` must have room for `space` of them, which is as many as any offer of
/// the source has.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_copy_format(wanted: u32, source: Offers, target: Offers, prefers_linear: bool, format: &mut Out<u32>, modifiers: *mut u64, space: usize) -> usize {
    let (source, target) = unsafe { (source.get(), target.get()) };
    let (chosen, found) = copy::choose_format(wanted, &source, &target, prefers_linear).unwrap_or_default();
    format.write(chosen);
    let modifiers = unsafe { room(modifiers, space) };
    let len = found.len().min(space);
    modifiers[..len].write_copy_of_slice(&found[..len]);
    len
}

#[repr(C)]
pub struct RawPicture {
    modifier: u64,
    format: u32,
    is_shared: bool,
}

#[unsafe(no_mangle)]
extern "C" fn facet_copy_way(source: &RawPicture, target: &RawPicture, can_move: bool) -> Way {
    let [source, target] = [source, target].map(|picture| Picture { format: picture.format, modifier: picture.modifier, is_shared: picture.is_shared });
    copy::way(&source, &target, can_move)
}

/// Writes where each rectangle begins among the bytes of a picture. Returns how many pixels fit in a row, or 0 if the format
/// isn't known, and then nothing is written.
///
/// # Safety
/// `rects` must point to `len` of them, and `offsets` must have room for as many.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_copy_offsets(rects: *const Rect<i32>, len: usize, pitch: u32, format: u32, offsets: *mut u32) -> u32 {
    let (rects, offsets) = unsafe { (slice(rects, len), room(offsets, len)) };
    let mut next = offsets.iter_mut();
    copy::offsets(rects.iter().map(|rect| (rect.left, rect.top)), pitch, format, |offset| {
        if let Some(place) = next.next() {
            place.write(offset);
        }
    })
    .unwrap_or(0)
}
