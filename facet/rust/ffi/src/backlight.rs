use crate::{slice, slice_mut};
use facet_displays::backlight::{self, Backlight, Display};

/// A display or a backlight.
#[repr(C)]
pub struct Lit {
    internal: bool,
    cable: bool,
    edid: *const u8,
    len: usize,
}

/// Writes the number of its display for each backlight to `found`, or -1.
///
/// # Safety
/// `displays` must point to `count` displays, `backlights` and `found` to `len` elements, and each `edid` to its bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_backlight_assign(displays: *const Lit, count: usize, backlights: *const Lit, found: *mut isize, len: usize) {
    let (displays, backlights) = unsafe { (slice(displays, count), slice(backlights, len)) };
    let edid = |lit: &Lit| unsafe { slice(lit.edid, lit.len) };
    let displays: Vec<_> = displays.iter().map(|lit| Display { internal: lit.internal, cable: lit.cable, edid: edid(lit) }).collect();
    let backlights: Vec<_> = backlights.iter().map(|lit| Backlight { internal: lit.internal, cable: lit.cable, edid: edid(lit) }).collect();
    for (found, display) in unsafe { slice_mut(found, len) }.iter_mut().zip(backlight::assign(&displays, &backlights)) {
        *found = display.map_or(-1, |display| display as isize);
    }
}
