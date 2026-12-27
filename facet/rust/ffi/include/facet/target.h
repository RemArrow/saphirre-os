/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Which window gets an event, as rust/ffi/src/target.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{

// What someone looks for in the stack of windows, from the top.
enum class Search : uint32_t {
    Event,
    LockedEvent, // the same while the screen is locked
    Drop, // where something that is dragged could be dropped
    LockedKeys, // the lock screen's window for the keyboard
};

struct Sight
{
    bool deleted;
    bool here; // on this desktop and in this activity, and neither minimized nor hidden
    bool ready;
    bool lockScreen;
    bool aboveLock; // allowed above the lock screen, like an on-screen keyboard
    bool client;
};

// What a device talks to when it is over a window.
enum class Focus : uint32_t {
    Nothing,
    Window,
    Later, // as soon as it has a surface
};

extern "C" {
bool facet_target_counts(const Sight &window, Search search);
// Whether anything on the lock screen may go to this window.
bool facet_target_trusted(const Sight &window);
// Whether a press closes the open popups. It may be on a window of their program, but not on its title bar.
bool facet_target_closes_popups(bool related, bool decorated, bool inside);
Focus facet_target_focus(bool titleBar, bool window, bool surface, bool internal);
}

}
