use crate::Out;
use crate::region::{RawAnswer, RawRegion, answer};
use facet_geometry::{Rect, Transform};

#[unsafe(no_mangle)]
extern "C" fn facet_transform_inverted(transform: Transform) -> Transform { transform.inverted() }

#[unsafe(no_mangle)]
extern "C" fn facet_transform_then(first: Transform, second: Transform) -> Transform { first.then(second) }

/// Turns `x` and `y` in place.
#[unsafe(no_mangle)]
extern "C" fn facet_transform_size(transform: Transform, x: &mut i32, y: &mut i32) { (*x, *y) = transform.size((*x, *y)); }

#[unsafe(no_mangle)]
extern "C" fn facet_transform_sizef(transform: Transform, x: &mut f64, y: &mut f64) { (*x, *y) = transform.size((*x, *y)); }

#[unsafe(no_mangle)]
extern "C" fn facet_transform_point(transform: Transform, x: &mut i32, y: &mut i32, width: i32, height: i32) {
    (*x, *y) = transform.point((*x, *y), (width, height));
}

#[unsafe(no_mangle)]
extern "C" fn facet_transform_pointf(transform: Transform, x: &mut f64, y: &mut f64, width: f64, height: f64) {
    (*x, *y) = transform.point((*x, *y), (width, height));
}

#[unsafe(no_mangle)]
extern "C" fn facet_transform_rect(transform: Transform, rect: &Rect<i32>, width: i32, height: i32) -> Rect<i32> { transform.rect(rect, (width, height)) }

#[unsafe(no_mangle)]
extern "C" fn facet_transform_rectf(transform: Transform, rect: &Rect<f64>, width: f64, height: f64) -> Rect<f64> { transform.rect(rect, (width, height)) }

/// # Safety
/// `region.rects` must point to `region.len` rectangles.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_transform_region(transform: Transform, region: &RawRegion<i32>, width: i32, height: i32) -> RawAnswer<i32> {
    let region = unsafe { region.view() };
    answer(|out| transform.region(&region, (width, height), out))
}

/// Writes the images of the x and the y axis.
#[unsafe(no_mangle)]
extern "C" fn facet_transform_axes(transform: Transform, axes: &mut Out<[[f32; 2]; 2]>) { axes.write(transform.axes()); }
