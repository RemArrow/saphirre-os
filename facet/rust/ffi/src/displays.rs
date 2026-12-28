use crate::text::Utf16;
use crate::{room, slice};
use facet_displays::comeback::{self, State};
use facet_displays::held::{self, Turn};
use facet_displays::neighbors::{self, Direction};
use facet_displays::{self as displays, Shown};
use facet_geometry::Rect;

/// A display that may show the picture of another one. The size is in pixels, as people see it.
#[repr(C)]
pub struct Mirroring {
    uuid: Utf16,
    source: Utf16,
    scale: f64,
    width: i32,
    height: i32,
    enabled: bool,
}

#[repr(C)]
pub struct Mirrored {
    scale: f64,
    x: i32,
    y: i32,
}

/// Writes for all displays that are switched on how large everything is, and how far to move the picture.
///
/// # Safety
/// `displays` must point to `len` of them, whose texts are there, and `mirrored` needs room for as many answers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_display_mirrors(displays: *const Mirroring, len: usize, mirrored: *mut Mirrored) {
    let shown = |display: &Mirroring| Shown {
        uuid: unsafe { display.uuid.letters() },
        source: unsafe { display.source.letters() },
        scale: display.scale,
        size: (display.width, display.height),
        enabled: display.enabled,
    };
    let displays: Vec<_> = unsafe { slice(displays, len) }.iter().map(shown).collect();
    for (place, answer) in unsafe { room(mirrored, len) }.iter_mut().zip(displays::mirrors(&displays)) {
        if let Some((scale, (x, y))) = answer {
            place.write(Mirrored { scale, x, y });
        }
    }
}

/// The number of the side that is up, 0 if nobody knows.
///
/// # Safety
/// `name` must point to `len` numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_display_side(name: *const u16, len: usize) -> i32 { held::side(unsafe { slice(name, len) }) }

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
