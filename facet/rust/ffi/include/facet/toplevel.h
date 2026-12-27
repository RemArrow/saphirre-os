/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What can be done with a window of a Wayland program, as rust/ffi/src/toplevel.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include "utils/gravity.h"

#include <QSizeF>

namespace KWin
{

enum class DecorationMode;
enum class DecorationPolicy;
enum class WindowType;

namespace Facet
{

// What each of these means is at Commit in rust/placement/src/commit.rs.
struct ToplevelCommit
{
    RectF frame;
    RectF before;
    RectF wanted;
    bool answers;
    bool fullscreen;
    bool moving;
    bool resized;
    Gravity::Kind wantedGravity;
    Gravity::Kind ownGravity;
};

enum class AfterCommit : int {
    Stay,
    Follow, // the pointer
    Confine, // to the screen
};

struct ToplevelPlace
{
    RectF frame;
    AfterCommit then;
};

extern "C" {
// Roles are those of Plasma's protocol, and -1 is a window without one.
WindowType facet_toplevel_kind(int role);
bool facet_toplevel_focusable(int role, bool asks, bool ready);
bool facet_toplevel_movable(WindowType type, bool special, bool fixed, bool enabled);
bool facet_toplevel_resizable(WindowType type, bool special, bool fullscreen, bool fixed, const QSizeF &least, const QSizeF &most);
bool facet_toplevel_maximizable(WindowType type, bool resizable, int restore, int full);
bool facet_toplevel_minimizable(WindowType type, bool special, bool transient, bool allowed);
// The wishes are the modes of the two protocols, or -1 if the program doesn't use one.
DecorationMode facet_toplevel_decoration(DecorationPolicy policy, bool plugin, bool fullscreen, bool shadows, int wish, int oldWish);
// What the program gets to know, as a mode of the older protocol.
int facet_toplevel_told(DecorationMode mode);
QSizeF facet_toplevel_inside(const QSizeF &size, const QSizeF &frame);
ToplevelPlace facet_toplevel_commit(const ToplevelCommit &commit);
RectF facet_gravity_apply(Gravity::Kind gravity, const RectF &window, const RectF &bounds);
}

}

}
