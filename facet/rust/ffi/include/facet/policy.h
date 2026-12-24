/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Window policy, as rust/ffi/src/policy.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin
{
class VirtualDesktop;
enum class FocusStealingPreventionLevel;

namespace Facet
{
struct Focus;
struct FocusWindow
{
    uintptr_t id;
    bool tabFocus;
    bool deleted;
};
struct Candidate
{
    bool shown;
    bool activity;
    bool desktop;
    bool output;
};

extern "C" {
Focus *facet_focus_new();
void facet_focus_free(Focus *focus);
void facet_focus_desktop(Focus *focus, uintptr_t desktop, bool add);
void facet_focus_remove(Focus *focus, uintptr_t window);
bool facet_focus_contains(const Focus *focus, uintptr_t window, uintptr_t desktop, bool recent);
void facet_focus_update(Focus *focus, FocusWindow window, int change, uintptr_t active, uintptr_t current, VirtualDesktop *const *desktops, size_t len);
void facet_focus_move(Focus *focus, FocusWindow window, uintptr_t reference, bool before, VirtualDesktop *const *desktops, size_t len, bool (*sameApp)(uintptr_t, uintptr_t));
uintptr_t facet_focus_first(const Focus *focus);
uintptr_t facet_focus_next(const Focus *focus, uintptr_t reference);
bool facet_focus_usable(Candidate candidate, bool previous, bool separate);
uintptr_t facet_focus_select(const Focus *focus, uintptr_t desktop, uintptr_t previous, bool activation, bool separate,
                             uintptr_t output, Candidate (*query)(uintptr_t, uintptr_t, bool, bool));
}

struct DesktopGrid
{
    int columns;
    int rows;
};

extern "C" {
DesktopGrid facet_desktop_layout(unsigned count, unsigned rows);
// Desktops are counted from 0. The direction has the values of VirtualDesktopManager::Direction.
int facet_desktop_neighbor(int count, int width, int index, int direction, bool wrap);
int facet_desktop_swipe(int count, int width, int index, bool horizontal, double offset, bool wrap);
}

// Who may take the keyboard or come to the front, see rust/policy/src/permission.rs.
struct Arrival
{
    FocusStealingPreventionLevel level;
    bool child;
    bool answers;
    bool expected;
    bool token;
    bool program;
    bool covers;
};
struct Claim
{
    FocusStealingPreventionLevel level;
    uint32_t used;
    bool saving;
};
struct Holder
{
    FocusStealingPreventionLevel level;
    uint32_t used;
    bool desktop;
    bool related;
};

extern "C" {
bool facet_permission_arrival(const Arrival &arrival);
// The holder may be null.
bool facet_permission_focus(const Claim &claim, const Holder *holder);
bool facet_permission_raise(const Claim &claim, const Holder *holder);
}

}
}
