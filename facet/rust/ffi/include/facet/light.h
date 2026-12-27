/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    How bright the next frame is and how the display takes it, as rust/ffi/src/light.rs offers it. Both files must say the same.
*/
#pragma once

#include "effect/globals.h"

#include <cstdint>

namespace KWin::Facet
{

struct Light
{
    double wish;
    double now;
    double dimmingWish;
    double dimming;
    int refreshRate;
    // Below 0 without a backlight that we can change
    int steps;
    bool known;
    bool hdr;
    bool internal;
    bool automatic;
};
struct Shine
{
    double brightness;
    double dimming;
};
struct Headroom
{
    // Not a number if the display can't do that
    double goal;
    double next;
};

extern "C" {
Shine facet_light_next(const Light &light);
bool facet_light_can_boost(const Light &light);
// The frame takes that many nanoseconds.
Headroom facet_light_boost(const Light &light, double wish, double most, double now, int64_t frame);
bool facet_light_unfinished(const Light &light, const Shine &shown, const Headroom &headroom);

// The policy is a VrrPolicy. Any other number is as good as Never.
PresentationMode facet_frame_mode(bool canWait, int policy, bool asked, bool tears);
// In nanoseconds. The slowest refresh rate is in hertz, or 0 if it isn't known.
int64_t facet_cursor_delay(uint32_t slowest);
}

}
