// SPDX-FileCopyrightText: 2026 Xaver Hugl <xaver.hugl@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a picture gets from one graphics card to another, for example because the fast one draws a window and the other one
//! has the cable of the display. A port of the decisions in KWin's `multigpuswapchain.cpp`.
//!
//! What makes this hard:
//! - If two cards share a buffer, the kernel may move it to the memory of the processor, and then it is slow for both.
//! - A buffer that a display shows has to be in the memory of its card, so the other card can never write to it.
//! - Cards arrange pixels in ways that others don't know.
//! - Buffers from Nvidia make other cards hang, see <https://github.com/NVIDIA/open-gpu-kernel-modules/issues/1037>.

use crate::format::{ARGB8888, FORMATS, Format};

/// The arrangement of pixels row by row, which all cards know.
pub const LINEAR: u64 = 0;
/// The arrangement is a secret between the card and its driver.
pub const IMPLICIT: u64 = 0x00ff_ffff_ffff_ffff;

#[derive(Clone, Copy, Debug, Default)]
pub struct Card {
    /// Is a part of the processor and has no memory of its own.
    pub is_internal: bool,
    /// The kernel knows it. Otherwise it is only software that pretends to be one.
    pub is_real: bool,
    pub is_nvidia: bool,
    pub is_intel: bool,
    pub is_amd: bool,
    pub has_vulkan: bool,
    /// Set if it can work with memory of the processor that begins at a multiple of this.
    pub alignment: Option<u64>,
}

/// Where the copy goes that is halfway there, or all the way if there is only one.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Memory {
    /// Memory of the processor that both cards work with.
    Shared,
    /// Memory of the processor that the kernel makes look like a buffer of a card. It can't be bigger than 64 MB.
    Software,
    Source,
    Target,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// In the order in which they should be tried.
    pub memories: Vec<Memory>,
    /// Another copy goes from there to the memory of the target.
    pub is_double: bool,
    /// What shared memory has to begin at a multiple of.
    pub alignment: u64,
}

fn common_multiple(a: u64, b: u64) -> Option<u64> {
    let (mut divisor, mut rest) = (a, b);
    while rest != 0 {
        (divisor, rest) = (rest, divisor % rest);
    }
    a.checked_div(divisor).map_or(Some(0), |part| part.checked_mul(b))
}

/// For a target that shows the picture on a display.
pub fn to_display(source: &Card, target: &Card, has_software: bool) -> Route { route(source, target, has_software, true) }

/// For a target that only draws with it. `modifier` is how its pixels are arranged.
pub fn to_drawing(source: &Card, target: &Card, has_software: bool, modifier: u64) -> Route {
    // Two copies are faster if the target has memory of its own. And from Nvidia straight to Intel, the picture has glitches
    // that nobody can explain yet.
    let is_double = modifier == IMPLICIT || !target.is_internal || (source.is_nvidia && target.is_intel);
    route(source, target, has_software, is_double)
}

fn route(source: &Card, target: &Card, has_software: bool, is_double: bool) -> Route {
    let alignment = if source.has_vulkan && target.has_vulkan && is_double { source.alignment.zip(target.alignment) } else { None };
    let alignment = alignment.and_then(|(a, b)| common_multiple(a, b));
    let own = if !source.is_real || source.is_nvidia { Memory::Target } else { Memory::Source };
    let memories = [alignment.map(|_| Memory::Shared), has_software.then_some(Memory::Software), Some(own)];
    Route { memories: memories.into_iter().flatten().collect(), is_double, alignment: alignment.unwrap_or(0) }
}

/// Whether `card` should copy with Vulkan. With OpenGL, it can't use shared memory. `setting` is what the user wants.
pub fn may_use_vulkan(card: &Card, other: &Card, to_processor: bool, is_shared: bool, setting: Option<bool>) -> bool {
    // Copying from Nvidia to a buffer in the memory of the processor has glitches because of a mistake in the driver.
    let is_broken = card.is_nvidia && other.is_intel && to_processor && !is_shared;
    card.has_vulkan && setting.unwrap_or(!is_broken)
}

/// Whether `card` should write its pixels row by row, if the other one can read that.
pub fn prefers_linear(card: &Card, setting: Option<bool>) -> bool { setting.unwrap_or(card.is_amd) }

/// A format and the arrangements of pixels that a card can use with it.
#[derive(Clone, Copy, Debug)]
pub struct Offer<'a> {
    pub format: u32,
    pub modifiers: &'a [u64],
}

fn known(format: u32) -> Option<&'static Format> { FORMATS.iter().find(|known| known.code == format) }

