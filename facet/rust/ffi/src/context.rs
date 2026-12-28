// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, gpu::Text, room};
use facet_gpu::Version;
use facet_gpu::context::{self, Extensions, Features, Wish};

/// # Safety
/// The text must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_context_features(version: Version, extensions: Text) -> Features { Features::new(version, Extensions(unsafe { extensions.bytes() })) }

/// # Safety
/// The texts must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_extensions_have(extensions: Text, name: Text) -> bool {
    let name = unsafe { name.bytes() };
    std::str::from_utf8(name).is_ok_and(|name| Extensions(unsafe { extensions.bytes() }).has(name))
}

/// Returns how many there are.
///
/// # Safety
/// The text must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_context_wishes(extensions: Text, all: &mut [Out<Wish>; 8]) -> usize {
    all.iter_mut().zip(context::wishes(Extensions(unsafe { extensions.bytes() }))).map(|(place, wish)| place.write(wish)).count()
}

/// Returns how many numbers there are.
///
/// # Safety
/// There must be room for 11 of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_context_attributes(wish: &Wish, major_version: i32, all: *mut i32) -> usize {
    unsafe { room(all, 11) }.iter_mut().zip(context::attributes(wish, major_version)).map(|(place, number)| place.write(number)).count()
}
