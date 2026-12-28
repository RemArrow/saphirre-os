// SPDX-FileCopyrightText: 2006-2007 Rivo Laks <rivolaks@hot.ee>
// SPDX-FileCopyrightText: 2010, 2011 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where vertices go in a buffer of the graphics card, which reads some of them while we write the next.
use std::collections::VecDeque;

/// Shared by all buffers that change. A smaller one would have to be replaced too often.
const SMALLEST: usize = 32 * 1024;
const SMALLEST_LASTING: usize = 128 * 1024;
/// How many frames say how much room one needs.
const FRAMES: usize = 4;

/// What OpenGL can do for a buffer that stays mapped. A fence is passed when the graphics card is done with everything that it
/// was told before.
pub trait Card {
    /// Nothing if the graphics card was reset.
    fn fence(&mut self) -> Option<usize>;
    fn has_passed(&mut self, fence: usize) -> bool;
    /// Returns whether it is passed now.
    fn wait(&mut self, fence: usize) -> bool;
    fn delete(&mut self, fence: usize);
    /// Throws the old buffer away, if there is one, and makes one of this size.
    fn renew(&mut self, size: usize);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fence {
    name: usize,
    /// Once it is passed, everything up to here is free. See [`Room::free_until`].
    end: isize,
}

/// How the next vertices get into a buffer that is mapped for them, or written with a command.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub offset: isize,
    pub size: usize,
    /// How big the buffer has to become first, or -1 if it can stay. The graphics card then gives it new memory.
    pub renew: isize,
    /// Begins again at the start, where the graphics card may still read. The driver has to find other memory for it.
    pub starts_over: bool,
}

#[derive(Debug, Default)]
pub struct Room {
    size: usize,
    /// What was given out last, until it is written.
    mapped: usize,
    next: isize,
    /// Where the vertices begin that were written last.
    written: isize,
    /// The graphics card reads nothing between `next` and this. It counts on behind the end of the buffer, where the start of
    /// the buffer comes again.
    free_until: isize,
    fences: VecDeque<Fence>,
    frame: usize,
    frames: [usize; FRAMES],
    oldest_frame: usize,
}

impl Room {
    pub fn written(&self) -> isize { self.written }

    /// How big one frame is, going by the last ones.
    fn average(&self) -> usize { self.frames.iter().sum::<usize>() / FRAMES }

    pub fn drop_fences(&mut self, card: &mut impl Card) { self.fences.drain(..).for_each(|fence| card.delete(fence.name)); }

    fn ask(&mut self, size: usize) {
        self.mapped = size;
        self.frame += size;
    }

    fn end(&self, size: usize) -> usize { self.next as usize + size }

    /// Room in a buffer that stays mapped. Waits for the graphics card if it has to, and finds nothing if that doesn't help.
    pub fn lasting(&mut self, size: usize, card: &mut impl Card) -> Option<isize> {
        self.ask(size);
        if size > self.size {
            self.drop_fences(card);
            self.size = (size * 2).max(self.average() * 3).max(SMALLEST_LASTING);
            card.renew(self.size);
            (self.next, self.free_until) = (0, self.size as isize);
        }
        if self.end(size) > self.size {
            let name = card.fence()?;
            let round = self.size as isize;
            self.next = 0;
            self.free_until -= round;
            self.fences.iter_mut().for_each(|fence| fence.end -= round);
            self.fences.push_back(Fence { name, end: round });
        }
        let end = self.end(size) as isize;
        (end <= self.free_until || self.wait(end, card)).then_some(self.next)
    }

    fn wait(&mut self, end: isize, card: &mut impl Card) -> bool {
        while let Some(fence) = self.fences.pop_front_if(|fence| fence.end < end) {
            card.delete(fence.name);
        }
        // There may be none left after the graphics card was reset.
        let Some(fence) = self.fences.front().copied() else { return false };
        if !card.has_passed(fence.name) && !card.wait(fence.name) {
            return false;
        }
        self.pass(card);
        true
    }

    fn pass(&mut self, card: &mut impl Card) {
        if let Some(fence) = self.fences.pop_front() {
            card.delete(fence.name);
            self.free_until = fence.end;
        }
    }

