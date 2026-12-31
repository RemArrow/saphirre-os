// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_effects::notice::{self, Notice, Shown};
use facet_geometry::{Point, Rect};

#[unsafe(no_mangle)]
extern "C" fn facet_notice_pace(factor: f64) -> f64 { notice::pace(factor) }

#[unsafe(no_mangle)]
extern "C" fn facet_notice_makes_way(old: &Rect<f64>, now: &Rect<f64>, moves: bool) -> bool { notice::makes_way(old, now, moves) }

#[unsafe(no_mangle)]
extern "C" fn facet_notice_new() -> Notice { Notice::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_notice_appear(notice: &mut Notice, away: &Point, pace: f64) { notice.appear(*away, pace) }

#[unsafe(no_mangle)]
extern "C" fn facet_notice_leave(notice: &mut Notice, away: &Point, pace: f64) { notice.leave(*away, pace) }

#[unsafe(no_mangle)]
extern "C" fn facet_notice_make_way(notice: &mut Notice, from: &Point, to: &Point, pace: f64) { notice.make_way(*from, *to, pace) }

#[unsafe(no_mangle)]
extern "C" fn facet_notice_advance(notice: &mut Notice, slide: i64, way: i64) { notice.advance(slide, way) }

#[unsafe(no_mangle)]
extern "C" fn facet_notice_finished(notice: &Notice) -> bool { notice.is_finished() }

#[unsafe(no_mangle)]
extern "C" fn facet_notice_shown(notice: &Notice, place: &Point) -> Shown { notice.shown(*place) }

#[unsafe(no_mangle)]
extern "C" fn facet_notice_damage(notice: &Notice, area: &Rect<f64>, place: &Point, screen: &Rect<f64>) -> Rect<f64> { notice.damage(area, *place, screen) }
