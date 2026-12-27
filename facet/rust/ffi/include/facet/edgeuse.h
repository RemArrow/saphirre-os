/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What an edge of the screen is used for, as rust/ffi/src/edgeuse.rs offers it. Both files must say the same.
*/
#pragma once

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

extern "C" {
// Whether the pointer can do something at an edge now.
bool facet_edge_ready(const EdgeUses &uses);
// Whether an edge can lead to another desktop, if there are several beside or above each other.
bool facet_edge_switches(int border, bool beside, bool above);
}

}
