use crate::{slice, slice_mut};
use facet_placement::{Constraints, Layered};

#[unsafe(no_mangle)]
extern "C" fn facet_constraints_new() -> Box<Constraints> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_constraints_free(_constraints: Option<Box<Constraints>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_constraints_add(constraints: &mut Constraints, below: usize, above: usize) -> bool { constraints.add(below, above) }

#[unsafe(no_mangle)]
extern "C" fn facet_constraints_remove(constraints: &mut Constraints, below: usize, above: usize) -> bool { constraints.remove(below, above) }

#[unsafe(no_mangle)]
extern "C" fn facet_constraints_forget(constraints: &mut Constraints, window: usize) { constraints.forget(window); }

#[unsafe(no_mangle)]
extern "C" fn facet_constraints_applies(constraints: &Constraints, below: usize, above: usize) -> bool { constraints.applies(below, above) }

/// Writes the windows in their new order to `out`.
///
/// # Safety
/// `windows` must point to `len` windows, and `out` must have room for as many.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_constraints_arrange(constraints: &Constraints, windows: *const Layered, len: usize, out: *mut usize) {
    let arranged = constraints.arrange(unsafe { slice(windows, len) });
    unsafe { slice_mut(out, len) }.copy_from_slice(&arranged);
}
