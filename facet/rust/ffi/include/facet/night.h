/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    As rust/ffi/src/night.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{
extern "C" {
int facet_night_limit(int64_t kelvin);
int facet_night_step(int current, int target);
int facet_night_quick(int current, int target, bool preview);
int facet_night_slow(int current, int target, int64_t remaining);
bool facet_night_daylight(bool started, bool morning, bool nextStarted, bool nextMorning);
int facet_night_target(int day, int night, bool constant, bool daylight);
int facet_night_temperature(int day, int night, bool running, bool constant, bool daylight, int64_t elapsed, int64_t duration);
}
}
