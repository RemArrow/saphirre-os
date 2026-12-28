/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Pictures in memory that a program shares, as rust/ffi/src/shm.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// Where a program says that its picture is.
struct ShmPlace
{
    int32_t offset;
    int32_t width;
    int32_t height;
    int32_t stride;
    uint32_t format;
};

enum class ShmFault : uint32_t {
    None,
    Format,
    Size, // not all of it is in the shared memory, or a line has no room for its pixels
    Stride, // a line ends in the middle of a pixel
};

struct ShmAnswer
{
    ShmFault fault;
    uint32_t card; // the format as the graphics cards number it
    int32_t pixel; // the bytes of one
};

extern "C" {
// The numbers of the formats, always there.
const uint32_t *facet_shm_formats(size_t &count);
// The size is that of all the shared memory.
ShmAnswer facet_shm_check(const ShmPlace &place, int32_t size);
}

}
