use crate::{slice, slice_mut};
use facet_geometry as geometry;
use facet_geometry::{Answer, Margins, Number, Rect, Rounding, View};
use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::ptr;

/// `KWin::Region` or `KWin::RegionF` as C++ holds it. `rects` belongs to C++.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawRegion<T> {
    bounds: Rect<T>,
    rects: *const Rect<T>,
    len: usize,
}

#[repr(C)]
pub enum Kind {
    Empty,
    Left,
    Right,
    One,
    Many,
}

/// `rects` stays valid until this thread's next call; C++ copies it right away.
#[repr(C)]
pub struct RawAnswer<T> {
    bounds: Rect<T>,
    rects: *const Rect<T>,
    len: usize,
    kind: Kind,
}

impl<T: Number> RawRegion<T> {
    /// # Safety
    /// `rects` must point to `len` rectangles, unless `len` is 0.
    pub(crate) unsafe fn view(&self) -> View<'_, T> { unsafe { self.into_view() } }

    /// # Safety
    /// As above, and for as long as the result is used.
    pub(crate) unsafe fn into_view<'a>(self) -> View<'a, T> { View { bounds: self.bounds, rects: unsafe { slice(self.rects, self.len) } } }
}

/// One buffer per thread, so that most operations need no allocation on this side.
///
/// It is never freed: thread-locals with a destructor are gone by the time C++ destroys its static objects,
/// and some of those still use regions. What stays behind is a few kilobytes for each thread that ends.
pub(crate) type Buffer<T> = RefCell<ManuallyDrop<Vec<Rect<T>>>>;

pub(crate) trait Buffered: Number {
    fn with<R>(f: impl FnOnce(&Buffer<Self>) -> R) -> R;
}

macro_rules! buffered {
    ($number:ty) => {
        impl Buffered for $number {
            fn with<R>(f: impl FnOnce(&Buffer<Self>) -> R) -> R {
                thread_local!(static BUFFER: Buffer<$number> = const { RefCell::new(ManuallyDrop::new(Vec::new())) });
                BUFFER.with(f)
            }
        }
    };
}
buffered!(i32);
buffered!(f64);

pub(crate) fn answer<T: Buffered>(work: impl FnOnce(&mut Vec<Rect<T>>) -> Answer<T>) -> RawAnswer<T> {
    T::with(|buffer| {
        let mut out = buffer.borrow_mut();
        let (kind, bounds) = match work(&mut out) {
            Answer::Empty => (Kind::Empty, Rect::default()),
            Answer::Left => (Kind::Left, Rect::default()),
            Answer::Right => (Kind::Right, Rect::default()),
            Answer::One(bounds) => (Kind::One, bounds),
            Answer::Many(bounds) => return RawAnswer { bounds, rects: out.as_ptr(), len: out.len(), kind: Kind::Many },
        };
        RawAnswer { bounds, rects: ptr::null(), len: 0, kind }
    })
}

