/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The displays that make up the desk, as rust/ffi/src/desk.rs offers them. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include "facet/text.h"

namespace KWin::Facet
{

struct Plugged
{
    Utf16 uuid;
    Utf16 source; // the uuid of the display whose picture it shows, too
    Utf16 maker;
    Utf16 model;
    Utf16 serial;
    bool enabled;
    bool special; // not for windows
    bool internal;
};

// What it takes to tell a display from the others.
enum class DisplayName {
    BuiltIn,
    Connector,
    Model,
    ModelAndConnector,
    ModelAndSerial,
};

extern "C" {
// Writes the numbers of the displays that have windows of their own to found, and returns how many there are.
size_t facet_desk_with_windows(const Plugged *displays, size_t len, size_t *found);
void facet_desk_names(const Plugged *displays, DisplayName *names, size_t len);
// The number of the closest screen, or -1 if there is none.
ptrdiff_t facet_desk_screen_at(const Rect *screens, size_t len, double x, double y);
}

}
