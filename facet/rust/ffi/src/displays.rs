use crate::{Out, slice};
use facet_displays::comeback::{self, State};
use facet_displays::neighbors::{self, Direction};
use facet_displays as displays;
use facet_geometry::Rect;

/// Returns the scale, and writes how far to move the picture to `x` and `y`.
#[unsafe(no_mangle)]
extern "C" fn facet_display_mirror(
    source_width: i32, source_height: i32, source_scale: f64, target_width: i32, target_height: i32, x: &mut Out<i32>, y: &mut Out<i32>,
) -> f64 {
    let (scale, offset) = displays::mirror((source_width, source_height), source_scale, (target_width, target_height));
    x.write(offset.0);
    y.write(offset.1);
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