/// The format for the copy of a picture in the format `wanted`, and how its pixels can be arranged. `source` is what the card
/// that copies can write, and `target` what the other one can read. Among formats that are equally good, the first one wins.
pub fn choose_format(wanted: u32, source: &[Offer], target: &[Offer], prefers_linear: bool) -> Option<(u32, Vec<u64>)> {
    let shared = |offer: &Offer| {
        let other = target.iter().find(|other| other.format == offer.format)?;
        let mut modifiers: Vec<u64> = offer.modifiers.iter().copied().filter(|modifier| other.modifiers.contains(modifier)).collect();
        // The two don't mean the same by it.
        if let Some(at) = modifiers.iter().position(|modifier| *modifier == IMPLICIT) {
            modifiers.remove(at);
        }
        (!modifiers.is_empty()).then_some(modifiers)
    };
    let same = source.iter().find(|offer| offer.format == wanted).and_then(shared).map(|modifiers| (wanted, modifiers));
    let (format, modifiers) = same.or_else(|| {
        // The smallest one that keeps everything.
        let needed = known(wanted).or_else(|| known(ARGB8888))?;
        let mut best: Option<(u32, (u32, Vec<u64>))> = None;
        for offer in source {
            let Some(format) = known(offer.format) else { continue };
            let is_smaller = best.as_ref().is_none_or(|(bits, _)| format.pixel_bits < *bits);
            if is_smaller
                && format.color_bits >= needed.color_bits
                && format.alpha_bits >= needed.alpha_bits
                && let Some(modifiers) = shared(offer)
            {
                best = Some((format.pixel_bits, (offer.format, modifiers)));
            }
        }
        best.map(|(_, found)| found)
    })?;
    Some((format, if prefers_linear && modifiers.contains(&LINEAR) { vec![LINEAR] } else { modifiers }))
}

/// A picture that Vulkan reads or writes.
#[derive(Clone, Copy, Debug)]
pub struct Picture {
    pub format: u32,
    pub modifier: u64,
    /// It is in memory that both cards share.
    pub is_shared: bool,
}

/// Which of Vulkan's commands copies a picture.
///
/// Cards want rows to begin at different addresses, and nobody can ask them which. If one takes the other's picture for a
/// picture of its own, that can seem to work and look wrong. A buffer of plain bytes doesn't have this problem, so that is
/// always better, but only one of the two can be one.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    /// All pixels have the same size, so they can be moved as they are. Otherwise they have to be drawn.
    pub is_plain: bool,
    pub target_as_bytes: bool,
    /// Only if the target can't be used as bytes in the end.
    pub source_as_bytes: bool,
}

/// `can_move` is whether the card has a part that only copies.
pub fn way(source: &Picture, target: &Picture, can_move: bool) -> Way {
    let bits = |picture: &Picture| known(picture.format).map(|format| format.pixel_bits);
    let is_plain = can_move && bits(source).is_some() && bits(source) == bits(target);
    let is_same = is_plain && source.format == target.format;
    Way {
        is_plain,
        target_as_bytes: is_same && !source.is_shared && target.modifier == LINEAR,
        source_as_bytes: is_same && source.modifier == LINEAR,
    }
}

