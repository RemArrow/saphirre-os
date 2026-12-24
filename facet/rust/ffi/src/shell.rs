// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_geometry::Rect;
use facet_shell::panel::Panel;
use facet_shell::popup::Positioner;
use facet_shell::{Size, keyboard};

#[unsafe(no_mangle)]
extern "C" fn facet_popup_place(positioner: &Positioner, bounds: &Rect<f64>) -> Rect<f64> { positioner.place(*bounds) }

#[unsafe(no_mangle)]
extern "C" fn facet_panel_place(panel: &Panel, output: &Rect<i32>, work: &mut Rect<i32>) -> Rect<f64> { panel.place(*output, work) }

#[unsafe(no_mangle)]
extern "C" fn facet_keyboard_place(input: &Rect<f64>, area: &Rect<f64>, output: &Rect<f64>) -> Rect<f64> { keyboard::keyboard(*input, *area, *output) }

#[unsafe(no_mangle)]
extern "C" fn facet_suggestions_place(size: &Size, cursor: &Rect<f64>, screen: &Rect<f64>) -> Rect<f64> { keyboard::suggestions(*size, *cursor, *screen) }
