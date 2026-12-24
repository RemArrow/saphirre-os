/*
    SPDX-FileCopyrightText: 2026 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "scene/opengl/atlas.h"
#include "facet/scene.h"
#include "main.h"
#include "opengl/eglcontext.h"
#include "opengl/gltexture.h"

namespace KWin
{

std::unique_ptr<AtlasOpenGL> AtlasOpenGL::create(const std::shared_ptr<EglContext> &context, const QList<QImage> &images)
{
    auto atlas = std::make_unique<AtlasOpenGL>(context);
    if (atlas->reset(images)) {
        return atlas;
    }

    return nullptr;
}

AtlasOpenGL::AtlasOpenGL(const std::shared_ptr<EglContext> &context)
    : m_context(context)
{
}

AtlasOpenGL::~AtlasOpenGL()
{
    (void)m_context->makeCurrent();
}

Atlas::Sprite AtlasOpenGL::sprite(uint spriteId) const
{
    return m_sprites.value(spriteId);
}

GLTexture *AtlasOpenGL::texture() const
{
    return m_texture.get();
}

bool AtlasOpenGL::update(uint sprite, const QImage &image, const Rect &damage)
{
    Q_ASSERT(!image.isNull());
    if (sprite >= m_sprites.size()) {
        return false;
    }

    upload(sprite, image, damage);
    return true;
}

void AtlasOpenGL::upload(uint spriteId, const QImage &image, const Rect &damage)
{
    const Facet::AtlasUpload part = Facet::facet_atlas_upload(m_sprites[spriteId], image.size(), damage);
    if (!part.rotated && part.source == damage) {
        m_texture->update(image, damage, m_sprites[spriteId].geometry.topLeft());
        return;
    }

    // TODO: Could we optimize it by issuing extra GLTexture::update() calls?
    Q_ASSERT(image.depth() == 32);
    QImage padded(part.target.size(), image.format());
    padded.fill(0);
    Facet::facet_atlas_copy(part, image.size(), reinterpret_cast<const uint32_t *>(image.constBits()), image.bytesPerLine() / 4, reinterpret_cast<uint32_t *>(padded.bits()));
    m_texture->update(padded, Rect(padded.rect()), part.target.topLeft());
}

bool AtlasOpenGL::reset(const QList<QImage> &images)
{
    QList<QSize> sizes;
    sizes.reserve(images.size());
    for (const QImage &image : images) {
        sizes.append(image.size());
    }

    QList<Sprite> sprites(images.size());
    const QSize textureSize = Facet::facet_atlas_layout(sizes.data(), sizes.size(), sprites.data());
    if (textureSize.isEmpty()) {
        m_texture.reset();
        m_sprites.clear();
        return false;
    }

    if (!m_texture || m_texture->size() != textureSize) {
        m_texture = GLTexture::allocate(GL_RGBA8, textureSize);
        if (!m_texture) {
            m_sprites.clear();
            return false;
        }
        m_texture->setContentTransform(OutputTransform::FlipY);
        m_texture->setFilter(GL_LINEAR);
        m_texture->setWrapMode(GL_CLAMP_TO_EDGE);
    }

    m_sprites = sprites;

    for (int i = 0; i < images.size(); ++i) {
        if (!images[i].isNull()) {
            upload(i, images[i], images[i].rect());
        }
    }

    return true;
}

} // namespace KWin
