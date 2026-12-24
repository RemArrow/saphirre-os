// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_gpu::{Gpu, Version, names};

/// Text that C++ or Rust owns.
#[repr(C)]
struct Text {
    data: *const u8,
    size: usize,
}

impl Text {
    /// # Safety
    /// As for [`slice`].
    unsafe fn bytes<'a>(self) -> &'a [u8] { unsafe { slice(self.data, self.size) } }
}

impl From<&'static str> for Text {
    fn from(text: &'static str) -> Text { Text { data: text.as_ptr(), size: text.len() } }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn facet_version_parse(text: Text) -> Version { Version::parse(unsafe { text.bytes() }) }

#[unsafe(no_mangle)]
unsafe extern "C" fn facet_gpu_detect(version: Text, renderer: Text, vendor: Text) -> Gpu {
    unsafe { Gpu::detect(version.bytes(), renderer.bytes(), vendor.bytes()) }
}

#[unsafe(no_mangle)]
extern "C" fn facet_gpu_driver_name(driver: u32) -> Text { names::driver(driver).into() }

#[unsafe(no_mangle)]
extern "C" fn facet_gpu_class_name(class: u32) -> Text { names::class(class).into() }
