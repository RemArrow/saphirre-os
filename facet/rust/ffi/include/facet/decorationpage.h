/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The page for the frames of windows, as rust/ffi/src/decorationpage.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/decoration.h"
#include "facet/words.h"

namespace KWin::Facet
{

extern "C" {
// The buttons for title bars, by their type, and how wide borders can be, one after the other. They say if there is one
// with this number.
bool facet_decorationpage_button(size_t number, Choice *to);
bool facet_decorationpage_width(size_t number, Choice *to);
// What the settings call a width
const char *facet_decorationpage_width_name(int width);
// What the settings say about buttons, if they said "before" until now. Needs room for a letter for each button and all of
// those, and returns how many there are.
size_t facet_decorationpage_written(const int *buttons, size_t len, Utf16 before, char16_t *to);
}

}
