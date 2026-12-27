// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_input::target::{self, Focus, Search, Sight};

#[unsafe(no_mangle)]
extern "C" fn facet_target_counts(window: &Sight, search: Search) -> bool { window.counts(search) }

#[unsafe(no_mangle)]
extern "C" fn facet_target_trusted(window: &Sight) -> bool { window.trusted() }

#[unsafe(no_mangle)]
extern "C" fn facet_target_closes_popups(related: bool, decorated: bool, inside: bool) -> bool { target::closes_popups(related, decorated, inside) }

#[unsafe(no_mangle)]
extern "C" fn facet_target_focus(title_bar: bool, window: bool, surface: bool, internal: bool) -> Focus {
    target::focus(title_bar, window, surface, internal)
}
