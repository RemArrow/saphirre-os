/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Who gets the keyboard next, as rust/ffi/src/next.rs offers it. Both files must say the same.
*/
#pragma once

namespace KWin::Facet
{

// What each of these means is at Successors in rust/policy/src/next.rs.
struct Successors
{
    bool clicks = false;
    bool showingDesktop = false;
    bool prefersPointer = false;
    bool wallpaper = false;
    bool pointed = false;
    bool pointedUnfit = false;
    bool parent = false;
    bool recent = false;
    bool active = false;
    bool carried = false;
};

enum class Next : int {
    None,
    Wallpaper,
    Pointed,
    Parent,
    Recent,
    Active,
};

extern "C" {
// After the active window is gone.
Next facet_next_after(const Successors &successors);
// On another virtual desktop.
Next facet_next_arriving(const Successors &successors);
}

}
