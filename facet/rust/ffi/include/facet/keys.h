/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Keys, and help for people who need it with the keyboard, as rust/ffi/src/keys.rs offers it. Both files must say the same.
    Modifiers are the bits of Xkb::Modifier.
*/
#pragma once

#include <QPointF>

#include <cstddef>
#include <cstdint>

namespace KWin
{
enum class KeyboardKeyState;

namespace Facet
{
struct BounceKeys;
struct SlowKeys;
struct SlowBells
{
    bool press = false;
    bool reject = false;
    bool accept = false;
};
struct SlowResult
{
    KeyboardKeyState state;
    bool consumed;
    bool bell;
};
struct StickyConfig
{
    bool lock = false;
    bool notify = false;
    bool autoOff = false;
    bool bell = false;
};
struct StickyKeys
{
    uint32_t pressed = 0;
    uint32_t latched = 0;
    uint32_t locked = 0;
    StickyConfig config;
};
struct StickyChanges
{
    uint32_t latch;
    uint32_t unlatch;
    uint32_t lock;
    uint32_t unlock;
    bool bell;
    bool notify;
    bool disable;
};
struct MouseKeys
{
    uint32_t held = 0;
    uint32_t button = 0;
    int step = 0;
    int stepsToMax = 0;
    int curve = 0;
    int maxSpeed = 0;
    bool enabled = false;
};
enum class MouseAction {
    Pass,
    Consume,
    Delay, // move once now, and keep moving after a delay
    Move,
    Stop,
    Click,
};

// No key has more.
constexpr size_t mostSymbols = 4;

extern "C" {
// Writes the symbols of X11 for a key of Qt's, and returns how many there are.
size_t facet_key_symbols(uint32_t key, bool onKeypad, bool withShift, uint32_t *symbols);

BounceKeys *facet_bounce_new();
void facet_bounce_free(BounceKeys *keys);
void facet_bounce_clear(BounceKeys *keys);
// The time is in microseconds, the delay in milliseconds.
bool facet_bounce_filter(BounceKeys *keys, int key, KeyboardKeyState state, int64_t time, int delay);

SlowKeys *facet_slow_new();
void facet_slow_free(SlowKeys *keys);
void facet_slow_clear(SlowKeys *keys);
// The time is in nanoseconds, the delay in milliseconds.
SlowResult facet_slow_filter(SlowKeys *keys, int key, KeyboardKeyState state, int64_t now, int delay, SlowBells bells);

StickyChanges facet_sticky_configure(StickyKeys &keys, StickyConfig config, bool enabled);
StickyChanges facet_sticky_key(StickyKeys &keys, uint32_t modifier, KeyboardKeyState state);
uint32_t facet_sticky_unlatch(StickyKeys &keys);

void facet_mouse_configure(MouseKeys &keys, bool enabled, int stepsToMax, int curve, int maxSpeed);
MouseAction facet_mouse_key(MouseKeys &keys, uint32_t scanCode, KeyboardKeyState state);
QPointF facet_mouse_motion(MouseKeys &keys, bool repeat);
}

}
}
