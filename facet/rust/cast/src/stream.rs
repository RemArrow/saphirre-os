// SPDX-FileCopyrightText: 2018-2020 Red Hat Inc
// SPDX-FileCopyrightText: 2020 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What both sides agree on.
//!
//! A modifier says how the pixels of a buffer are arranged in the memory of the graphics card. The other program gets a list
//! of them and names those it can handle. Then we look which one really works here, and offer that one alone.
use crate::format::{self, BGRA};
use crate::frame::Frames;
use facet_gpu::format::ARGB8888;

/// The driver decides how the pixels are arranged, and nobody else knows.
const UNSAID: u64 = 0x00ff_ffff_ffff_ffff;
/// The most frames in 1000 seconds.
const FASTEST: u32 = 1_000_000;
/// For a screen that takes the size of the window that shows it.
const SMALLEST: [i32; 2] = [200; 2];
const LARGEST: [i32; 2] = [10000; 2];

/// What a buffer on the graphics card is like.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buffer {
    pub planes: i32,
    pub size: [i32; 2],
    pub modifier: u64,
    /// It can say when it is ready.
    pub timeline: bool,
}

/// What the other side chose.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Choice {
    pub size: [i32; 2],
    /// PipeWire's number.
    pub format: u32,
    /// The most frames in a second, as a fraction.
    pub rate: [u32; 2],
}

/// A format that is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer<'a> {
    /// PipeWire's number.
    pub format: u32,
    /// Another one that is as good, or 0.
    pub other: u32,
    pub usual: [i32; 2],
    pub min: [i32; 2],
    pub max: [i32; 2],
    /// Without any, the frames are in the memory of the computer.
    pub modifiers: &'a [u64],
    /// The other side can take it as it is, because it works.
    pub sure: bool,
}

/// What the buffers have to be like.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Need {
    /// On the graphics card. Otherwise in the memory of the computer.
    pub on_card: bool,
    /// There are two more blocks to say when a frame is ready and when it was read.
    pub timeline: bool,
    pub blocks: i32,
    /// Only for the memory of the computer: the bytes in a row, and in all.
    pub stride: i32,
    pub size: i32,
}

#[derive(Debug)]
pub struct Stream {
    choice: Choice,
    size: [i32; 2],
    /// What the graphics card can draw into: the kernel's number.
    format: u32,
    /// Those that nobody has failed with.
    modifiers: Vec<u64>,
    /// Those that the other side can handle.
    received: Vec<u64>,
    on_card: bool,
    buffer: Option<Buffer>,
    pub frames: Frames,
}

impl Stream {
    pub fn new(size: [i32; 2]) -> Self {
        Stream { choice: Choice::default(), size, format: 0, modifiers: vec![], received: vec![], on_card: false, buffer: None, frames: Frames::default() }
    }

    /// Chooses a format out of those that the graphics card can draw into. `own` are the modifiers for the one that the
    /// source has, and `usual` are those for ARGB. Converting is better than taking the way through the computer's memory.
    pub fn choose(&mut self, source: u32, own: Option<&[u64]>, usual: Option<&[u64]>) {
        let usual = || usual.map(|usual| (ARGB8888, usual));
        let (format, modifiers) = own.map(|own| (source, own)).or_else(usual).unwrap_or((source, &[UNSAID]));
        (self.format, self.modifiers) = (format, modifiers.to_vec());
    }

    /// Whether the first try to make a buffer on the graphics card worked. If not, there is nothing to offer there.
    pub fn set_on_card(&mut self, works: bool) { self.on_card = works; }

    pub fn size(&self) -> [i32; 2] { self.size }
    pub fn format(&self) -> u32 { self.format }
    pub fn modifiers(&self) -> &[u64] { &self.modifiers }
    pub fn received(&self) -> &[u64] { &self.received }

    /// Whether the source has another size now.
    pub fn resize(&mut self, size: [i32; 2]) -> bool { std::mem::replace(&mut self.size, size) != size }

    /// The most frames in 1000 seconds, and at least one: nobody can wait for a frame that never comes.
    pub fn rate(&self) -> u32 {
        match self.choice.rate {
            [0, _] | [_, 0] => FASTEST,
            [count, seconds] => (u64::from(count) * 1000 / u64::from(seconds)).clamp(1, FASTEST.into()) as u32,
        }
    }

