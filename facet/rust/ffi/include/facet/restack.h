/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Finding windows in the stack and new places in it, as rust/ffi/src/restack.rs offers it. Both files must say the same.
    Every list starts at the bottom.
*/
#pragma once

#include "facet/stack.h"

namespace KWin::Facet
{

// What each of these means is at Stacked in rust/placement/src/restack.rs.
struct Stacked
{
    Layered at;
    bool managed = false;
    bool shown = false;
    bool desktop = false;
    bool activity = false;
    bool screen = false;
    bool touches = false;
    bool wallpaper = false;
    bool normal = false;
    bool pointer = false;
};

enum class StackSearch : int {
    Any,
    Normal,
    Wallpaper,
    Pointer,
};

// The same for Neighbor.
struct Neighbor
{
    uintptr_t window;
    uint32_t layer;
    int32_t session;
    bool managed;
    bool closed;
    bool related;
};

struct Mapped
{
    uint32_t window;
    bool hidden;
};

extern "C" {
// Whether this is such a window. Someone who looks for one can stop at the first.
bool facet_stack_fits(const Stacked &window, StackSearch wanted);
bool facet_stack_uncovered(const Constraints *constraints, const Stacked *windows, size_t len, uintptr_t window);
// Positions are -1 if there is no such window.
size_t facet_stack_below_program(const Neighbor *others, size_t len);
ptrdiff_t facet_stack_above_program(const Neighbor *others, size_t len, uintptr_t window);
ptrdiff_t facet_stack_lowest_active(const Neighbor *others, size_t len, uint32_t layer);
size_t facet_stack_restored(const Neighbor *others, size_t len, int32_t session);
// Sorts the list like the stack and returns how long it is then.
size_t facet_stack_sort(const uintptr_t *stack, size_t len, uintptr_t *list, size_t count);
// The order for the X server. There must be room for len + count + 2 windows at out.
void facet_stack_server(const Mapped *windows, size_t len, const uint32_t *overlays, size_t count, uint32_t roof, uint32_t floor, uint32_t *out);
}

}
