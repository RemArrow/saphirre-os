/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Night Light, as rust/ffi/src/night.rs offers it. Both files must say the same. Temperatures are in kelvin, times in
    milliseconds since 1970.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{
struct Night;

// A change from day to night or back takes from here to there.
struct NightSpan
{
    int64_t start = 0;
    int64_t end = 0;
    bool valid = false; // otherwise there is none
};

struct NightChange
{
    NightSpan span;
    bool morning = false;
    bool started = false;
};

// The time, and the changes before and after it.
struct NightSky
{
    int64_t now = 0;
    NightChange previous;
    NightChange next;
};

// What the settings say. Any number will do.
struct NightWishes
{
    bool enabled;
    int32_t mode;
    int32_t day;
    int32_t night;
};

struct NightFacts
{
    bool enabled;
    bool running;
    bool inhibited;
    bool constant;
    bool daylight;
    int32_t current;
    int32_t target;
    NightSpan previous;
    NightSpan next;
};

enum class NightEvent : uint8_t {
    Begin, // every screen needs its colour
    Leave, // another session has the screens
    Refresh, // another time or schedule
    Toggle,
    Inhibit,
    Release,
    EndPreview,
    // The timers, in the order in which NightSteps has them. The last one is EndPreview.
    NextDue,
    SlowDue,
    QuickDue,
};

enum class NightDeed : uint8_t {
    Apply, // the screens get the current temperature
    Wrong, // the next change isn't in the future
    // The others say what is new.
    Enabled,
    Running,
    Inhibited,
    Mode,
    Daylight,
    Current,
    Target,
    Previous,
    Next,
};

struct NightStep
{
    NightDeed deed;
    NightFacts facts; // as they were at this point
};

// The steps are only there until the next call.
struct NightSteps
{
    const NightStep *data;
    size_t len;
    int32_t timers[4]; // the new time, -1 to stop it, -2 to leave it alone
};

extern "C" {
Night *facet_night_new();
void facet_night_free(Night *night);
NightFacts facet_night_facts(const Night *night);
// NightEvent::Refresh has to follow, with the schedule that belongs to these settings.
NightSteps facet_night_settings(Night *night, NightWishes wishes);
NightSteps facet_night_event(Night *night, NightEvent event, const NightSky &sky);
NightSteps facet_night_preview(Night *night, uint32_t kelvin, const NightSky &sky);
}
}
