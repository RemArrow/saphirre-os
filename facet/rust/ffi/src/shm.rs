// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Out;
use facet_wayland::shm::{self, Answer, Place};

#[unsafe(no_mangle)]
extern "C" fn facet_shm_formats(count: &mut Out<usize>) -> *const u32 {
    count.write(shm::NUMBERS.len());
    shm::NUMBERS.as_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn facet_shm_check(place: &Place, size: i32) -> Answer { shm::check(place, size) }
