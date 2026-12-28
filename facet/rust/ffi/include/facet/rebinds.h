/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What buttons do instead of what they were made for, as rust/ffi/src/rebinds.rs offers it. Both files must say the same. Keys are
    Qt's, with their modifiers, and codes are those of Linux.
*/
#pragma once

#include "facet/keys.h"
#include "facet/text.h"

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{
struct Rebinds;

enum class RebindSource : uint8_t {
    Pointer,
    Pad,
    Tool,
    Dial,
    Ring,
};

struct Rebound
{
    bool button; // it's about a button at all
    bool wrong; // nobody knows what it's supposed to do
};

// Keys that go together, in this order.
struct KeyCodes
{
    uint32_t all[5];
    uint32_t count;
    const uint32_t *begin() const { return all; }
    const uint32_t *end() const { return all + count; }
};

enum class RebindWhat : uint8_t {
    Pass, // it stays what it is
    Swallow,
    Key,
    Tap, // pressed and released at once
    Button,
    ToolButton,
    Scroll,
};

struct RebindAnswer
{
    RebindWhat what;
    bool place; // the pointer goes to the pen first
    uint32_t number; // the key or the button
    KeyCodes codes; // to press before a button of the mouse, or where C++ found the key
};

extern "C" {
Rebinds *facet_rebinds_new();
void facet_rebinds_free(Rebinds *all);
// Without what is held
void facet_rebinds_clear(Rebinds *all);
// One line of the settings. The keys are the second and the third word as a key, or 0.
Rebound facet_rebinds_add(Rebinds *all, RebindSource source, Utf16 device, Utf16 button, Utf16 mode, const Utf16 *words, size_t count, const uint32_t (&keys)[2]);
RebindAnswer facet_rebinds_answer(const Rebinds *all, RebindSource source, Utf16 device, uint32_t button, uint32_t mode, bool pressed, double turned);
// A button of a mouse, a tablet or a pen went down, and this instead of it.
void facet_rebinds_hold(Rebinds *all, RebindSource source, Utf16 device, uint32_t button, const RebindAnswer &sent);
// What goes up with that button, if anything went down. The settings and the keyboard may have changed since then.
bool facet_rebinds_release(Rebinds *all, RebindSource source, Utf16 device, uint32_t button, RebindAnswer &sent);
// Lets go of the next one, if there is one.
bool facet_rebinds_let_go(Rebinds *all, RebindAnswer &sent);
// How far a ring was turned since start, or false if no finger is there any more.
bool facet_rebinds_turn(double &start, double position, double &turned);
// The code of a key that is only a modifier, or 0
uint32_t facet_rebinds_modifier(uint32_t key);
// The symbols to look for on the keyboard. Returns how many there are.
size_t facet_rebinds_symbols(uint32_t key, uint32_t (&symbols)[mostSymbols]);
KeyCodes facet_rebinds_codes(uint32_t key, uint32_t code, uint32_t level);
}
}
