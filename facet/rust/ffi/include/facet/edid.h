/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What a display says about itself, as rust/ffi/src/edid.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/colorspace.h"

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

template<size_t Room>
struct ShortText
{
    size_t length;
    char bytes[Room];
};

struct ClaimedGamut
{
    enum class Kind : uint32_t {
        Unknown,
        Real,
        Impossible,
    };

    // Red, green, blue and white.
    xy colors[4];
    Kind kind;
};

struct EdidFacts
{
    ClaimedGamut defaultGamut;
    ClaimedGamut gamut;
    double darkest;
    // These are 0 if the display doesn't say.
    double brightest;
    double average;
    ShortText<3> code;
    ShortText<13> maker;
    ShortText<13> name;
    ShortText<13> serial;
    ShortText<40> identifier;
    // In millimeters.
    int size[2];
    int native[2];
    uint32_t slowest;
    bool hasNative;
    bool pq;
    bool bt2020;
};

extern "C" {
// Whether this is an EDID. Otherwise nothing is written.
bool facet_edid_read(const uint8_t *data, size_t length, EdidFacts &facts);
// Who has the three letters. Returns how long the name is and writes where in the list it begins.
size_t facet_edid_vendor(const char *list, size_t length, const char *code, size_t &start);
}

}
