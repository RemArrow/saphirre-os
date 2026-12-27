/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    See rust/ffi/src/dragaction.rs. Both files must say the same. Actions are the bits of DnDAction.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{

struct DragWishes
{
    uint32_t source; // what the program that it comes from allows, and the one where it goes
    uint32_t target;
    uint32_t preferred; // by the target, or 0
    bool insists; // the source, on the next one
    uint32_t exclusive;
    bool control;
    bool shift;
};

// The one action that it comes to, or 0.
extern "C" uint32_t facet_drag_action(const DragWishes &wishes);

}
