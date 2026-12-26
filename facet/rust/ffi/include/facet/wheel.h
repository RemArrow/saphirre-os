/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    See rust/ffi/src/wheel.rs. Both files must say the same.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{

struct Wheel
{
    double distance;
    int64_t time;
    int32_t remainder;
    int32_t direction;
};

struct Scroll
{
    int32_t distance;
    int32_t clicks;
};

extern "C" Scroll facet_wheel_turn(Wheel &wheel, double distance, int32_t units, int64_t time);

}