    pub fn agree(&mut self, choice: Choice) { (self.choice, self.size) = (choice, choice.size); }

    /// The other side named these modifiers, or none if it wants the frames in the memory of the computer. Returns whether
    /// it's time for buffers. Otherwise somebody has to find out which of the modifiers it `received` works.
    pub fn receive(&mut self, modifiers: Option<&[u64]>) -> bool {
        let Some(modifiers) = modifiers else {
            self.buffer = None;
            return true;
        };
        self.received.clear();
        for modifier in modifiers {
            if !self.received.contains(modifier) {
                self.received.push(*modifier);
            }
        }
        if self.buffer.is_some_and(|buffer| buffer.size == self.size && self.received.contains(&buffer.modifier)) {
            return true;
        }
        // Only if there is nothing else
        if self.received.len() > 1 {
            self.received.retain(|&modifier| modifier != UNSAID);
        }
        false
    }

    /// What came out of trying. Modifiers that don't work are never offered again, or the other side could choose them
    /// over and over.
    pub fn tried(&mut self, buffer: Option<Buffer>) {
        self.buffer = buffer;
        if buffer.is_none() {
            self.modifiers.retain(|modifier| !self.received.contains(modifier));
        }
    }

    /// Everything to offer, the best first. `follows` if the source takes the size that the other side wants. `sure` if the
    /// buffer that was tried should come before the rest.
    pub fn offers(&self, sure: bool, follows: bool) -> impl Iterator<Item = Offer<'_>> {
        let (min, max) = if follows { (SMALLEST, LARGEST) } else { (self.size, self.size) };
        let offer = move |format, modifiers, sure| Offer { format, other: format::opaque(format), usual: self.size, min, max, modifiers, sure };
        let on_card = format::for_pipewire(self.format);
        let tried = self.buffer.as_ref().filter(|_| self.on_card && sure).map(|buffer| offer(on_card, std::slice::from_ref(&buffer.modifier), true));
        let rest = self.on_card.then(|| offer(on_card, &self.modifiers[..], false));
        tried.into_iter().chain(rest).chain([offer(BGRA, &[], false)])
    }

    pub fn need(&self) -> Need {
        if let Some(buffer) = self.buffer {
            return Need { on_card: true, timeline: buffer.timeline, blocks: buffer.planes, ..Need::default() };
        }
        let [width, height] = self.size;
        // Rows start at multiples of four bytes
        let stride = width.wrapping_mul(format::bytes_per_pixel(self.choice.format)).wrapping_add(3) & !3;
        Need { blocks: 1, stride, size: stride.wrapping_mul(height), ..Need::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{BGRX, RGB, RGBA, RGBX};
    use facet_gpu::format::{ABGR8888, NV12};

    const SIZE: [i32; 2] = [1920, 1080];

    fn stream() -> Stream {
        let mut stream = Stream::new(SIZE);
        stream.choose(ARGB8888, Some(&[1, 2, 3, UNSAID]), None);
        stream.set_on_card(true);
        stream
    }

    fn buffer(modifier: u64) -> Buffer { Buffer { planes: 2, size: SIZE, modifier, timeline: true } }

    #[test]
    fn the_first_format() {
        let mut stream = Stream::new(SIZE);
        stream.choose(ABGR8888, Some(&[5]), Some(&[6]));
        assert_eq!((stream.format(), stream.modifiers()), (ABGR8888, &[5][..]));
        stream.choose(ABGR8888, None, Some(&[6]));
        assert_eq!((stream.format(), stream.modifiers()), (ARGB8888, &[6][..]));
        stream.choose(ABGR8888, None, None);
        assert_eq!((stream.format(), stream.modifiers()), (ABGR8888, &[UNSAID][..]));
        stream.choose(ABGR8888, Some(&[]), Some(&[6]));
        assert_eq!((stream.format(), stream.modifiers()), (ABGR8888, &[][..]));
    }

    #[test]
    fn offers_in_order() {
        let mut stream = stream();
        let all = |stream: &Stream, sure| stream.offers(sure, false).map(|o| (o.format, o.other, o.modifiers.to_vec(), o.sure)).collect::<Vec<_>>();
        let (card, memory) = ((BGRA, BGRX, vec![1, 2, 3, UNSAID], false), (BGRA, BGRX, vec![], false));
        assert_eq!(all(&stream, false), [card.clone(), memory.clone()]);
        // Nothing was tried yet
        assert_eq!(all(&stream, true), [card.clone(), memory.clone()]);
        stream.tried(Some(buffer(2)));
        assert_eq!(all(&stream, true), [(BGRA, BGRX, vec![2], true), card.clone(), memory.clone()]);
        assert_eq!(all(&stream, false), [card, memory.clone()]);
        stream.set_on_card(false);
        assert_eq!(all(&stream, true), [memory]);
        stream.choose(ABGR8888, None, None);
        stream.set_on_card(true);
        assert_eq!(stream.offers(false, false).map(|o| (o.format, o.other)).collect::<Vec<_>>(), [(RGBA, RGBX), (BGRA, BGRX)]);
        stream.choose(NV12, Some(&[]), None);
        assert_eq!(stream.offers(false, false).map(|o| (o.format, o.other)).collect::<Vec<_>>(), [(23, 0), (BGRA, BGRX)]);
    }

    #[test]
    fn sizes() {
        let mut stream = stream();
        let of = |stream: &Stream, follows| stream.offers(false, follows).map(|o| (o.usual, o.min, o.max)).collect::<Vec<_>>();
        assert_eq!(of(&stream, false), [(SIZE, SIZE, SIZE); 2]);
        assert_eq!(of(&stream, true), [(SIZE, SMALLEST, LARGEST); 2]);
        assert!(!stream.resize(SIZE) && stream.resize([30, 20]) && !stream.resize([30, 20]));
        assert_eq!(of(&stream, false)[0].0, [30, 20]);
    }

    #[test]
    fn finding_a_modifier() {
        let mut stream = stream();
        stream.agree(Choice { size: SIZE, ..Choice::default() });
        assert!(!stream.receive(Some(&[3, UNSAID, 3, 2])));
        assert_eq!(stream.received(), [3, 2]);
        stream.tried(None);
        assert_eq!(stream.modifiers(), [1, UNSAID]);
        // It's the only one
        assert!(!stream.receive(Some(&[UNSAID, UNSAID])));
        assert_eq!(stream.received(), [UNSAID]);
        assert!(!stream.receive(Some(&[1])));
        stream.tried(Some(buffer(1)));
        assert_eq!(stream.modifiers(), [1, UNSAID]);
        assert!(stream.receive(Some(&[4, 1])) && stream.receive(Some(&[1])));
        assert!(!stream.receive(Some(&[4])) && !stream.receive(Some(&[])));
        // Another size needs another try
        stream.agree(Choice { size: [100, 100], ..Choice::default() });
        assert!(!stream.receive(Some(&[1])));
    }

    #[test]
    fn the_memory_of_the_computer() {
        let mut stream = stream();
        stream.tried(Some(buffer(1)));
        assert_eq!(stream.need(), Need { on_card: true, timeline: true, blocks: 2, stride: 0, size: 0 });
        assert!(stream.receive(None));
        assert_eq!(stream.need(), Need { blocks: 1, stride: 7680, size: 7680 * 1080, ..Need::default() });
        stream.agree(Choice { size: [5, 3], format: RGB, ..Choice::default() });
        assert_eq!(stream.need(), Need { blocks: 1, stride: 16, size: 48, ..Need::default() });
    }

    #[test]
    fn rates() {
        let mut stream = stream();
        assert_eq!(stream.rate(), FASTEST);
        for (rate, expected) in [([60, 1], 60000), ([60000, 1001], 59940), ([0, 1], FASTEST), ([1, 0], FASTEST), ([5000, 1], FASTEST), ([1, 1000], 1), ([1, 1001], 1), ([6_000_000, 100_000], 60000), ([4294968, 1], FASTEST), ([u32::MAX, 1], FASTEST)] {
            stream.agree(Choice { rate, ..Choice::default() });
            assert_eq!(stream.rate(), expected);
        }
    }
}
