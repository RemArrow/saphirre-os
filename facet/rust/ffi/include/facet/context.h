/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What OpenGL and EGL can do, as rust/ffi/src/context.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/gpu.h"

namespace KWin::Facet
{
struct ContextFeatures
{
    bool timerQueries;
    bool textureStorage;
    bool textureSwizzle;
    bool argb32Textures;
    bool rgTextures;
    bool deepTextures;
    bool blits;
    bool packedDepthStencil;
    bool depth24Bits;
    bool mapBufferRange;
    bool bufferStorage;
    bool syncFences;
    bool indexedQuads;
    bool packInvert;
    bool isEnough;
};
struct ContextWish
{
    bool robust;
    bool resetOnVideoMemoryPurge;
    bool realtime;
    bool highPriority;
};

extern "C" {
// Extensions are names with spaces between them.
ContextFeatures facet_context_features(VersionParts version, Text extensions);
bool facet_extensions_have(Text extensions, Text name);
// What to ask EGL for, the best one first. Returns how many there are.
size_t facet_context_wishes(Text extensions, ContextWish (&all)[8]);
size_t facet_context_attributes(const ContextWish &wish, int majorVersion, int (&all)[11]);
}
}
