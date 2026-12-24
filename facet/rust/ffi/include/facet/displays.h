/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Settings for new displays, as rust/ffi/src/displays.rs offers them. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin
{
class Rect;
}

namespace KWin::Facet
{

enum class Scan {
    Unknown,
    Progressive,
    Interlaced,
};

struct Mode
{
    int width;
    int height;
    uint32_t refresh;
    Scan scan;
    bool preferred;
    bool doubtful;
};

enum class Place {
    Laptop,
    Handheld,
    External,
};

// A window at some time, see rust/displays/src/comeback.rs.
struct WindowState
{
    uint32_t handled;
    uint8_t maximized;
    uint8_t tile;
    bool fullscreen;
};

extern "C" {
// Returns the number of the mode, or len if there are none. A native width of 0 means that the native size isn't known.
size_t facet_display_choose_mode(const Mode *modes, size_t len, int nativeWidth, int nativeHeight, bool isVga);
double facet_display_choose_scale(int width, int height, int millimetersWide, int millimetersHigh, Place place);
// Returns the scale, and writes how far to move the picture to x and y.
double facet_display_mirror(int sourceWidth, int sourceHeight, double sourceScale, int targetWidth, int targetHeight, int &x, int &y);
// The direction has the values of Workspace::Direction.
size_t facet_display_neighbor(const Rect *screens, size_t len, size_t from, int direction, bool wrap);
// placed may be null.
bool facet_display_goes_back(const WindowState &now, const WindowState &saved, const WindowState *placed, bool gone);
}

}
