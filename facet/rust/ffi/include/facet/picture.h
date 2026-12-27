/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Which part of its picture a program shows, and what it hears when that was on the screen, as rust/ffi/src/picture.rs
    offers it. Both files must say the same.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{

enum class PictureCut : uint32_t {
    Whole, // all of it, in its own size
    Part,
    Wrong,
};

// As the protocol splits it.
struct PictureShown
{
    uint32_t secondsHigh;
    uint32_t secondsLow;
    uint32_t nanoseconds;
    uint32_t flags;
};

extern "C" {
// Numbers as they come from the program, the first ones in steps of 1/256.
PictureCut facet_picture_source(int32_t x, int32_t y, int32_t width, int32_t height);
PictureCut facet_picture_destination(int32_t width, int32_t height);
// `mode` is PresentationMode. `straight`: the program's memory went to the screen without a copy.
PictureShown facet_picture_shown(int64_t nanoseconds, uint32_t mode, bool straight);
uint32_t facet_picture_refresh(int64_t nanoseconds, uint32_t mode, int32_t version);
}

}
