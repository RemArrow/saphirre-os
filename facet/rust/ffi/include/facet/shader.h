/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    How programs for the graphics card are put together, as rust/ffi/src/shader.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/gpu.h"

namespace KWin::Facet
{
struct ShaderFile
{
    Text text;
    bool isThere;
};
struct ShaderFiles
{
    void *context;
    ShaderFile (*find)(void *context, Text line, Text name);
    void (*take)(void *context, Text text);
};
enum class ShaderTrouble : uint8_t {
    None,
    TooDeep,
    Missing,
};

extern "C" {
void facet_shader_defines(uint32_t traits, void *context, void (*take)(void *context, Text text));
ShaderTrouble facet_shader_prepare(Text source, bool isNew, bool isForVertices, uint32_t depth, const ShaderFiles &files);
// Steps are 1 for curves, 2 for a matrix, 3 for a table and 0 for others.
size_t facet_shader_profile(const uint8_t *steps, size_t len, int (&places)[5]);
}
}
