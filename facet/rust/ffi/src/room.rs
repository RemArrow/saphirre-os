// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, slice};
use facet_geometry::Rect;
use facet_placement::room::{self, Panel, Screen, Strip};

#[unsafe(no_mangle)]
extern "C" fn facet_room_beside(panel: &Panel, area: &Rect<f64>) -> Rect<f64> { panel.leaves(area) }

/// Returns what is free of the whole desk, and writes what is free of each screen to `free`, and what the panels have to
/// `strips`.
///
/// # Safety
/// `screens` and `free` must point to `len` of them each, `panels` to `count`, and `strips` to four for each panel.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_room(
    desk: &Rect<f64>, screens: *const Screen, free: *mut Rect<f64>, len: usize, panels: *const Panel, count: usize, strips: *mut Strip, used: &mut Out<usize>,
) -> Rect<f64> {
    let room = room::room(desk, unsafe { slice(screens, len) }, unsafe { slice(panels, count) });
    used.write(room.strips.len());
    unsafe { crate::room(free, len) }.write_copy_of_slice(&room.screens);
    unsafe { crate::room(strips, room.strips.len()) }.write_copy_of_slice(&room.strips);
    room.desk
}
