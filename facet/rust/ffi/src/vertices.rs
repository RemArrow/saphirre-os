// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::room;
use facet_gpu::vertices::{self, Card, Place, Room};
use std::ffi::c_void;

/// What OpenGL calls fences are pointers to things that only it knows, so here they are numbers.
#[repr(C)]
pub struct RawCard {
    context: *mut c_void,
    fence: extern "C" fn() -> usize,
    has_passed: extern "C" fn(usize) -> bool,
    wait: extern "C" fn(usize) -> bool,
    delete_fence: extern "C" fn(usize),
    renew: extern "C" fn(*mut c_void, usize),
}

struct Shell<'a>(&'a RawCard);

impl Card for Shell<'_> {
    fn fence(&mut self) -> Option<usize> { Some((self.0.fence)()).filter(|fence| *fence != 0) }
    fn has_passed(&mut self, fence: usize) -> bool { (self.0.has_passed)(fence) }
    fn wait(&mut self, fence: usize) -> bool { (self.0.wait)(fence) }
    fn delete(&mut self, fence: usize) { (self.0.delete_fence)(fence); }
    fn renew(&mut self, size: usize) { (self.0.renew)(self.0.context, size); }
}

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_new() -> Box<Room> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_free(_: Option<Box<Room>>) {}

/// Returns -1 if there is none.
#[unsafe(no_mangle)]
extern "C" fn facet_vertices_lasting(room: &mut Room, size: usize, card: &RawCard) -> isize { room.lasting(size, &mut Shell(card)).unwrap_or(-1) }

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_mapped(room: &mut Room, size: usize, is_static: bool) -> Place { room.mapped(size, is_static) }

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_unmapped(room: &mut Room) { room.unmapped(); }

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_postponed(room: &mut Room, size: usize) { room.postponed(size); }

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_copied(room: &mut Room, is_static: bool) -> Place { room.copied(is_static) }

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_replaced(room: &mut Room) -> usize { room.replaced() }

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_written(room: &Room) -> isize { room.written() }

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_begin_frame(room: &mut Room, card: &RawCard) { room.begin_frame(&mut Shell(card)); }

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_end_frame(room: &mut Room, card: &RawCard) -> bool { room.end_frame(&mut Shell(card)) }

#[unsafe(no_mangle)]
extern "C" fn facet_vertices_drop_fences(room: &mut Room, card: &RawCard) { room.drop_fences(&mut Shell(card)); }

#[unsafe(no_mangle)]
extern "C" fn facet_squares(now: usize, wanted: usize) -> usize { vertices::squares(now, wanted) }

/// # Safety
/// There must be room for `len` corners.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_squares_corners(corners: *mut u16, len: usize) {
    for (place, corner) in unsafe { room(corners, len) }.iter_mut().zip(vertices::corners()) {
        place.write(corner);
    }
}
