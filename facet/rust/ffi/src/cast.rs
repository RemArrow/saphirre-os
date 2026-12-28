// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, room, slice};
use facet_cast::area::{self, Best, Screen};
use facet_cast::frame::{self, Mark};
use facet_cast::stream::{Buffer, Choice, Need};
use facet_cast::{Stream, format};
use facet_geometry::{Point, Rect};

/// A list of modifiers, or none at all if `data` is null.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Modifiers {
    data: *const u64,
    len: usize,
}

impl From<&[u64]> for Modifiers {
    // A list without anything in it still has an address
    fn from(all: &[u64]) -> Self { Modifiers { data: all.as_ptr(), len: all.len() } }
}

impl Modifiers {
    /// # Safety
    /// `data` must point to `len` values for as long as the slice is in use, or be null.
    unsafe fn list<'a>(self) -> Option<&'a [u64]> { (!self.data.is_null()).then(|| unsafe { slice(self.data, self.len) }) }
}

/// Something to try: whether a buffer like this works.
#[repr(C)]
pub struct Try {
    size: [i32; 2],
    format: u32,
    modifiers: Modifiers,
}

fn attempt(stream: &Stream, modifiers: &[u64]) -> Try { Try { size: stream.size(), format: stream.format(), modifiers: modifiers.into() } }

#[repr(C)]
pub struct Offer {
    format: u32,
    other: u32,
    usual: [i32; 2],
    min: [i32; 2],
    max: [i32; 2],
    modifiers: Modifiers,
    sure: bool,
}

#[unsafe(no_mangle)]
extern "C" fn facet_cast_new(size: &[i32; 2]) -> Box<Stream> { Box::new(Stream::new(*size)) }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_free(_stream: Option<Box<Stream>>) {}

/// # Safety
/// The modifiers must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_cast_choose(stream: &mut Stream, source: u32, own: Modifiers, usual: Modifiers) -> Try {
    unsafe { stream.choose(source, own.list(), usual.list()) };
    attempt(stream, stream.modifiers())
}

#[unsafe(no_mangle)]
extern "C" fn facet_cast_set_on_card(stream: &mut Stream, works: bool) { stream.set_on_card(works); }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_resize(stream: &mut Stream, size: &[i32; 2]) -> bool { stream.resize(*size) }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_rate(stream: &Stream) -> u32 { stream.rate() }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_agree(stream: &mut Stream, choice: &Choice) { stream.agree(*choice); }

/// # Safety
/// The modifiers must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_cast_receive(stream: &mut Stream, modifiers: Modifiers, attempted: &mut Out<Try>) -> bool {
    let is_time = stream.receive(unsafe { modifiers.list() });
    attempted.write(attempt(stream, stream.received()));
    is_time
}

#[unsafe(no_mangle)]
extern "C" fn facet_cast_tried(stream: &mut Stream, buffer: Option<&Buffer>) { stream.tried(buffer.copied()); }

/// Returns how many offers there are.
#[unsafe(no_mangle)]
extern "C" fn facet_cast_offers(stream: &Stream, sure: bool, follows: bool, offers: &mut [Out<Offer>; 3]) -> usize {
    let all = stream.offers(sure, follows).map(|o| Offer { format: o.format, other: o.other, usual: o.usual, min: o.min, max: o.max, modifiers: o.modifiers.into(), sure: o.sure });
    offers.iter_mut().zip(all).map(|(place, offer)| place.write(offer)).count()
}

#[unsafe(no_mangle)]
extern "C" fn facet_cast_need(stream: &Stream) -> Need { stream.need() }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_format(pipewire: u32) -> u32 { format::for_kernel(pipewire) }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_add_buffer(stream: &mut Stream, buffer: usize) { stream.frames.add_buffer(buffer); }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_remove_buffer(stream: &mut Stream, buffer: usize) { stream.frames.remove_buffer(buffer); }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_draw(stream: &mut Stream, buffer: usize) -> i32 { stream.frames.draw(buffer) }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_depends_on_pointer(stream: &Stream, news: u32) -> bool { stream.frames.depends_on_pointer(news) }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_add(stream: &mut Stream, news: u32) { stream.frames.add(news); }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_forget(stream: &mut Stream) { stream.frames.forget(); }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_has_picture(stream: &Stream, mode: u32) -> bool { stream.frames.has_picture(mode) }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_pointer_changed(stream: &mut Stream) { stream.frames.pointer_changed(); }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_show_pointer(stream: &mut Stream, there: bool) { stream.frames.show_pointer(there); }

#[unsafe(no_mangle)]
extern "C" fn facet_cast_mark(stream: &mut Stream, at: Point, tip: Point, size: Point, scale: f64, room: i32) -> Mark {
    stream.frames.mark(at, tip, size, scale, [room; 2])
}

/// # Safety
/// `parts` must point to `len` rectangles, and `into` needs room for `count`, which only this function uses.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_cast_news(parts: *const Rect<i32>, len: usize, around: &Rect<i32>, most: usize, into: *mut Rect<i32>, count: usize) {
    let (parts, places) = unsafe { (slice(parts, len), room(into, count)) };
    for (place, part) in places.iter_mut().zip(frame::news(parts, around, most, count)) {
        place.write(part);
    }
}

/// # Safety
/// `screens` must point to `len` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_cast_best(area: &Rect<i32>, screens: *const Screen, len: usize) -> Best { area::best(area, unsafe { slice(screens, len) }) }
