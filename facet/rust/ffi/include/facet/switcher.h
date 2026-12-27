/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The window switcher's list and steps, as rust/ffi/src/switcher.rs offers them. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin
{
class Window;
}

namespace KWin::Facet
{

struct SwitcherWindow
{
    Window *window;
    Window *modal;
    bool modalMinimized;
    bool minimized;
    bool onDesktop;
    bool onActivity;
    bool onScreen;
    bool offered; // can be switched to at all
};

struct SwitcherRules
{
    // As in TabBoxConfig
    int desktops;
    int activities;
    int applications;
    int minimized;
    int screens;
    Window *active;
    Window *first; // comes first wherever it was
    Window *desktop; // the entry for the desktop itself
    bool minimizedLast;
};

// One window for the switcher without a list: whether it has a place in the order, and whether it can have its turn now.
struct SwitcherTurn
{
    bool counts;
    bool ready;
};

struct SwitcherKeys
{
    const uint32_t *data;
    size_t len;
};

struct SwitcherPress
{
    uint32_t key; // as in QKeyCombination
    uint32_t mode; // as in TabBoxMode
    int row;
    int rows;
    bool repeated; // because somebody holds the key
};
enum class SwitcherDeed : uint8_t {
    Nothing,
    Cancel, // close it, and stay where one was
    Pass, // the list gets the key
    Change, // take what is chosen, and go on in another mode
    Step,
};
struct SwitcherAnswer
{
    SwitcherDeed deed;
    bool forward;
    uint32_t mode;
};

extern "C" {
// Writes the windows to list to found, which needs room for one more than there are, and returns how many there are.
size_t facet_switcher_list(const SwitcherWindow *windows, size_t len, const SwitcherRules &rules, bool (*sameApplication)(const Window *, const Window *), Window **found);
// The row next to this one. -1 means that none is chosen.
int facet_switcher_step(int row, int count, bool forward);
// The number of the next window that is ready, or -1.
ptrdiff_t facet_switcher_beside(const SwitcherTurn *windows, size_t len, size_t from, bool forward);
// What a key does while the switcher is open. Each mode has two shortcuts, forward and backward.
SwitcherAnswer facet_switcher_press(const SwitcherPress &press, const SwitcherKeys *shortcuts, size_t len);
// The steps for a turn of the wheel, more than none for forward. rest is what earlier turns have left over.
int facet_switcher_wheel(int &rest, int x, int y);
}

}
