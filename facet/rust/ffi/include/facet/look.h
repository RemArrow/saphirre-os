/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    How the pointer looks, as rust/ffi/src/look.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{

// What is going on. The first thing that is true decides.
struct PointerScene
{
    bool locked;
    bool dragging;
    bool selecting;
    bool effects;
    bool pulling;
    bool frame;
    bool scrolling;
    bool program; // under the pointer
};

// Who decides then.
enum class PointerSource {
    Program,
    Drag,
    Selection,
    Effects,
    Pull,
    Frame,
    Scroll,
    Arrow,
};

// How fast something scrolls on its own.
struct PointerScroll
{
    double horizontal;
    double vertical;
};

extern "C" {
PointerSource facet_look_source(PointerScene scene);
// Shapes are those of Qt::CursorShape. The action is a DnDAction.
int facet_look_drag(bool accepted, uint32_t action);
int facet_look_scroll(PointerScroll &scroll, bool sideways, double delta);
}

}
