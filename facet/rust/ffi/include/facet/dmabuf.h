/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Whether what a program says about its picture on the graphics card can be true, as rust/ffi/src/dmabuf.rs offers it.
    Both files must say the same.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{

struct DmaBufPlane
{
    bool set = false;
    uint32_t offset = 0;
    uint32_t stride = 0;
    int64_t size = -1; // of its memory, or -1 if the kernel can't tell
    uint64_t modifier = 0;
};

enum class DmaBufAddFault : uint32_t {
    None,
    Index,
    Taken,
};

enum class DmaBufFault : uint32_t {
    None,
    NoPlanes,
    Missing, // there is a later plane, but not this one
    Empty,
    Overflow, // the numbers don't fit in 32 bits
    Offset, // it begins or ends behind the end of the memory
    Stride,
    Height,
    Modifiers, // not the same for all
};

struct DmaBufVerdict
{
    DmaBufFault fault;
    uint32_t plane; // which one it's about
};

extern "C" {
// Always for all four planes. Whether another one can have this number.
DmaBufAddFault facet_dmabuf_add(const DmaBufPlane *planes, uint32_t index);
// `modifier`: the one that was named last.
DmaBufVerdict facet_dmabuf_check(const DmaBufPlane *planes, uint64_t modifier, uint32_t width, uint32_t height);
}

}
