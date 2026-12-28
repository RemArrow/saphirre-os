/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Input from and for other programs, as rust/ffi/src/remote.rs offers it. Both files must say the same.
*/
#pragma once

#include <QPointF>

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// The devices that a program can have, in the order in which they appear and go away
enum RemoteDevice : uint32_t {
    RemoteAbsolute,
    RemotePointer,
    RemoteKeyboard,
    RemoteText,
    RemoteDevices, // how many there are
};

// What it can do has libei's numbers.
struct RemoteKind
{
    char name[16];
    uint32_t wanted; // it's there if the program wants to do any of this
    uint32_t can[4]; // in the order in which libei hears of it, the rest is zero
    bool screens; // knows where the screens are
    bool keymap;
};

// What a device holds down
struct RemoteHeld;

enum class RemoteTyping : uint32_t {
    Nothing,
    Plain,
    WithModifiers,
    OwnKeymap,
};

enum class RemoteHow : uint32_t {
    Smooth,
    Wheel,
    Stop,
};

struct RemoteMove
{
    double distance;
    int32_t clicks; // 120 for each
    bool there;
};

struct RemoteScroll
{
    RemoteHow how;
    double amount;
};

// A line on the edge of the desktop behind which another computer goes on
struct RemoteBarrier
{
    uint32_t id;
    bool upright;
    int32_t position;
    int32_t start;
    int32_t end;
};

extern "C" {

const RemoteKind (&facet_remote_kinds())[RemoteDevices];
// What a program may do that the user has allowed this for, with the numbers of the desktop portal.
uint32_t facet_remote_allowed(uint32_t portal, bool text);

RemoteHeld *facet_remote_held_new();
void facet_remote_held_free(RemoteHeld *held);
// Whether this changes anything.
bool facet_remote_press_key(RemoteHeld &held, uint32_t code, bool down);
bool facet_remote_press_button(RemoteHeld &held, uint32_t code, bool down);
// Lets go of the next one, if there is one.
bool facet_remote_let_go_key(RemoteHeld &held, uint32_t &code);
bool facet_remote_let_go_button(RemoteHeld &held, uint32_t &code);
void facet_remote_touch(RemoteHeld &held, int32_t id);
// Whether it was there.
bool facet_remote_lift(RemoteHeld &held, int32_t id);
// Whether there were any touches.
bool facet_remote_lift_all(RemoteHeld &held);

// How to type a character, given whether a key of the keymap has it.
RemoteTyping facet_remote_typing(uint32_t symbol, bool pressed, bool hasKey);

// One direction of an event from libei.
RemoteMove facet_remote_scrolled(RemoteHow how, double amount);
// An event for libei.
RemoteScroll facet_remote_scroll(double distance, int32_t clicks);

// Whether there is such a line. Slanted ones don't exist.
bool facet_remote_barrier(uint32_t id, const QPoint &from, const QPoint &to, RemoteBarrier &barrier);
// The first line that the mouse pointer is pushed across, or null.
const RemoteBarrier *facet_remote_crossed(const RemoteBarrier *all, size_t len, const QPointF &before, const QPointF &now, const QPointF &by);
}

}
