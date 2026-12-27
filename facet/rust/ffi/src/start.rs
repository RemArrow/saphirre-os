use crate::slice;
use facet_policy::start::{self, Backend, Client, Options};

#[unsafe(no_mangle)]
extern "C" fn facet_start_backend(options: Options) -> Backend { options.backend() }

/// # Safety
/// `protocol` must point to `len` bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_start_sees(client: Client, protocol: *const u8, len: usize) -> bool {
    str::from_utf8(unsafe { slice(protocol, len) }).is_ok_and(|protocol| client.sees(protocol))
}

#[unsafe(no_mangle)]
extern "C" fn facet_start_timelines(major: u32, minor: u32, patch: u32) -> bool { start::has_timelines((major, minor, patch)) }
