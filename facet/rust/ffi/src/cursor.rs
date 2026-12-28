use crate::text::Utf16;
use crate::{Out, slice};
use facet_cursor::theme::{self, Found, Theme};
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

/// Something in the folder of a theme. The names are bytes, as the kernel has them.
#[repr(C)]
pub struct ThemeFile {
    name: *const u8,
    name_len: usize,
    target: *const u8,
    target_len: usize,
    is_link: bool,
    has_target: bool,
}

#[unsafe(no_mangle)]
extern "C" fn facet_theme_new() -> Box<Theme> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_theme_free(_theme: Option<Box<Theme>>) {}

/// Calls `add` with `context` and the place in the list for everything that has a file of its own.
///
/// # Safety
/// `files` must point to `len` of them, and all their names must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_theme_add(theme: &mut Theme, files: *const ThemeFile, len: usize, context: *mut c_void, add: unsafe extern "C" fn(*mut c_void, usize)) {
    let found = |file: &ThemeFile| Found {
        name: unsafe { slice(file.name, file.name_len) },
        is_link: file.is_link,
        target: file.has_target.then(|| unsafe { slice(file.target, file.target_len) }),
    };
    let folder: Vec<_> = unsafe { slice(files, len) }.iter().map(found).collect();
    theme.add(&folder, |i| unsafe { add(context, i) });
}

/// The number of the file for this name, counted in the order in which they were added, or -1.
///
/// # Safety
/// `name` must point to `len` bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_theme_find(theme: &Theme, name: *const u8, len: usize) -> isize {
    theme.find(unsafe { slice(name, len) }).map_or(-1, |file| file as isize)
}

#[unsafe(no_mangle)]
extern "C" fn facet_theme_is_empty(theme: &Theme) -> bool { theme.is_empty() }

#[repr(C)]
pub struct Drawing {
    file: Utf16,
    nominal_size: f64,
    hotspot_x: f64,
    hotspot_y: f64,
    delay: i32,
}

/// Calls `add` with `context` for every picture that a `metadata.json` lists, until that returns false. Returns false then, or if
/// the file is broken.
///
/// # Safety
/// `file` must point to `len` bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_theme_drawings(file: *const u8, len: usize, context: *mut c_void, add: unsafe extern "C" fn(*mut c_void, &Drawing) -> bool) -> bool {
    theme::drawings(unsafe { slice(file, len) }).is_some_and(|all| {
        all.iter().all(|one| {
            let raw = Drawing { file: one.file.0.as_slice().into(), nominal_size: one.nominal_size, hotspot_x: one.hotspot.0, hotspot_y: one.hotspot.1, delay: one.delay };
            unsafe { add(context, &raw) }
        })
    })
}

#[repr(C)]
pub struct Drawn {
    scale: f64,
    width: i32,
    height: i32,
}

/// Returns false if the pictures of this cursor get too large. `used` belongs to all pictures of one cursor and begins with 0.
#[unsafe(no_mangle)]
extern "C" fn facet_theme_drawn(width: i32, height: i32, nominal_size: f64, wanted_size: i32, ratio: f64, used: &mut u64, drawn: &mut Out<Drawn>) -> bool {
    let answer = theme::drawn((width, height), nominal_size, wanted_size, ratio, used);
    if let Some((scale, (width, height))) = answer {
        drawn.write(Drawn { scale, width, height });
    }
    answer.is_some()
}
