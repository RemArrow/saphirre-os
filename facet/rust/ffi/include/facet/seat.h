/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The buttons of the mouse, the keys and what programs hear about scrolling, as rust/ffi/src/seat.rs offers it. Both
    files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>
#include <memory>

namespace KWin::Facet
{

struct Buttons;
struct Keys;

// What happens after a button changed.
enum class ButtonStep : uint32_t {
    Ignore, // something is being dragged
    Send,
    SendAndLook, // and then see which surface is under the pointer
    Drop,
};

// Somebody scrolls.
struct AxisTurn
{
    double distance;
    int32_t units; // of a wheel, 120 for a click
    int32_t clicks; // for programs that only know whole clicks, and the distance since the last one
    int32_t clickDistance;
    uint32_t source; // PointerAxisSource
};

// What a program hears about that, in this order.
struct AxisEvents
{
    int32_t source; // as the protocol numbers it, or -1
    bool direction;
    bool units;
    int32_t clicks; // or 0
    bool moved;
    double distance;
    bool stopped;
};

extern "C" {
Buttons *facet_buttons_new();
void facet_buttons_free(Buttons *buttons);
// The serial is that of this change. The drag is that of the press that something is being dragged with, if it is.
ButtonStep facet_buttons_change(Buttons *buttons, uint32_t code, uint32_t serial, bool pressed, const uint32_t *drag);
// The serial of a button's last change, or 0.
uint32_t facet_buttons_serial(const Buttons *buttons, uint32_t code);
bool facet_buttons_pressed(const Buttons *buttons, uint32_t code);
bool facet_buttons_any_pressed(const Buttons *buttons);
// Whether this is the serial of a press that still lasts.
bool facet_buttons_holds(const Buttons *buttons, uint32_t serial);
// The kernel's number for a Qt::MouseButton, or 0.
uint32_t facet_button_code(uint32_t button);

AxisEvents facet_axis_events(const AxisTurn &turn, uint32_t version);

Keys *facet_keys_new();
void facet_keys_free(Keys *keys);
// Another program gets the keyboard while these are down.
void facet_keys_begin(Keys *keys, const uint32_t *down, size_t count);
// Whether the program hears about it. The state is a KeyboardKeyState.
bool facet_keys_change(Keys *keys, uint32_t key, uint32_t state);
// Until the next change.
const uint32_t *facet_keys_down(const Keys *keys, size_t &count);
// How often a program of this version should repeat a key in a second.
int32_t facet_key_rate(int32_t rate, uint32_t version);
}

struct FreeButtons
{
    void operator()(Buttons *buttons) const { facet_buttons_free(buttons); }
};
struct FreeKeys
{
    void operator()(Keys *keys) const { facet_keys_free(keys); }
};

}
