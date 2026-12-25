use crate::slice;
use facet_displays::comeback::{self, State};
use facet_displays::neighbors::{self, Direction};
use facet_displays::{self as displays, Mode, Place};
use facet_geometry::Rect;

/// The number of the mode to use, or `len` if there are none. A `native_width` of 0 means that the native size isn't known.
///
/// # Safety
/// `modes` must point to `len` modes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_display_choose_mode(modes: *const Mode, len: usize, native_width: i32, native_height: i32, is_vga: bool) -> usize {
    let native = (native_width > 0).then_some((native_width, native_height));
    displays::choose_mode(unsafe { slice(modes, len) }, native, is_vga).unwrap_or(len)
}

#[unsafe(no_mangle)]
extern "C" fn facet_display_choose_scale(width: i32, height: i32, millimeters_wide: i32, millimeters_high: i32, place: Place) -> f64 {
    displays::choose_scale((width, height), (millimeters_wide, millimeters_high), place)
}

/// Returns the scale, and writes how far to move the picture to `x` and `y`.
#[unsafe(no_mangle)]
extern "C" fn facet_display_mirror(
    source_width: i32, source_height: i32, source_scale: f64, target_width: i32, target_height: i32, x: &mut i32, y: &mut i32,
) -> f64 {
    let (scale, offset) = displays::mirror((source_width, source_height), source_scale, (target_width, target_height));
    (*x, *y) = offset;
    scale
}

/// # Safety
/// `screens` must point to `len` rectangles.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_display_neighbor(screens: *const Rect<i32>, len: usize, from: usize, direction: Direction, wrap: bool) -> usize {
    neighbors::neighbor(unsafe { slice(screens, len) }, from, direction, wrap)
}

#[unsafe(no_mangle)]
extern "C" fn facet_display_goes_back(now: &State, saved: &State, placed: Option<&State>, gone: bool) -> bool { comeback::goes_back(now, saved, placed, gone) }
