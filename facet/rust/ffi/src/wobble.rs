use crate::slice_mut;
use facet_effects::{Settings, Sheet};
use facet_geometry::quads::Quad;
use facet_geometry::{Point, Rect};

#[unsafe(no_mangle)]
extern "C" fn facet_sheet_new(window: &Rect<f64>) -> Sheet { Sheet::new(*window) }

#[unsafe(no_mangle)]
extern "C" fn facet_sheet_grab(sheet: &mut Sheet, x: f64, y: f64, window: &Rect<f64>, resizing: bool) {
    sheet.grab(Point { x, y }, *window, resizing);
}

#[unsafe(no_mangle)]
extern "C" fn facet_sheet_follow(sheet: &mut Sheet, window: &Rect<f64>) { sheet.follow(*window); }

#[unsafe(no_mangle)]
extern "C" fn facet_sheet_step(sheet: &mut Sheet, window: &Rect<f64>, milliseconds: f64, settings: &Settings) -> bool {
    sheet.step(*window, milliseconds, settings)
}

/// # Safety
/// `quads` must point to `len` quads.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_sheet_bend(sheet: &Sheet, window: &Rect<f64>, quads: *mut Quad, len: usize) -> Rect<f64> {
    sheet.bend(*window, unsafe { slice_mut(quads, len) })
}
