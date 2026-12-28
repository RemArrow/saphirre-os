/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The pages for effects, as rust/ffi/src/effectspage.rs offers it. Both files must say the same. What happens is in
    rust/pages/src/effects.rs. Where nobody may say anything, yes is 1, no is 0, and nothing is -1.
*/
#pragma once

#include "facet/text.h"

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

struct Effects; // which are on, in the order of the page

extern "C" {
Effects *facet_effectspage_new();
void facet_effectspage_free(Effects *effects);
// The next one. `entry` is what the settings say.
void facet_effectspage_add(Effects *effects, Utf16 name, Utf16 group, int byDefault, int byItself, int entry);
// Takes over what somebody has changed on the page before it was read again
void facet_effectspage_keep(Effects *effects, const Effects *before);

int facet_effectspage_status(const Effects *effects, size_t row); // a Qt::CheckState
bool facet_effectspage_needs_save(const Effects *effects);
void facet_effectspage_set(Effects *effects, size_t row, int status);
// If this one is on, turns off the next one of its group from the given row on. -1 when there is none any more
ptrdiff_t facet_effectspage_rival(Effects *effects, size_t row, size_t from);

// `system` is what the files of the system say, for all users.
int facet_effectspage_save(Effects *effects, size_t row, int system); // what to write, -1 to remove the entry, -2 to leave it
int facet_effectspage_fallback(const Effects *effects, size_t row, int system); // the default, or -1 if it's that already
bool facet_effectspage_is_default(const Effects *effects, size_t row, int system);
}

}
