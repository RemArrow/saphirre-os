use crate::slice;
use facet_geometry::quads::{self, Quad};
use std::cell::RefCell;
use std::mem::ManuallyDrop;

/// `quads` stays valid until this thread's next call; C++ copies it right away.
#[repr(C)]
pub struct RawQuads {
    quads: *const Quad,
    len: usize,
}

fn answer(work: impl FnOnce(&mut Vec<Quad>)) -> RawQuads {
    // Never freed, for the reason given in region.rs.
    thread_local!(static BUFFER: RefCell<ManuallyDrop<Vec<Quad>>> = const { RefCell::new(ManuallyDrop::new(Vec::new())) });
    BUFFER.with_borrow_mut(|buffer| {
        buffer.clear();
        work(buffer);
        RawQuads { quads: buffer.as_ptr(), len: buffer.len() }
    })
}

#[unsafe(no_mangle)]
extern "C" fn facet_quad_part(quad: &Quad, left: f64, top: f64, right: f64, bottom: f64, out: &mut Quad) {
    *out = quads::part(quad, left, top, right, bottom);
}

/// # Safety
/// `quads` must point to `len` quads.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_quads_grid(quads: *const Quad, len: usize, width: f64, height: f64) -> RawQuads {
    let quads = unsafe { slice(quads, len) };
    answer(|out| quads::grid(quads, width, height, out))
}

/// # Safety
/// `quads` must point to `len` quads.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_quads_regular_grid(quads: *const Quad, len: usize, columns: i32, rows: i32) -> RawQuads {
    let quads = unsafe { slice(quads, len) };
    answer(|out| quads::regular_grid(quads, columns, rows, out))
}

/// # Safety
/// `quads` must point to `len` quads.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_quads_split(quads: *const Quad, len: usize, at: f64, vertical: bool) -> RawQuads {
    let quads = unsafe { slice(quads, len) };
    answer(|out| quads::split(quads, at, vertical, out))
}
