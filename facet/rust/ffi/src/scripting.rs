// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use facet_effects::scripted::{Lack, Wish};
use facet_geometry::{Rect, thumbnail};
use facet_policy::asks::{self, EdgeAnswer, EdgeWish, Hold, MenuReading};
use facet_policy::scripts::{self, Candidate, Filter, Plan};

/// `is_said` is no if the settings say nothing about the script.
///
/// # Safety
/// See [`Utf16::letters`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_script_plan(setting: Utf16, is_said: bool, by_default: bool, kind: Utf16, is_loaded: bool) -> Plan {
    scripts::plan(is_said.then(|| unsafe { setting.letters() }), by_default, unsafe { kind.letters() }, is_loaded)
}

#[unsafe(no_mangle)]
extern "C" fn facet_script_accepts(filter: &Filter, window: &Candidate) -> bool { filter.accepts(window) }

#[unsafe(no_mangle)]
extern "C" fn facet_script_thumbnail(frame: &Rect<f64>, visible: &Rect<f64>, item: &Rect<f64>) -> Rect<f64> { thumbnail(frame, visible, item) }

#[unsafe(no_mangle)]
extern "C" fn facet_script_complete(wish: &mut Wish, all: Option<&Wish>) -> Lack { wish.complete(all) }

#[unsafe(no_mangle)]
extern "C" fn facet_script_edge(wish: &EdgeWish) -> EdgeAnswer { asks::edge(wish) }

#[unsafe(no_mangle)]
extern "C" fn facet_script_hold(enabled: bool, edge: i32, mode: i32) -> Hold { asks::hold(enabled, edge, mode) }

#[unsafe(no_mangle)]
extern "C" fn facet_script_reads_menu(reading: &mut MenuReading, depth: u32) -> bool { reading.goes_on(depth) }
