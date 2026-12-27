use crate::slice;
use facet_geometry::Rect;
use facet_placement::{self as placement, Gravity, Other, Side, Stagger, Zones};

/// # Safety
/// `others` must point to `len` windows. Writes the place to `x` and `y`.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_place_smart(width: f64, height: f64, area: &Rect<f64>, others: *const Other, len: usize, x: &mut i32, y: &mut i32) {
    (*x, *y) = placement::smart((width, height), area, unsafe { slice(others, len) });
}

/// # Safety
/// `others` must point to `len` windows, the one at the bottom first.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_place_cascade(window: &Rect<f64>, area: &Rect<f64>, x: f64, y: f64, others: *const Other, len: usize) -> Rect<f64> {
    placement::cascade(window, area, (x, y), unsafe { slice(others, len) })
}

#[unsafe(no_mangle)]
extern "C" fn facet_place_staggered(stagger: &mut Stagger, width: f64, height: f64, area: &Rect<i32>, x: &mut i32, y: &mut i32) {
    (*x, *y) = stagger.next((width, height), area);
}

/// # Safety
/// `others` must point to `len` windows.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_place_pack(
    window: &Rect<f64>, area: &Rect<f64>, beyond: &Rect<f64>, others: *const Other, len: usize, side: Side, from: f64, before: bool,
) -> f64 {
    placement::pack(window, area, beyond, unsafe { slice(others, len) }, side, from, before)
}

/// Writes the new position to `x` and `y`.
///
/// # Safety
/// `others` must point to `len` rectangles.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_snap_position(
    window: &Rect<f64>, area: &Rect<f64>, others: *const Rect<f64>, len: usize, zones: &Zones, adjust: f64, maximized_x: bool, maximized_y: bool,
    unrestricted: bool, x: &mut f64, y: &mut f64,
) {
    (*x, *y) = placement::snap_position(window, area, unsafe { slice(others, len) }, zones, adjust, [maximized_x, maximized_y], unrestricted);
}

/// # Safety
/// `others` must point to `len` rectangles.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_snap_size(
    window: &Rect<f64>, area: &Rect<f64>, others: *const Rect<f64>, len: usize, zones: &Zones, gravity: Gravity,
) -> Rect<f64> {
    placement::snap_size(window, area, unsafe { slice(others, len) }, zones, gravity)
}