/// The functions that exist for both kinds of region.
///
/// # Safety (for all of them)
/// Pointers must be valid, and `rects` must point to as many rectangles as `len` says.
macro_rules! region_functions {
    ($number:ty: $($rust:ident => $name:ident),*; $($other:ident => $other_name:ident),*) => {
        $(
            #[unsafe(no_mangle)]
            unsafe extern "C" fn $name(left: &RawRegion<$number>, right: &RawRegion<$number>) -> RawAnswer<$number> {
                let (left, right) = unsafe { (left.view(), right.view()) };
                answer(|out| geometry::$rust(&left, &right, out))
            }
        )*
        $( region_functions!(@$other $number, $other_name); )*
    };
    (@contains $number:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(region: &RawRegion<$number>, rect: &Rect<$number>) -> bool { unsafe { region.view() }.contains(rect) }
    };
    (@contains_point $number:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(region: &RawRegion<$number>, x: $number, y: $number) -> bool { unsafe { region.view() }.contains_point(x, y) }
    };
    (@intersects_rect $number:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(region: &RawRegion<$number>, rect: &Rect<$number>) -> bool { unsafe { region.view() }.intersects_rect(rect) }
    };
    (@intersects $number:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(left: &RawRegion<$number>, right: &RawRegion<$number>) -> bool {
            let (left, right) = unsafe { (left.view(), right.view()) };
            left.intersects(&right)
        }
    };
    (@grown $number:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(region: &RawRegion<$number>, by: &Margins<$number>) -> RawAnswer<$number> {
            let region = unsafe { region.view() };
            answer(|out| geometry::grown(&region, by, out))
        }
    };
    (@translate $number:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(bounds: &mut Rect<$number>, rects: *mut Rect<$number>, len: usize, x: $number, y: $number) {
            geometry::translate(bounds, unsafe { slice_mut(rects, len) }, x, y);
        }
    };
    (@bounds_of $number:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(rects: *const Rect<$number>, len: usize) -> Rect<$number> { geometry::bounds_of(unsafe { slice(rects, len) }) }
    };
    (@from_rects_sorted_by_y $number:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(rects: *const Rect<$number>, len: usize) -> RawAnswer<$number> {
            let rects = unsafe { slice(rects, len) };
            answer(|out| geometry::from_rects_sorted_by_y(rects, out))
        }
    };
    (@from_unsorted_rects $number:ty, $name:ident) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(rects: *const Rect<$number>, len: usize) -> RawAnswer<$number> {
            let rects = unsafe { slice(rects, len) };
            answer(|out| geometry::from_unsorted_rects(rects, out))
        }
    };
}

region_functions!(i32:
    united => facet_region_united,
    subtracted => facet_region_subtracted,
    xored => facet_region_xored,
    intersected => facet_region_intersected;
    contains => facet_region_contains,
    contains_point => facet_region_contains_point,
    intersects_rect => facet_region_intersects_rect,
    intersects => facet_region_intersects,
    grown => facet_region_grown,
    translate => facet_region_translate,
    bounds_of => facet_region_bounds_of,
    from_rects_sorted_by_y => facet_region_from_rects_sorted_by_y,
    from_unsorted_rects => facet_region_from_unsorted_rects
);

region_functions!(f64:
    united => facet_regionf_united,
    subtracted => facet_regionf_subtracted,
    xored => facet_regionf_xored,
    intersected => facet_regionf_intersected;
    contains => facet_regionf_contains,
    contains_point => facet_regionf_contains_point,
    intersects_rect => facet_regionf_intersects_rect,
    intersects => facet_regionf_intersects,
    grown => facet_regionf_grown,
    translate => facet_regionf_translate,
    bounds_of => facet_regionf_bounds_of,
    from_rects_sorted_by_y => facet_regionf_from_rects_sorted_by_y,
    from_unsorted_rects => facet_regionf_from_unsorted_rects
);

#[unsafe(no_mangle)]
unsafe extern "C" fn facet_region_scaled(region: &RawRegion<i32>, x: f64, y: f64) -> RawAnswer<f64> {
    let region = unsafe { region.view() };
    answer(|out| geometry::scaled(&region, x, y, out))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn facet_region_scaled_and_rounded_out(region: &RawRegion<i32>, x: f64, y: f64) -> RawAnswer<i32> {
    let region = unsafe { region.view() };
    answer(|out| geometry::scaled_and_rounded_out(&region, x, y, out))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn facet_regionf_scale(bounds: &mut Rect<f64>, rects: *mut Rect<f64>, len: usize, x: f64, y: f64) {
    geometry::scale(bounds, unsafe { slice_mut(rects, len) }, x, y);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn facet_regionf_rounded(region: &RawRegion<f64>, rounding: Rounding) -> RawAnswer<i32> {
    let region = unsafe { region.view() };
    answer(|out| geometry::rounded(&region, rounding, out))
}
