/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Displays next to each other, as rust/ffi/src/displays.rs offers them. Both files must say the same.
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

// A window at some time, see rust/displays/src/comeback.rs.
struct WindowState
{
    uint32_t handled;
    uint8_t maximized;
    uint8_t tile;
    bool fullscreen;
};

// Something that people may hold in their hands, see rust/displays/src/held.rs. It turns never, without a keyboard, or always.
struct HeldScreen
{
    int turns;
    bool internal;
    bool enabled;
    bool on;
    bool followsLight;
};

extern "C" {
// Returns the scale, and writes how far to move the picture to x and y.
double facet_display_mirror(int sourceWidth, int sourceHeight, double sourceScale, int targetWidth, int targetHeight, int &x, int &y);
bool facet_display_follows_turns(const HeldScreen *screens, size_t len, bool isTablet);
bool facet_display_follows_light(const HeldScreen *screens, size_t len);
// The side has the values of AccelerometerOrientation. Returns by how many quarters to turn the picture, -1 for the way that the
// user has set it to, or -2 if it stays as it is.
int facet_display_turn(bool followsTurns, int side);
// The direction has the values of Workspace::Direction.
size_t facet_display_neighbor(const Rect *screens, size_t len, size_t from, int direction, bool wrap);
// placed may be null.
bool facet_display_goes_back(const WindowState &now, const WindowState &saved, const WindowState *placed, bool gone);
}

}
