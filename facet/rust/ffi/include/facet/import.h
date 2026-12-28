/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Buffers from elsewhere, as rust/ffi/src/import.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{
struct ImportPlane
{
    int fd;
    uint32_t offset;
    uint32_t pitch;
};
struct ImportBuffer
{
    uint64_t modifier;
    int width;
    int height;
    uint32_t format;
    int planeCount;
    ImportPlane planes[4];
};
struct ImportFormat
{
    const uint64_t *modifiers;
    size_t count;
    uint32_t format;
    // OpenGL needs special programs to read it if its pixels are row by row.
    bool linearIsExternal;
};
struct ImportOffered;

extern "C" {
// The colours are a YUVMatrixCoefficients.
void facet_import_attributes(const ImportBuffer &buffer, int colors, bool isNarrow, int (&all)[51]);
// First gives all that can be read to take, then those that need no special programs.
void facet_import_arrangements(const uint64_t *modifiers, const uint32_t *isExternal, size_t len, void *context, void (*take)(void *context, const uint64_t *modifiers, size_t len));
// What programs know about one graphics card
ImportOffered *facet_import_offered_new();
void facet_import_offered_free(ImportOffered *offered);
// Gives what they should know too, in three groups. The first one is the best.
void facet_import_offers(const ImportFormat *all, size_t len, ImportOffered &offered, void *context, void (*offer)(void *context, size_t group, uint32_t format, const uint64_t *modifiers, size_t len));
}
}
