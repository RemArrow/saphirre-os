/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    A game controller as a keyboard and a mouse, as rust/ffi/src/gamepad.rs offers it. Both files must say the same. Codes are those
    of Linux.
*/
#pragma once

#include "facet/rebinds.h"

namespace KWin::Facet
{
struct Gamepad;

// The least and the most that an axis says.
struct GamepadRange
{
    int32_t least;
    int32_t most;
};

enum class GamepadWhat : uint8_t {
    Nothing,
    Codes, // one after the other
    Key, // of Qt's, wherever it is on this keyboard
    Button,
    Keyboard, // shows or hides the one on the screen
    Move, // the pointer moves from now on if pressed, or else it stops
};

struct GamepadAnswer
{
    GamepadWhat what;
    bool pressed;
    uint32_t number; // the key or the button
    KeyCodes codes;
    KeyCodes before; // these go up before anything else happens
};

extern "C" {
// Left and right, up and down, for the left stick and then for the right one.
Gamepad *facet_gamepad_new(const GamepadRange (&ranges)[4]);
void facet_gamepad_free(Gamepad *pad);
// An event of Linux, and the most that its axis says.
GamepadAnswer facet_gamepad_event(Gamepad *pad, uint16_t kind, uint16_t code, int32_t value, int32_t most);
// After GamepadWhat::Key: where that key was on the keyboard. The button lets go of exactly this.
void facet_gamepad_hold(Gamepad *pad, uint16_t code, const KeyCodes &codes);
// Lets go of the next thing that is held, if there is one.
bool facet_gamepad_let_go(Gamepad *pad, GamepadAnswer &answer);
// How far the pointer goes every five milliseconds while it moves.
void facet_gamepad_step(const Gamepad *pad, double (&step)[2]);
}
}
