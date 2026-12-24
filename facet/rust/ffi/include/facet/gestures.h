/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Gestures, as rust/ffi/src/gestures.rs offers them. Both files must say the same.
*/
#pragma once

#include "effect/globals.h"

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

struct Recognizer;

enum class GestureEventKind {
    Started,
    Progress,
    Triggered,
    Cancelled,
};

struct GestureEvent
{
    uintptr_t gesture;
    GestureEventKind kind;
    double progress;
    double x;
    double y;
};

// The events are only there until the recognizer's next call.
struct GestureEvents
{
    const GestureEvent *events;
    size_t len;
};

extern "C" {
Recognizer *facet_gestures_new();
void facet_gestures_free(Recognizer *recognizer);
void facet_gestures_register_swipe(Recognizer *recognizer, uintptr_t id, uint32_t fingers, SwipeDirection direction);
void facet_gestures_register_pinch(Recognizer *recognizer, uintptr_t id, uint32_t fingers, PinchDirection direction);
bool facet_gestures_unregister(Recognizer *recognizer, uintptr_t id);
GestureEvents facet_gestures_start_swipe(Recognizer *recognizer, uint32_t fingers);
GestureEvents facet_gestures_update_swipe(Recognizer *recognizer, double x, double y);
GestureEvents facet_gestures_end_swipe(Recognizer *recognizer);
GestureEvents facet_gestures_start_pinch(Recognizer *recognizer, uint32_t fingers);
GestureEvents facet_gestures_update_pinch(Recognizer *recognizer, double scale);
GestureEvents facet_gestures_end_pinch(Recognizer *recognizer);
GestureEvents facet_gestures_cancel(Recognizer *recognizer);
double facet_swipe_progress(SwipeDirection direction, double x, double y);
double facet_pinch_progress(double scale);
}

}
