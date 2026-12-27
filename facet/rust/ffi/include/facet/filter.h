/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What input filters do with keys and fingers, as rust/ffi/src/filter.rs offers it. Both files must say the same.
*/
#pragma once

#include <QPointF>
#include <cstdint>

namespace KWin::Facet
{

enum class FilterAnswer : uint32_t {
    Pass, // the next filter gets the event
    Take, // it ends here, and nothing happens
    Act,
};

enum class FrameTouch : uint32_t {
    Down,
    Motion,
    Up,
};

// The finger that pulls a window around, which is the first one that moves. Only Rust looks inside.
struct Puller
{
    int32_t finger = 0;
    bool known = false;
};

// What a key does while someone chooses a window or a place. x and y say how far the pointer moves.
struct Choice
{
    bool cancel;
    bool accept;
    int32_t x;
    int32_t y;
};

// Three fingers that swipe over a touchscreen.
struct Swipe;

// The screen below a finger, in millimeters and in logical pixels.
struct SwipeScreen
{
    int32_t realWidth;
    int32_t realHeight;
    int32_t width;
    int32_t height;
};

enum class SwipeStep : uint32_t {
    Pass, // the finger doesn't belong to a swipe
    Take, // it does, and nothing happens
    Start,
    Move,
    End,
    Cancel,
};

extern "C" {
// A finger, while the finger held or none (-1) holds the frame of a window.
FilterAnswer facet_filter_on_frame(FrameTouch touch, int32_t held, int32_t finger, bool frame);
bool facet_puller_moves(Puller &puller, int32_t finger);
// Whether lifting this finger lets go of the window.
bool facet_puller_lets_go(Puller &puller, int32_t finger);
Choice facet_filter_choice(uint32_t key, bool slow);

Swipe *facet_swipe_new();
void facet_swipe_free(Swipe *swipe);
bool facet_swipe_taken(const Swipe *swipe);
size_t facet_swipe_fingers(const Swipe *swipe);
// The time is in microseconds.
SwipeStep facet_swipe_down(Swipe *swipe, int32_t id, const QPointF &at, int64_t time, SwipeScreen screen);
SwipeStep facet_swipe_motion(Swipe *swipe, int32_t id, const QPointF &at, SwipeScreen screen, QPointF &way);
SwipeStep facet_swipe_up(Swipe *swipe, int32_t id);
// Whether there was one.
bool facet_swipe_cancel(Swipe *swipe);
}

}
