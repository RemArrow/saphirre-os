use crate::{Out, slice};
use facet_displays::comeback::{self, State};
use facet_displays::held::{self, Turn};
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

#[repr(C)]
pub struct HeldScreen {
    turns: i32,
    is_internal: bool,
    is_enabled: bool,
    is_on: bool,
    follows_light: bool,
}

/// # Safety
/// `screens` must point to `len` of them.
unsafe fn held_screens(screens: *const HeldScreen, len: usize) -> Vec<held::Screen> {
    let screens = unsafe { slice(screens, len) };
    screens.iter().map(|&HeldScreen { turns, is_internal, is_enabled, is_on, follows_light }| held::Screen { is_internal, is_enabled, is_on, follows_light, turns }).collect()
}

/// # Safety
/// `screens` must point to `len` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_display_follows_turns(screens: *const HeldScreen, len: usize, is_tablet: bool) -> bool {
    held::follows_turns(&unsafe { held_screens(screens, len) }, is_tablet)
}

/// # Safety
/// `screens` must point to `len` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_display_follows_light(screens: *const HeldScreen, len: usize) -> bool { held::follows_light(&unsafe { held_screens(screens, len) }) }

/// By how many quarters to turn the picture, -1 for the way that the user has set it to, or -2 if it stays as it is.
#[unsafe(no_mangle)]
extern "C" fn facet_display_turn(follows_turns: bool, side: i32) -> i32 {
    match held::turn(follows_turns, side) {
        Turn::Quarters(quarters) => i32::from(quarters),
        Turn::Chosen => -1,
        Turn::Stay => -2,
    }
}

/// # Safety
/// `screens` must point to `len` rectangles.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_display_neighbor(screens: *const Rect<i32>, len: usize, from: usize, direction: Direction, wrap: bool) -> usize {
    neighbors::neighbor(unsafe { slice(screens, len) }, from, direction, wrap)
}

#[unsafe(no_mangle)]
extern "C" fn facet_display_goes_back(now: &State, saved: &State, placed: Option<&State>, gone: bool) -> bool { comeback::goes_back(now, saved, placed, gone) }
