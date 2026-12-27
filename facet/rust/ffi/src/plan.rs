use crate::slice;
use facet_geometry::{Point, Rect};
use facet_placement::drag::Size;
use facet_placement::plan::{self, Corner, Newcomer, Parent, Plan, Way};

/// # Safety
/// `parents` must point to `len` windows.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_plan(window: &Newcomer, parents: *const Parent, len: usize) -> Plan { window.plan(unsafe { slice(parents, len) }) }

#[unsafe(no_mangle)]
extern "C" fn facet_plan_spot(way: Way, size: &Size, area: &Rect<f64>, corner: i32, margin: i32) -> Point {
    plan::spot(way, size.width, size.height, area, Corner::new(corner), margin)
}