    /// Room in a buffer that gets mapped only for this.
    pub fn mapped(&mut self, size: usize, is_static: bool) -> Place {
        self.ask(size);
        let (is_full, renew) = (self.end(size) > self.size, if size > self.size { self.renewed(size, is_static) } else { -1 });
        if is_full {
            self.next = 0;
        }
        Place { offset: self.next, size, renew, starts_over: is_full && renew < 0 }
    }

    /// Only takes note of how much it is. It gets its place when it is written, see [`Room::copied`] and [`Room::replaced`].
    pub fn postponed(&mut self, size: usize) { self.ask(size); }

    fn renewed(&mut self, size: usize, is_static: bool) -> isize {
        self.size = if is_static { size } else { size.max(SMALLEST) };
        self.size as isize
    }

    /// What was mapped is written.
    pub fn unmapped(&mut self) {
        self.written = self.next;
        // Some graphics cards, such as Mali, want vertices to begin at a multiple of 8.
        self.next += self.mapped.next_multiple_of(8) as isize;
        self.mapped = 0;
    }

    /// Room in a buffer that vertices are copied to with a command.
    pub fn copied(&mut self, is_static: bool) -> Place {
        let (size, mut renew) = (self.mapped, -1);
        if self.end(size) > self.size {
            renew = self.renewed(size, is_static);
            self.next = 0;
        }
        self.unmapped();
        Place { offset: self.written, size, renew, starts_over: false }
    }

    /// The vertices are all there is in the buffer now. Returns how big they are.
    pub fn replaced(&mut self) -> usize {
        self.written = 0;
        std::mem::take(&mut self.mapped)
    }

    /// The end of a frame in a buffer that stays mapped. Returns whether the buffer is too small now and has to go.
    pub fn end_frame(&mut self, card: &mut impl Card) -> bool {
        if self.frame == 0 {
            return false;
        }
        self.frames[self.oldest_frame] = std::mem::take(&mut self.frame);
        self.oldest_frame = (self.oldest_frame + 1) % FRAMES;
        // Two frames should fit, the one that is drawn and the next.
        let is_small = self.average() > self.size / 2;
        if is_small {
            self.drop_fences(card);
            (self.size, self.next) = (0, 0);
        } else if let Some(name) = card.fence() {
            self.fences.push_back(Fence { name, end: self.next + self.size as isize });
        }
        is_small
    }

    /// Finds out how far the graphics card is. The last fence stays, there has to be one to wait for.
    pub fn begin_frame(&mut self, card: &mut impl Card) {
        while self.fences.len() > 1 && card.has_passed(self.fences[0].name) {
            self.pass(card);
        }
    }
}

/// How many squares there should be corners for, if `now` aren't enough for `wanted`.
pub fn squares(now: usize, wanted: usize) -> usize {
    let mut room = now.max(512);
    while room < wanted {
        room *= 2;
    }
    room
}

