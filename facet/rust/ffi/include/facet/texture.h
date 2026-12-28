/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Pictures as textures, as rust/ffi/src/texture.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/gpu.h"

namespace KWin::Facet
{
struct TexturePixels
{
    uint32_t internalFormat;
    uint32_t format;
    uint32_t type;
    // The QImage::Format that the picture has to be turned into first
    int image;
};
struct TexturePart
{
    int x;
    int y;
    int width;
    int height;
};

extern "C" {
// The image is a QImage::Format.
TexturePixels facet_texture_pixels(int image, bool hasBgra);
void facet_texture_filters(uint32_t wanted, bool hasMipmaps, uint32_t &smaller, uint32_t &bigger);
// The left, bottom, right and top edge, counted from the bottom of something that is this high
void facet_texture_edges(TexturePart part, int height, bool mirrorsX, bool mirrorsY, int (&edges)[4]);
// Of an error or of what is wrong with a framebuffer. Empty if there is none.
Text facet_gl_name(uint32_t number);
}
}
