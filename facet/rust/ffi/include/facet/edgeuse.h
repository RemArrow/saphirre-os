/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What an edge of the screen is used for, as rust/ffi/src/edgeuse.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/text.h"
#include <cstdint>

namespace KWin::Facet
{

struct EdgeUses
{
    bool confined; // the pointer, by a window
    bool dragging; // and dropping
    bool pressed;
    bool moving; // a window, not just resizing it
    bool switching; // edges lead to other desktops, not only with a window
    bool leadsOn; // this one leads to another desktop now
    bool panel;
    bool callbacks;
    int action; // an ElectricBorderAction
};

// What an edge is good for when the pointer has pushed long enough.
enum class EdgeUse {
    Nothing,
    Desktop,
    Panel,
    Action, // or somebody who waits for it, or another desktop
};

// Times are in milliseconds.
struct EdgeSettings
{
    int64_t delay;
    int64_t cooldown;
    bool always; // edges lead to other desktops
    bool withWindows; // they do while somebody moves a window
};

extern "C" {
// Whether the pointer can do something at an edge now.
bool facet_edge_ready(const EdgeUses &uses);
// Whether an edge can lead to another desktop, if there are several beside or above each other.
bool facet_edge_switches(int border, bool beside, bool above);
// Held: somebody moves or resizes a window.
EdgeUse facet_edge_use(bool held, bool resizing, bool withWindows, bool panel);
// Whether fingers can use an edge. Used: there is a panel, or somebody waits for them.
bool facet_edge_touchable(int border, bool blocked, bool used, int action);
// Which way they swipe there, as in SwipeDirection. 0 in corners.
int facet_edge_swipe(int border);
// What the numbers in the settings file mean. Desktops stay as they are if theirs means nothing.
void facet_edge_settings(EdgeSettings &settings, int delay, int cooldown, int desktops);
// The ElectricBorderAction that the settings file means by a name.
int facet_edge_action(Utf16 name);
}

}
