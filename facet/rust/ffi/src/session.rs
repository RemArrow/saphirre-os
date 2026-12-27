use crate::slice;
use facet_policy::session::{self, Newcomer, Saved};

/// # Safety
/// `saved` must point to `len` windows.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_session_find(window: Newcomer, saved: *const Saved, len: usize) -> isize {
    session::find(window, unsafe { slice(saved, len) }).map_or(-1, |found| found as isize)
}
