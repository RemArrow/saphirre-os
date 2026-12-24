use crate::slice;
use std::ffi::c_void;

/// `pixels` points into the file.
#[repr(C)]
pub struct RawImage {
    nominal_size: u32,
    width: u32,
    height: u32,
    hotspot_x: u32,
    hotspot_y: u32,
    delay: u32,
    pixels: *const u8,
    bytes: usize,
}

/// Calls `add` with `context` for every picture.
///
/// # Safety
/// `file` must point to `len` bytes that nobody changes meanwhile.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_cursor_load(file: *const u8, len: usize, size: u32, context: *mut c_void, add: unsafe extern "C" fn(*mut c_void, &RawImage)) {
    for image in facet_cursor::load(unsafe { slice(file, len) }, size) {
        let raw = RawImage {
            nominal_size: image.nominal_size,
            width: image.width,
            height: image.height,
            hotspot_x: image.hotspot.0,
            hotspot_y: image.hotspot.1,
            delay: image.delay,
            pixels: image.pixels.as_ptr(),
            bytes: image.pixels.len(),
        };
        unsafe { add(context, &raw) };
    }
}
