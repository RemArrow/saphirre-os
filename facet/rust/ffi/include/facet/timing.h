/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    When to draw, as rust/ffi/src/timing.rs offers it. Both files must say the same.
*/
#pragma once

#include "effect/globals.h"

#include <chrono>
#include <cstdint>

namespace KWin::Facet
{

// Only Rust changes what is in here.
struct Schedule
{
    std::chrono::nanoseconds lastPresentation{0};
    std::chrono::nanoseconds nextPresentation{0};
    std::chrono::nanoseconds notBefore{0};
    struct
    {
        std::chrono::nanoseconds average{0};
        std::chrono::nanoseconds variance{0};
        std::chrono::nanoseconds lastAdd{0};
        bool started = false;
    } journal;
    bool tripleBuffering = false;
    int calmFrames = 0;
};

struct Display
{
    int refreshRate;
    int maxPendingFrames;
    std::chrono::nanoseconds safetyMargin;
    PresentationMode mode;
};

static_assert(sizeof(std::chrono::nanoseconds) == sizeof(int64_t) && std::is_standard_layout_v<Schedule>);
static_assert(sizeof(Schedule) == 8 * sizeof(int64_t) && sizeof(Display) == 3 * sizeof(int64_t));

extern "C" {
bool facet_schedule_plan(Schedule &schedule, const Display &display, int64_t now, int64_t after, int64_t notBefore, bool planned, int64_t &start);
bool facet_schedule_is_earlier(const Schedule &schedule, int64_t notBefore);
bool facet_schedule_presented(Schedule &schedule, int64_t time, int64_t now);
void facet_schedule_rendered(Schedule &schedule, int64_t took, int64_t presented);
int64_t facet_schedule_predicted_render_time(const Schedule &schedule);
}

}
