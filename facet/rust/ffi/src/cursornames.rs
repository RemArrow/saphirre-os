use crate::{slice, slice_mut};
use facet_cursor::names;

/// Points to a name that is always there.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Name {
    data: *const u8,
    size: usize,
}

impl From<&'static str> for Name {
    fn from(name: &'static str) -> Self { Name { data: name.as_ptr(), size: name.len() } }
}

#[unsafe(no_mangle)]
extern "C" fn facet_cursor_name(shape: i32) -> Name { names::name(shape).into() }

/// Returns how many names there are now at `out`.
///
/// # Safety
/// `name` must point to `len` bytes, and `out` must have room for `room` names.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_cursor_alternatives(name: *const u8, len: usize, out: *mut Name, room: usize) -> usize {
    let Ok(name) = str::from_utf8(unsafe { slice(name, len) }) else { return 0 };
    let all = names::alternatives(name);
    let out = unsafe { slice_mut(out, room) };
    for (out, name) in out.iter_mut().zip(&all) {
        *out = (*name).into();
    }
    all.len().min(room)
}
