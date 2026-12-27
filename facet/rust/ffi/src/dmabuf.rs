// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_wayland::dmabuf::{self, AddFault, Fault, PLANES, Plane};

#[repr(C)]
pub struct Verdict {
    fault: Fault,
    plane: u32,
}

#[unsafe(no_mangle)]
extern "C" fn facet_dmabuf_add(planes: &[Plane; PLANES], index: u32) -> AddFault { dmabuf::add(planes, index) }

#[unsafe(no_mangle)]
extern "C" fn facet_dmabuf_check(planes: &[Plane; PLANES], modifier: u64, width: u32, height: u32) -> Verdict {
    let (fault, plane) = dmabuf::check(planes, modifier, width, height);
    Verdict { fault, plane: plane as u32 }
}
