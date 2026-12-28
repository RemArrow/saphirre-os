/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    X11 window policy. Keep in step with rust/ffi/src/x11.rs.
*/
#pragma once

#include "core/rect.h"
#include "utils/gravity.h"
#include <QMarginsF>
#include <cstddef>
#include <cstdint>

namespace KWin
{
enum class DecorationMode;
enum class DecorationPolicy;
enum class WindowType;

namespace Facet::X11
{
struct Frame {
    QMarginsF margins;
    double scale;
    bool decorated;
};
struct Resize {
    bool net, motif, fullscreen, special, applet, fixedSize, fixedPosition;
    Gravity::Kind gravity;
    QSizeF least, most;
};
enum class Drag { Ignore, Cancel, Move, Resize, KeyboardMove, KeyboardSize };
struct Start {
    bool restore, placed, ignorePosition, minimized;
};
struct Parent {
    bool special, current, all;
};
enum class Desktop { All, Current, Session, Parent };
struct Home {
    Desktop desktop;
    size_t parent;
};
struct Icon {
    bool minimized, attention;
};
struct Show {
    bool allow, switchDesktop, overrideActivity, underActive;
};
enum class Focus { Leave, Ask, Attention };
enum class Visibility { Hide, Keep, Show };
// What the X server has to be told.
struct MappingChange {
    bool map, unmap, restack;
};
enum class Missing { Refuse, Unknown, Creation };
enum class FocusEvent { Ignore, Record, Check };
struct Identity {
    uint32_t window, leader;
    int pid;
};
enum class Match { Different, Same, Roles };
struct Transient {
    uint32_t parent, property;
    bool cycle;
};
struct Node {
    size_t parent, group;
    bool transient, dialog;
    size_t begin, end;
};
struct Link {
    size_t child;
    bool removed;
};
struct Changes {
    int8_t fullscreen, vertical, horizontal, above, below, taskbar, pager, switcher, attention, modal;
};
struct Configure {
    bool notify, border, geometry, stack;
};
enum class Stack { Ignore, Above, Below, Raise, Lower, Toggle };
struct Sync {
    int32_t high;
    uint32_t low;
    bool enabled, pending, acked, resizing;
};

extern "C" {
QPointF facet_x11_position(const Frame &frame, const QPointF &at, bool toClient);
QSizeF facet_x11_size(const Frame &frame, const QSizeF &size, bool toClient);
Rect facet_x11_emulated(const Rect &window, int x, int y, const uint32_t *values, size_t count);
bool facet_x11_resizable(const Resize &resize);
Drag facet_x11_drag(uint32_t direction, uint8_t button, uint32_t pressed, bool touch, bool active, Gravity::Kind &gravity);
bool facet_x11_frameless(WindowType type, bool overrideHint);
DecorationMode facet_x11_decoration(DecorationPolicy policy, bool plugin, bool fullscreen, bool bare, bool extents, bool shadows);
bool facet_x11_movable(WindowType type, bool special, bool net, bool motif, bool fixed, bool enabled);
bool facet_x11_minimizable(WindowType type, bool special, bool transient, bool allowed, bool shownParent, bool tab);
bool facet_x11_maximizable(WindowType type, bool resizable, int restore, int full);
bool facet_x11_fullscreen(WindowType type, bool allowed);
uint32_t facet_x11_actions(bool movable, bool resize, bool minimize, bool maximize, bool full, bool close);

Start facet_x11_start(bool mapped, bool session, bool minimized, bool iconic, WindowType type, bool transient, bool net);
Home facet_x11_home(const Parent *parents, size_t count, bool modal, bool desktop, bool session, bool all, bool saved);
Icon facet_x11_icon(bool minimized, bool parents, bool shown, bool saving, bool visibleAncestor);
Show facet_x11_show(bool mapped, bool session, bool active, bool occupied, bool stacked, bool allowed, bool saving);
Focus facet_x11_focus(bool mapped, bool session, bool special, bool allow, bool current, bool wants);
Visibility facet_x11_visibility(bool minimized, bool powered, bool desktop, bool locked, bool activity);

// The numbers are those of X11Window::MappingState.
MappingChange facet_x11_mapping(int from, int to);
// Which number after the first four bytes of an event is the window that it is about, or -1.
int facet_x11_window_place(uint8_t kind, uint8_t shapeKind);

uint32_t facet_x11_update(uint32_t old, uint32_t time, uint32_t now);
uint32_t facet_x11_startup(uint32_t old, uint32_t time, bool group);
uint32_t facet_x11_used(uint32_t time, uint32_t group);
uint32_t facet_x11_fallback(uint32_t time, uint32_t now);
bool facet_x11_main_window(WindowType type);
Missing facet_x11_missing(bool session, bool prevent, bool other, bool transient, bool child, bool group, bool running);
uint32_t facet_x11_requestor(uint32_t time, uint32_t used);
FocusEvent facet_x11_focus_event(uint8_t mode, uint8_t detail, bool shown, bool current, uint32_t serial, uint32_t last, bool active);

Match facet_x11_compare(Identity a, Identity b, bool related, bool across, bool machine, bool sameClass);
bool facet_x11_roles(bool groupDialog, bool sameGroup, bool same, bool numbered, bool relaxed, bool active);
Transient facet_x11_verify(uint32_t window, uint32_t root, uint32_t hint, bool set, bool splash, const uint32_t *chain, size_t count);
bool facet_x11_has(const Node *nodes, size_t count, const Link *links, size_t length, size_t parent, size_t child);
void facet_x11_prune(const Node *nodes, size_t count, Link *links, size_t length, size_t members);

Changes facet_x11_changes(uint32_t state, uint32_t mask);
int facet_x11_maximize(uint32_t state);
Configure facet_x11_configure(uint32_t mask, bool interactive, bool fullscreen, bool splash);
uint32_t facet_x11_unmanaged(uint32_t mask, uint32_t (&values)[5]);
Stack facet_x11_stack(int detail, bool sibling, bool intersects, intptr_t window, intptr_t other);
int facet_x11_send(Sync &sync, bool interactive);
bool facet_x11_ack(Sync &sync);
bool facet_x11_waiting(const Sync &sync);
}
}
}
