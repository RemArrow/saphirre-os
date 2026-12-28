/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Which graphics card draws, as rust/ffi/src/choice.rs decides it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

struct Card
{
    // The processor pretends to be one.
    bool software;
    uint32_t internal = 0;
    uint32_t desktop = 0;
    uint32_t displays = 0;
};

// A card that the kernel knows.
struct FoundCard
{
    bool pluggable; // it can be gone at any time
    bool boot; // the computer has started with it
};

extern "C" {
size_t facet_cards_best(const Card *cards, size_t count);
// Writes the places of the cards in the list, the most important one first.
void facet_cards_order(const FoundCard *cards, size_t count, size_t *order);
// Calls found for each path, which it has to copy.
void facet_paths_split(const char *text, size_t length, void *context, void (*found)(void *context, const char *path, size_t length));
}

}
