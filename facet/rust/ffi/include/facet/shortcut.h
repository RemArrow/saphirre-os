/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The shortcuts that a window may have, as rust/ffi/src/shortcut.rs offers them. Both files must say the same.
*/
#pragma once

#include "facet/text.h"

namespace KWin::Facet
{

extern "C" {
// Calls add with keys and each shortcut that a text like "Meta+(ABC) - Alt+F1" offers.
void facet_shortcuts(Utf16 text, void *keys, void (*add)(void *keys, const char16_t *text, size_t len));
}

}
