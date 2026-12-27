// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{slice, slice_mut};
use facet_effects::slide::{Desktops, Paint, Slide, Way, Window};
use facet_effects::zoom::Place;
use facet_geometry::Point;

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_slide_new(factor: f64) -> Slide { Slide::new(factor) }

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_slide_configure(slide: &mut Slide, factor: f64) { slide.configure(factor); }

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_slide_way(slide: &Slide) -> Way { slide.way() }

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_slide_stop(slide: &mut Slide) { slide.stop(); }

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_slide_go(slide: &mut Slide, from: &Place, to: &Place, desktops: &Desktops) { slide.go(*from, *to, desktops); }

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_slide_hold(slide: &mut Slide, desktop: &Place, by: &Point, desktops: &Desktops) { slide.hold(*desktop, *by, desktops); }

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_slide_frame(slide: &mut Slide, milliseconds: i64, desktops: &Desktops) { slide.frame(milliseconds, desktops); }

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_slide_has_arrived(slide: &Slide) -> bool { slide.has_arrived() }

/// # Safety
/// There must be as many desktops and answers as `count` says.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desktop_slide_in_view(slide: &Slide, desktops: *const Place, answers: *mut bool, count: usize, grid: &Place) {
    let (desktops, answers) = unsafe { (slice(desktops, count), slice_mut(answers, count)) };
    answers.iter_mut().zip(slide.in_view(desktops.iter().copied(), *grid)).for_each(|(answer, seen)| *answer = seen);
}

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_slide_window(slide: &Slide, window: Window, wallpaper_slides: bool) -> Paint { slide.window(window, wallpaper_slides) }

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_slide_shift(slide: &Slide, desktop: &Place, grid: &Place, size: &Place) -> Place { slide.shift(*desktop, *grid, *size) }
