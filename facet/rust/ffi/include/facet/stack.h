/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Which window is above which, as rust/ffi/src/stack.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

struct Constraints;

struct Layered
{
    uintptr_t window;
    uint32_t layer;
    // The windows of an X11 program that belong together. 0 for all others.
    uintptr_t group;
    uintptr_t screen;
};

extern "C" {
Constraints *facet_constraints_new();
void facet_constraints_free(Constraints *constraints);
bool facet_constraints_add(Constraints *constraints, uintptr_t below, uintptr_t above);
bool facet_constraints_remove(Constraints *constraints, uintptr_t below, uintptr_t above);
void facet_constraints_forget(Constraints *constraints, uintptr_t window);
bool facet_constraints_applies(const Constraints *constraints, uintptr_t below, uintptr_t above);
// Everything starts at the bottom. There must be room for len windows at out.
void facet_constraints_arrange(const Constraints *constraints, const Layered *windows, size_t len, uintptr_t *out);
}

}
