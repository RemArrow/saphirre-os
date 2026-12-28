/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    How pictures lie in memory, as rust/ffi/src/buffer.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// In bytes. There can be more rows than the picture has.
struct BufferLayout
{
    uint32_t stride;
    uint32_t rows;
    uint32_t size;
};

// What to ask a driver for, one after the other. See rust/gpu/src/memory.rs.
struct BufferWish
{
    bool listed;
    bool any;
    bool rows;
};

extern "C" {
// These return false if there can't be such a picture.
bool facet_buffer_shared(uint32_t format, int width, int height, BufferLayout &layout);
bool facet_buffer_lent(uint32_t format, int width, int height, uint32_t pageSize, BufferLayout &layout);
bool facet_buffer_plain(uint32_t format, int width, int height, uint64_t alignment, BufferLayout &layout);
BufferWish facet_buffer_wish(const uint64_t *modifiers, size_t len);
}

}
