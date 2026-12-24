use std::fmt::Debug;

/// A coordinate. Sums wrap around instead of stopping the compositor: KWin's "infinite" region is close to the limits.
pub trait Number: Copy + PartialOrd + Default + Debug + 'static {
    fn plus(self, other: Self) -> Self;
    fn minus(self, other: Self) -> Self;
    /// The left and top edge of the region that covers everything, and its width and height.
    const INFINITE: (Self, Self);
}

impl Number for i32 {
    fn plus(self, other: i32) -> i32 { self.wrapping_add(other) }
    fn minus(self, other: i32) -> i32 { self.wrapping_sub(other) }
    const INFINITE: (i32, i32) = (i32::MIN / 2, i32::MAX);
}

impl Number for f64 {
    fn plus(self, other: f64) -> f64 { self + other }
    fn minus(self, other: f64) -> f64 { self - other }
    const INFINITE: (f64, f64) = (f64::MIN / 2.0, f64::MAX);
}

/// Like C++'s `std::min` and `std::max`, also in what they do with "not a number".
pub(crate) fn min<T: Number>(a: T, b: T) -> T { if b < a { b } else { a } }
pub(crate) fn max<T: Number>(a: T, b: T) -> T { if a < b { b } else { a } }
