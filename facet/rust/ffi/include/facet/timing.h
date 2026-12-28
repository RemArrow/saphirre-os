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
    int refreshRate = 60000;
    int maxPendingFrames = 1;
    std::chrono::nanoseconds safetyMargin{0};
    PresentationMode mode = PresentationMode::VSync;
};

// What draws the frames of one display, see rust/timing/src/waiting.rs. C++ may count the frames that are on their way, say
// that one is being put together, and change the display, but not its refresh rate.
struct Loop
{
    Schedule schedule;
    Display display;
    int pending;
    int inhibited;
    bool preparing;
    bool waits;
    int64_t wanted;
};

// What is true at the moment of a call
struct Moment
{
    int64_t now;
    bool planned; // the timer for the next frame is running
    bool ending; // the whole program is
};

static_assert(sizeof(std::chrono::nanoseconds) == sizeof(int64_t) && std::is_standard_layout_v<Loop>);
static_assert(sizeof(Schedule) == 8 * sizeof(int64_t) && sizeof(Display) == 3 * sizeof(int64_t) && sizeof(Loop) == 14 * sizeof(int64_t));

extern "C" {
Loop facet_loop_new(const Display &display);
// Those with a start return whether the timer has to start, or to start again, and write for when.
bool facet_loop_ask(Loop &loop, int64_t notBefore, const Moment &moment, int64_t &start);
bool facet_loop_dropped(Loop &loop, const Moment &moment, int64_t &start);
// After facet_schedule_presented and facet_schedule_rendered
bool facet_loop_completed(Loop &loop, const Moment &moment, int64_t &start);
// Returns whether it's another one. Then facet_loop_again makes a new plan.
bool facet_loop_set_refresh_rate(Loop &loop, int refreshRate);
bool facet_loop_again(Loop &loop, const Moment &moment, int64_t &start);
// Returns whether to stop the timer.
bool facet_loop_inhibit(Loop &loop);
bool facet_loop_uninhibit(Loop &loop, const Moment &moment, int64_t &start);
bool facet_schedule_presented(Schedule &schedule, int64_t time, int64_t now);
void facet_schedule_rendered(Schedule &schedule, int64_t took, int64_t presented);
int64_t facet_schedule_predicted_render_time(const Schedule &schedule);
}

}
