/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Clicks of a pointer that rests, and what lights up dark screens, as rust/ffi/src/dwell.rs offers them. Both files must
    say the same.
*/
#pragma once

#include "facet/filter.h"

namespace KWin::Facet
{
struct Dwell
{
    int choice; // a number from the settings or other programs
    bool isDragging = false;
    bool hasStart = false;
    QPointF start = {}; // where it has to move away from
};
struct DwellPress
{
    uint32_t button;
    int time; // milliseconds from now
    bool isDown;
};
struct DwellPresses
{
    DwellPress presses[4];
    uint32_t count;
};

// What becomes of the time of the first tap
enum class FirstTap { Stays, Now, Gone };
struct Taps
{
    FirstTap first;
    bool isSecond;
    bool lightsUp;
};

extern "C" {
// Whether the pointer begins to rest there
bool facet_dwell_moves(Dwell &dwell, const QPointF &to, int threshold);
DwellPresses facet_dwell_presses(const Dwell &dwell);
// Whether the usual choice comes back after that
bool facet_dwell_pressed(Dwell &dwell, bool isLocked);

FilterAnswer facet_dark_key(bool isMedia, bool isWakeUp, bool isDown, bool isUp);
// Whether a key types a letter or helps to type one. The letter is what it types, or 0.
bool facet_dark_types(uint32_t keysym, uint32_t letter);
// The first tap began that many milliseconds ago, or less than 0 if there was none.
Taps facet_dark_down(bool isAlone, int64_t since, bool isSecond, int limit);
Taps facet_dark_up(bool isLast, int64_t since, bool isSecond, int limit, bool isCovered);
}
}
