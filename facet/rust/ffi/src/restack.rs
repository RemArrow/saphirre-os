use crate::{room, slice, slice_mut};
use facet_placement::Constraints;
use facet_placement::restack::{self, Mapped, Neighbor, StackSearch, Stacked};

fn position(found: Option<usize>) -> isize { found.map_or(-1, |found| found as isize) }

#[unsafe(no_mangle)]
extern "C" fn facet_stack_fits(window: &Stacked, wanted: StackSearch) -> bool { window.fits(wanted) }

/// # Safety
/// `windows` must point to `len` windows.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_stack_uncovered(constraints: &Constraints, windows: *const Stacked, len: usize, window: usize) -> bool {
    constraints.uncovered(unsafe { slice(windows, len) }, window)
}

/// # Safety
/// `others` must point to `len` windows.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_stack_below_program(others: *const Neighbor, len: usize) -> usize {
    restack::below_program(unsafe { slice(others, len) })
}

/// # Safety
/// `others` must point to `len` windows.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_stack_above_program(others: *const Neighbor, len: usize, window: usize) -> isize {
    position(restack::above_program(unsafe { slice(others, len) }, window))
}

/// # Safety
/// `others` must point to `len` windows.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_stack_lowest_active(others: *const Neighbor, len: usize, layer: u32) -> isize {
    position(restack::lowest_active(unsafe { slice(others, len) }, layer))
}

/// # Safety
/// `others` must point to `len` windows.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_stack_restored(others: *const Neighbor, len: usize, session: i32) -> usize {
    restack::restored(unsafe { slice(others, len) }, session)
}

/// Sorts the list in place. Returns how many windows are left, because each one is only there once afterwards.
///
/// # Safety
/// `stack` must point to `len` windows and `list` to `count`.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_stack_sort(stack: *const usize, len: usize, list: *mut usize, count: usize) -> usize {
    let list = unsafe { slice_mut(list, count) };
    let mut sorted = list.to_vec();
    restack::sort(unsafe { slice(stack, len) }, &mut sorted);
    list[..sorted.len()].copy_from_slice(&sorted);
    sorted.len()
}

/// # Safety
/// `windows` must point to `len` windows and `overlays` to `count`. `out` must have room for both and two more.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_stack_server(windows: *const Mapped, len: usize, overlays: *const u32, count: usize, roof: u32, floor: u32, out: *mut u32) {
    let order = restack::server_order(unsafe { slice(windows, len) }, unsafe { slice(overlays, count) }, roof, floor);
    unsafe { room(out, len + count + 2) }.write_copy_of_slice(&order);
}
