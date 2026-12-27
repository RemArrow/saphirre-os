// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Out;
use facet_card::screen::{self, Facts, Look, Presentation, Wanted};

#[unsafe(no_mangle)]
extern "C" fn facet_output_capabilities(facts: &Facts) -> u32 { screen::capabilities(facts) }

/// How many there are to try.
#[unsafe(no_mangle)]
extern "C" fn facet_output_attempts(wanted: Presentation, others: bool, out: &mut [Out<Presentation>; 3]) -> usize {
    out.iter_mut().zip(screen::attempts(wanted, others)).map(|(place, attempt)| place.write(attempt)).count()
}

#[unsafe(no_mangle)]
extern "C" fn facet_output_headroom(brightness: f64) -> f64 { screen::headroom(brightness) }

#[unsafe(no_mangle)]
extern "C" fn facet_output_backlight(brightness: f64, headroom: f64) -> f64 { screen::backlight(brightness, headroom) }

#[unsafe(no_mangle)]
extern "C" fn facet_output_look(wanted: &Wanted) -> Look { screen::look(wanted) }
