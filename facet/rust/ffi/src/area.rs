use facet_geometry::{Point, Rect};
use facet_placement::area;

#[unsafe(no_mangle)]
extern "C" fn facet_area_keep_inside(window: &Rect<f64>, area: &Rect<f64>) -> Rect<f64> { area::keep_inside(window, area) }

#[unsafe(no_mangle)]
extern "C" fn facet_area_partly_visible(area: &Rect<f64>, width: f64, height: f64) -> Rect<f64> { area::partly_visible(area, width, height) }

#[unsafe(no_mangle)]
extern "C" fn facet_area_keep_reachable(window: &Rect<f64>, screen: &Rect<f64>) -> Rect<f64> { area::keep_reachable(window, screen) }

#[unsafe(no_mangle)]
extern "C" fn facet_area_carry_over(window: &Rect<f64>, old: &Rect<f64>, new: &Rect<f64>) -> Rect<f64> { area::carry_over(window, old, new) }

#[unsafe(no_mangle)]
extern "C" fn facet_area_above_keyboard(window: &Rect<f64>, keyboard: &Rect<f64>, area: &Rect<f64>) -> Rect<f64> { area::above_keyboard(window, keyboard, area) }

#[unsafe(no_mangle)]
extern "C" fn facet_pointer_confine(x: &mut f64, y: &mut f64, screen: &Rect<f64>) {
    let place = area::confine(Point { x: *x, y: *y }, screen);
    (*x, *y) = (place.x, place.y);
}
