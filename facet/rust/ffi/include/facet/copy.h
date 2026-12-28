/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    How a picture gets from one graphics card to another, as rust/ffi/src/copy.rs decides it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin
{
class Rect;
}

namespace KWin::Facet
{

struct CopyCard
{
    // Memory of the processor has to begin at a multiple of this, if the card can work with it at all.
    uint64_t alignment;
    bool hasAlignment;
    bool internal;
    // The kernel knows it.
    bool real;
    bool nvidia;
    bool intel;
    bool amd;
    bool vulkan;
};

struct CopyRoute
{
    // Where the first copy goes.
    enum class Memory : uint8_t {
        // Memory of the processor that both cards work with.
        Shared,
        Software,
        Source,
        Target,
    };

    // Of shared memory.
    uint64_t alignment;
    // How many of the memories there are. They should be tried in this order.
    size_t count;
    Memory memories[3];
    // Another copy goes from there to the memory of the target.
    bool twice;
};

struct CopyOffer
{
    const uint64_t *modifiers;
    size_t count;
    uint32_t format;
};

struct CopyOffers
{
    const CopyOffer *data;
    size_t count;
};

struct CopyPicture
{
    uint64_t modifier;
    uint32_t format;
    // It is in memory that both cards share.
    bool shared;
};

struct CopyWay
{
    // The pixels can be moved as they are.
    bool plain;
    bool targetAsBytes;
    // Only if the target can't be used as bytes in the end.
    bool sourceAsBytes;
};

// What the user wants is less than 0 for nothing in particular, and 0 for no.
extern "C" {
CopyRoute facet_copy_to_display(const CopyCard &source, const CopyCard &target, bool software);
CopyRoute facet_copy_to_drawing(const CopyCard &source, const CopyCard &target, bool software, uint64_t modifier);
bool facet_copy_may_use_vulkan(const CopyCard &card, const CopyCard &other, bool toProcessor, bool shared, int wanted);
bool facet_copy_prefers_linear(const CopyCard &card, int wanted);
// Writes the format and its modifiers, and returns how many of them there are, which is 0 if there is no format. There has to
// be space for as many as any offer of the source has.
size_t facet_copy_format(uint32_t wanted, CopyOffers source, CopyOffers target, bool linear, uint32_t &format, uint64_t *modifiers, size_t space);
CopyWay facet_copy_way(const CopyPicture &source, const CopyPicture &target, bool canMove);
// Writes where each rectangle begins among the bytes. Returns how many pixels fit in a row, or 0 if the format isn't known.
uint32_t facet_copy_offsets(const Rect *rects, size_t count, uint32_t pitch, uint32_t format, uint32_t *offsets);
}

}
