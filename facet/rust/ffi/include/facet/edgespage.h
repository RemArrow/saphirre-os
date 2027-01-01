/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The pages for the edges of the screen, as rust/ffi/src/edgespage.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/text.h"
#include "facet/words.h"

#include <array>

namespace KWin::Facet
{

// What each edge is for, by the numbers of ElectricBorder and of the tasks. -1: nobody says.
using Edges = std::array<int, 8>;

struct EdgeTask
{
    Words name; // has "%1" in it for "of"
    const char *of; // or null
    const char *setting; // with a list of edges, for fingers after "Touch", or null for actions
    const char *effect; // that it needs, or null
    bool click; // not if windows get the focus just because the pointer is there
};

extern "C" {
// What edges can be for, one after the other. The first is nothing.
bool facet_edgespage_task(size_t number, EdgeTask *to);
// What the settings call an edge
const char *facet_edgespage_name(size_t edge);
// Gives a list of edges from the settings to a task.
void facet_edgespage_give(Edges &edges, int to, const int *list, size_t len);
// The list for the settings, if they said "before" until now, when the edges "had" been for something else. Needs room for
// that many and all edges.
size_t facet_edgespage_list(const Edges &edges, const Edges &had, int of, const int *before, size_t len, int *to);
// What the setting of an edge says from now on, or null if it can stay.
const char *facet_edgespage_written(int task, int had, Utf16 before);
}

}
