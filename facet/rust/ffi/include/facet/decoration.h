/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What the settings say about the frames of windows, as rust/ffi/src/decoration.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/text.h"

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// What draws the frames, and what is new about it. After everything but Nothing, all windows need a new one.
struct DecorationLook
{
    bool off;
    Utf16 plugin;
    Utf16 theme;
};
enum class DecorationChange : uint8_t {
    Nothing,
    Off,
    On,
    Plugin,
    Theme,
};

extern "C" {
// Writes the buttons, as KDecoration3 numbers them, and returns how many there are. At most one for each letter.
size_t facet_decoration_buttons(Utf16 text, int *found);
// The BorderSize with this name, or the normal one.
int facet_decoration_borders(Utf16 name);
DecorationChange facet_decoration_change(const DecorationLook &was, const DecorationLook &now);
}

}
