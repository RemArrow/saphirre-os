// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::slice;
use facet_geometry::{Point, Rect};
use facet_placement::Gravity;
use facet_placement::drag::{self, Edges, Hold, Resize, Size, Target};

#[repr(C)]
struct Field {
    area: Rect<f64>,
    screens: *const Rect<f64>,
    screen_count: usize,
    struts: *const Rect<f64>,
    strut_count: usize,
    visible: Size,
}

impl Field {
    /// # Safety
    /// Both lists must have as many rectangles as they say.
    unsafe fn view(&self) -> drag::Field<'_> {
        let (screens, struts) = unsafe { (slice(self.screens, self.screen_count), slice(self.struts, self.strut_count)) };
        drag::Field { area: self.area, screens, struts, visible: self.visible }
    }
}

fn write(from: Option<Point>, place: &mut Point) -> bool {
    *place = from.unwrap_or(*place);
    from.is_some()
}

#[unsafe(no_mangle)]
extern "C" fn facet_drag_pull(window: &Rect<f64>, offset: &Point, pointer: &Point, gravity: Gravity) -> Rect<f64> { drag::pull(window, *offset, *pointer, gravity) }

#[unsafe(no_mangle)]
extern "C" fn facet_drag_hang(window: &Rect<f64>, offset: &Point, pointer: &Point) -> Rect<f64> { drag::hang(window, *offset, *pointer) }

#[unsafe(no_mangle)]
extern "C" fn facet_drag_set_size(window: &Rect<f64>, size: &Size, gravity: Gravity) -> Rect<f64> { drag::set_size(window, *size, gravity) }

#[unsafe(no_mangle)]
extern "C" fn facet_drag_move_corner(window: &Rect<f64>, to: &Point, gravity: Gravity) -> Rect<f64> { drag::move_corner(window, *to, gravity) }

/// # Safety
/// As for [`Field::view`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_drag_moved(field: &Field, window: &Rect<f64>, place: &mut Point) -> bool { write(unsafe { field.view() }.moved(window), place) }

/// # Safety
/// As for [`Field::view`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_drag_resized(field: &Field, window: &Rect<f64>, gravity: Gravity, least: &Size, most: &Size, place: &mut Point) -> bool {
    write(unsafe { field.view() }.resized(window, gravity, *least, *most), place)
}

/// # Safety
/// `others` must point to `len` rectangles.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_drag_target(x: i32, y: i32, area: &Rect<f64>, others: *const Rect<i32>, len: usize, edges: &Edges) -> Target {
    drag::target(x, y, area, unsafe { slice(others, len) }, edges)
}

#[unsafe(no_mangle)]
extern "C" fn facet_drag_grip(at: &Point, window: &Size) -> Gravity { drag::grip(*at, *window) }

#[unsafe(no_mangle)]
extern "C" fn facet_drag_resize_step(to: &Rect<f64>, free: &Rect<f64>, tiled: bool, maximized: u8, gravity: Gravity) -> Resize {
    drag::resize_step(to, free, tiled, maximized, gravity)
}

#[unsafe(no_mangle)]
extern "C" fn facet_drag_move_step(from: &Rect<f64>, to: &Rect<f64>, tiled: bool, maximized: u8) -> Hold { drag::move_step(from, to, tiled, maximized) }