/// Where the pixels at `corners` begin among the bytes of a picture with rows of `pitch` bytes. Returns how many pixels fit in
/// a row, or nothing if the format isn't known.
pub fn offsets(corners: impl Iterator<Item = (i32, i32)>, pitch: u32, format: u32, mut found: impl FnMut(u32)) -> Option<u32> {
    let bytes = known(format)?.pixel_bits / 8;
    let row = pitch.checked_div(bytes)?;
    corners.for_each(|(x, y)| found(pitch.wrapping_mul(y as u32).wrapping_add((x as u32).wrapping_mul(bytes))));
    Some(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{ABGR8888, NV12, XRGB8888};

    const INTEL: Card = Card { is_internal: true, is_real: true, is_nvidia: false, is_intel: true, is_amd: false, has_vulkan: true, alignment: Some(4096) };
    const NVIDIA: Card = Card { is_internal: false, is_nvidia: true, is_intel: false, ..INTEL };
    const AMD: Card = Card { is_internal: false, is_intel: false, is_amd: true, alignment: Some(6144), ..INTEL };
    const SOFTWARE: Card = Card { is_internal: false, is_real: false, is_nvidia: false, is_intel: false, is_amd: false, has_vulkan: false, alignment: Some(1) };
    const TILED: u64 = 0x0100_0000_0000_0001;

    #[test]
    fn once_or_twice() {
        let is_double = |source, target, modifier| to_drawing(source, target, true, modifier).is_double;
        assert_eq!([is_double(&AMD, &INTEL, LINEAR), is_double(&AMD, &INTEL, IMPLICIT), is_double(&INTEL, &AMD, LINEAR), is_double(&NVIDIA, &INTEL, LINEAR)], [false, true, true, true]);
        assert!(!is_double(&NVIDIA, &Card { is_intel: false, ..INTEL }, TILED) && to_display(&AMD, &INTEL, true).is_double);
    }

    #[test]
    fn places_for_the_copy() {
        use Memory::*;
        assert_eq!(to_display(&INTEL, &AMD, true), Route { memories: vec![Shared, Software, Source], is_double: true, alignment: 12288 });
        assert_eq!(to_display(&NVIDIA, &AMD, false).memories, [Shared, Target]);
        assert_eq!(to_drawing(&AMD, &INTEL, true, LINEAR), Route { memories: vec![Software, Source], is_double: false, alignment: 0 });
        assert_eq!(to_display(&SOFTWARE, &AMD, false).memories, [Target]);
        assert_eq!(to_display(&AMD, &Card { alignment: None, ..INTEL }, true).memories, [Software, Source]);
        // No computer has that much memory.
        assert_eq!(to_display(&AMD, &Card { alignment: Some(u64::MAX), ..INTEL }, false).memories, [Source]);
        assert_eq!([common_multiple(0, 0), common_multiple(0, 8), common_multiple(8, 0), common_multiple(4, 6)], [Some(0), Some(0), Some(0), Some(12)]);
    }

    #[test]
    fn vulkan() {
        assert!(may_use_vulkan(&AMD, &INTEL, true, false, None) && !may_use_vulkan(&SOFTWARE, &INTEL, false, false, Some(true)));
        assert!(!may_use_vulkan(&NVIDIA, &INTEL, true, false, None) && may_use_vulkan(&NVIDIA, &INTEL, true, false, Some(true)));
        assert!(may_use_vulkan(&NVIDIA, &INTEL, true, true, None) && may_use_vulkan(&NVIDIA, &INTEL, false, false, None) && may_use_vulkan(&NVIDIA, &AMD, true, false, None));
        assert!(!may_use_vulkan(&AMD, &INTEL, true, false, Some(false)));
        assert!(prefers_linear(&AMD, None) && !prefers_linear(&AMD, Some(false)) && !prefers_linear(&INTEL, None) && prefers_linear(&INTEL, Some(true)));
    }

    #[test]
    fn formats() {
        let code = |letters: &[u8; 4]| u32::from_le_bytes(*letters);
        let (deep, float) = (code(b"AR30"), code(b"AB4H"));
        let source = [
            Offer { format: float, modifiers: &[TILED] },
            Offer { format: XRGB8888, modifiers: &[LINEAR, IMPLICIT] },
            Offer { format: ABGR8888, modifiers: &[7, TILED, IMPLICIT, LINEAR] },
            Offer { format: ARGB8888, modifiers: &[IMPLICIT] },
            Offer { format: 1, modifiers: &[LINEAR] },
        ];
        // The same format, in the order of the source.
        assert_eq!(choose_format(ABGR8888, &source, &source, false), Some((ABGR8888, vec![7, TILED, LINEAR])));
        assert_eq!(choose_format(ABGR8888, &source, &source, true), Some((ABGR8888, vec![LINEAR])));
        assert_eq!(choose_format(float, &source, &source, true), Some((float, vec![TILED])));
        // Another one that keeps what is there. Something unknown is like ARGB, and has to be on both sides.
        assert_eq!(choose_format(ARGB8888, &source, &source, false).unwrap().0, ABGR8888);
        assert_eq!(choose_format(NV12, &source, &source, false).unwrap().0, XRGB8888);
        assert_eq!([choose_format(2, &source, &source, false).unwrap().0, choose_format(1, &source, &source, false).unwrap().0], [ABGR8888, 1]);
        assert_eq!(choose_format(ARGB8888, &source, &source[..2], false), Some((float, vec![TILED])));
        assert_eq!([choose_format(deep, &source, &source, false), choose_format(ARGB8888, &source, &source[3..], false)], [Some((float, vec![TILED])), None]);
    }

    #[test]
    fn commands() {
        let picture = |format, modifier| Picture { format, modifier, is_shared: false };
        let (linear, tiled) = (picture(ARGB8888, LINEAR), picture(ARGB8888, TILED));
        let all = |is_plain, target_as_bytes, source_as_bytes| Way { is_plain, target_as_bytes, source_as_bytes };
        assert_eq!([way(&linear, &linear, true), way(&tiled, &linear, true), way(&linear, &tiled, true)], [all(true, true, true), all(true, true, false), all(true, false, true)]);
        assert_eq!(way(&Picture { is_shared: true, ..linear }, &linear, true), all(true, false, true));
        assert_eq!([way(&linear, &picture(XRGB8888, LINEAR), true), way(&linear, &linear, false)], [all(true, false, false), all(false, false, false)]);
        assert_eq!([way(&linear, &picture(NV12, LINEAR), true), way(&picture(9, LINEAR), &picture(9, LINEAR), true)], [all(false, false, false); 2]);
    }

    #[test]
    fn corners() {
        let mut all = Vec::new();
        assert_eq!(offsets([(0, 0), (3, 2)].into_iter(), 130, ARGB8888, |offset| all.push(offset)), Some(32));
        assert_eq!(all, [0, 272]);
        assert_eq!(offsets([(1, 1)].into_iter(), 130, 7, |offset| all.push(offset)), None);
    }
}