/// The corners of the two triangles of each square. With 16 bits, more than 16384 squares can't be told apart.
pub fn corners() -> impl Iterator<Item = u16> {
    (0..=u16::MAX).step_by(4).cycle().flat_map(|first| [1, 0, 3, 3, 2, 1].map(|corner| first + corner))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        made: usize,
        passed: Vec<usize>,
        deleted: Vec<usize>,
        sizes: Vec<usize>,
        is_reset: bool,
        is_stuck: bool,
        waits: usize,
    }

    impl Card for Fake {
        fn fence(&mut self) -> Option<usize> {
            self.made += 1;
            (!self.is_reset).then_some(self.made)
        }
        fn has_passed(&mut self, fence: usize) -> bool { self.passed.contains(&fence) }
        fn wait(&mut self, _: usize) -> bool {
            self.waits += 1;
            !self.is_stuck
        }
        fn delete(&mut self, fence: usize) { self.deleted.push(fence); }
        fn renew(&mut self, size: usize) { self.sizes.push(size); }
    }

    fn put(room: &mut Room, size: usize, card: &mut Fake) -> Option<isize> {
        let place = room.lasting(size, card)?;
        room.unmapped();
        Some(place)
    }

    #[test]
    fn round_and_round() {
        let (mut room, mut card) = (Room::default(), Fake::default());
        assert_eq!([put(&mut room, 60_001, &mut card), put(&mut room, 60_000, &mut card)], [Some(0), Some(60_008)]);
        assert_eq!((card.sizes.as_slice(), room.written()), (&[SMALLEST_LASTING][..], 60_008));
        assert!(!room.end_frame(&mut card));
        // Only the fence at the end of the buffer says that its start is free, and the one of the frame comes before it.
        assert_eq!(put(&mut room, 60_000, &mut card), Some(0));
        assert_eq!((card.made, card.waits, card.deleted.as_slice(), room.free_until), (2, 1, &[1][..], 120_008));
        assert_eq!(put(&mut room, 60_000, &mut card), Some(60_000));
        assert_eq!(card.waits, 1);
    }

    #[test]
    fn grows_with_the_frames() {
        let (mut room, mut card) = (Room::default(), Fake::default());
        assert!(!room.end_frame(&mut card) && card.made == 0);
        for expected in [false, false, true] {
            (0..5).for_each(|_| assert!(put(&mut room, 20_000, &mut card).is_some()));
            assert_eq!(room.end_frame(&mut card), expected);
        }
        assert_eq!(room.fences.len(), 0);
        assert_eq!((put(&mut room, 8, &mut card), card.sizes.as_slice()), (Some(0), &[SMALLEST_LASTING, 225_000][..]));
        assert_eq!((put(&mut room, 200_000, &mut card), card.sizes.last()), (Some(8), Some(&225_000)));
        assert_eq!((put(&mut room, 300_000, &mut card), card.sizes.last()), (Some(0), Some(&600_000)));
    }

    #[test]
    fn a_reset() {
        let (mut room, mut card) = (Room::default(), Fake::default());
        put(&mut room, 100_000, &mut card);
        card.is_reset = true;
        assert_eq!((put(&mut room, 150_000, &mut card), room.next), (None, 100_000));
        card = Fake { is_stuck: true, ..Fake::default() };
        assert_eq!((put(&mut room, 150_000, &mut card), card.waits, room.fences.len()), (None, 1, 1));
        // Everything that is behind what is wanted goes, and then there is nothing to wait for.
        room.fences[0].end = 10;
        assert_eq!((put(&mut room, 150_000, &mut card), card.deleted.as_slice(), card.waits), (None, &[1][..], 1));
    }

    #[test]
    fn frames_begin() {
        let (mut room, mut card) = (Room::default(), Fake { passed: vec![1, 2, 3], ..Fake::default() });
        for _ in 0..3 {
            put(&mut room, 1000, &mut card);
            room.end_frame(&mut card);
        }
        room.begin_frame(&mut card);
        assert_eq!((card.deleted.as_slice(), room.fences.len(), room.free_until), (&[1, 2][..], 1, 2000 + SMALLEST_LASTING as isize));
    }

    #[test]
    fn mapped_for_a_moment() {
        let mut room = Room::default();
        assert_eq!(room.mapped(20_001, false), Place { offset: 0, size: 20_001, renew: SMALLEST as isize, starts_over: false });
        room.unmapped();
        assert_eq!(room.mapped(12_760, false), Place { offset: 20_008, size: 12_760, renew: -1, starts_over: false });
        assert_eq!(room.mapped(12_761, false), Place { offset: 0, size: 12_761, renew: -1, starts_over: true });
        assert_eq!(room.mapped(40_000, true), Place { offset: 0, size: 40_000, renew: 40_000, starts_over: false });
    }

    #[test]
    fn copied_by_a_command() {
        let mut room = Room::default();
        let mut copy = |size| {
            room.postponed(size);
            room.copied(false)
        };
        assert_eq!([copy(30_000), copy(2_768)].map(|place| (place.offset, place.renew)), [(0, SMALLEST as isize), (30_000, -1)]);
        assert_eq!([copy(1), copy(50_000)].map(|place| (place.offset, place.renew)), [(0, SMALLEST as isize), (0, 50_000)]);
        room.postponed(7);
        assert_eq!((room.replaced(), room.written(), room.mapped), (7, 0, 0));
    }

    #[test]
    fn corners_of_squares() {
        assert_eq!([squares(0, 1), squares(512, 513), squares(512, 5000), squares(1024, 3)], [512, 1024, 8192, 1024]);
        assert_eq!(corners().take(12).collect::<Vec<_>>(), [1, 0, 3, 3, 2, 1, 5, 4, 7, 7, 6, 5]);
        assert_eq!(corners().skip(16384 * 6 - 1).take(2).collect::<Vec<_>>(), [65533, 1]);
    }
}
