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

// What is wrong with what the target would like.
enum class DragMistake : uint32_t {
    None,
    Actions,
    Preferred,
};

extern "C" {
// The one action that it comes to, or 0.
uint32_t facet_drag_action(const DragWishes &wishes);
// Whether these are only actions that there are.
bool facet_drag_known(uint32_t actions);
DragMistake facet_drag_mistake(uint32_t actions, uint32_t preferred);
// What a program hears that it came to: this action if it is exactly one, or 0.
uint32_t facet_drag_single(uint32_t action);
// Whether the target gets it when somebody lets go.
bool facet_drag_falls(bool target, bool accepted, uint32_t action);
}

}
