/*
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "scene/shadowitem.h"
#include "facet/scene.h"
#include "scene/itemrenderer.h"
#include "scene/ninepatch.h"
#include "scene/workspacescene.h"
#include "shadow.h"
#include "window.h"

namespace KWin
{

class DecorationShadowTextureCache
{
public:
    ~DecorationShadowTextureCache();
    DecorationShadowTextureCache(const DecorationShadowTextureCache &) = delete;
    static DecorationShadowTextureCache &instance();

    void unregister(RenderDevice *device, ShadowItem *shadowItem);
    std::shared_ptr<NinePatch> ninePatch(ShadowItem *shadowItem, ItemRenderer *renderer);

private:
    DecorationShadowTextureCache() = default;
    struct Data
    {
        std::shared_ptr<NinePatch> ninePatch;
        QList<ShadowItem *> shadowItems;
    };
    QHash<RenderDevice *, QHash<KDecoration3::DecorationShadow *, Data>> m_cache;
};

ShadowItem::ShadowItem(Shadow *shadow, Window *window, Item *parent)
    : Item(parent)
    , m_window(window)
    , m_shadow(shadow)
{
    connect(shadow, &Shadow::offsetChanged, this, &ShadowItem::updateGeometry);
    connect(shadow, &Shadow::rectChanged, this, &ShadowItem::updateGeometry);
    connect(shadow, &Shadow::textureChanged, this, &ShadowItem::handleTextureChanged);

    connect(window, &Window::maximizedChanged, this, &ShadowItem::updateVisibility);
    connect(window, &Window::fullScreenChanged, this, &ShadowItem::updateVisibility);

    updateGeometry();
    handleTextureChanged();
    updateVisibility();
}

ShadowItem::~ShadowItem()
{
    for (const auto &[device, ninePatch] : m_ninePatch) {
        DecorationShadowTextureCache::instance().unregister(device, this);
    }
}

Shadow *ShadowItem::shadow() const
{
    return m_shadow;
}

NinePatch *ShadowItem::ninePatch(RenderDevice *device) const
{
    const auto it = m_ninePatch.find(device);
    return it == m_ninePatch.end() ? nullptr : it->second.get();
}

void ShadowItem::updateGeometry()
{
    const RectF rect = m_shadow->rect() + m_shadow->offset();

    setPosition(rect.topLeft());
    setSize(rect.size());
    discardQuads();
}

void ShadowItem::handleTextureChanged()
{
    scheduleRepaint(rect());
    discardQuads();
    m_textureNotDirty.clear();
}

void ShadowItem::updateVisibility()
{
    setVisible(m_window->wantsShadowToBeRendered());
}

WindowQuadList ShadowItem::buildQuads(ItemRenderer *renderer) const
{
    // Do not draw shadows if window width or window height is less than 5 px. 5 is an arbitrary choice.
    if (m_window->width() < 5 || m_window->height() < 5) {
        return WindowQuadList();
    }

    std::array<QSizeF, Shadow::ShadowElementsCount> sizes;
    for (int i = 0; i < Shadow::ShadowElementsCount; ++i) {
        sizes[i] = m_shadow->elementSize(Shadow::ShadowElements(i));
    }

    WindowQuadList quads;
    quads.resize(8);
    quads.resize(Facet::facet_scene_shadow(rect(), sizes.data(), quads.data()));
    return quads;
}

void ShadowItem::preprocess(ItemRenderer *renderer)
{
    if (m_textureNotDirty.contains(renderer->renderDevice())) {
        return;
    }
    m_textureNotDirty.insert(renderer->renderDevice());

    auto &patch = m_ninePatch[renderer->renderDevice()];
    if (m_shadow->hasDecorationShadow()) {
        patch = DecorationShadowTextureCache::instance().ninePatch(this, renderer);
    } else {
        patch = renderer->createNinePatch(m_shadow->shadowElement(Shadow::ShadowElementTopLeft),
                                          m_shadow->shadowElement(Shadow::ShadowElementTop),
                                          m_shadow->shadowElement(Shadow::ShadowElementTopRight),
                                          m_shadow->shadowElement(Shadow::ShadowElementRight),
                                          m_shadow->shadowElement(Shadow::ShadowElementBottomRight),
                                          m_shadow->shadowElement(Shadow::ShadowElementBottom),
                                          m_shadow->shadowElement(Shadow::ShadowElementBottomLeft),
                                          m_shadow->shadowElement(Shadow::ShadowElementLeft));
    }
}

void ShadowItem::releaseResources(RenderDevice *device)
{
    DecorationShadowTextureCache::instance().unregister(device, this);
    m_ninePatch.erase(device);
    m_textureNotDirty.erase(device);
}

DecorationShadowTextureCache &DecorationShadowTextureCache::instance()
{
    static DecorationShadowTextureCache s_instance;
    return s_instance;
}

DecorationShadowTextureCache::~DecorationShadowTextureCache()
{
    Q_ASSERT(m_cache.isEmpty());
}

void DecorationShadowTextureCache::unregister(RenderDevice *device, ShadowItem *shadowItem)
{
    const auto cacheIt = m_cache.find(device);
    if (cacheIt == m_cache.end()) {
        return;
    }
    auto &cache = *cacheIt;

    auto it = cache.begin();
    while (it != cache.end()) {
        auto &d = it.value();
        // check whether the Vector of Shadows contains our shadow and remove all of them
        auto glIt = d.shadowItems.begin();
        while (glIt != d.shadowItems.end()) {
            if (*glIt == shadowItem) {
                glIt = d.shadowItems.erase(glIt);
            } else {
                glIt++;
            }
        }
        // if there are no shadows any more we can erase the cache entry
        if (d.shadowItems.isEmpty()) {
            it = cache.erase(it);
        } else {
            it++;
        }
    }
    if (cache.isEmpty()) {
        m_cache.erase(cacheIt);
    }
}

std::shared_ptr<NinePatch> DecorationShadowTextureCache::ninePatch(ShadowItem *shadowItem, ItemRenderer *renderer)
{
    Shadow *shadow = shadowItem->shadow();
    Q_ASSERT(shadow->hasDecorationShadow());
    unregister(renderer->renderDevice(), shadowItem);
    const auto decoShadow = shadow->decorationShadow().lock();
    Q_ASSERT(decoShadow);

    auto cacheIt = m_cache.find(renderer->renderDevice());
    if (cacheIt != m_cache.end()) {
        auto &cache = *cacheIt;
        auto it = cache.find(decoShadow.get());
        if (it != cache.end()) {
            Q_ASSERT(!it.value().shadowItems.contains(shadowItem));
            it.value().shadowItems << shadowItem;
            return it.value().ninePatch;
        }
    }

    Data d;
    d.shadowItems << shadowItem;
    d.ninePatch = renderer->createNinePatch(shadow->decorationShadowImage());
    if (!d.ninePatch) {
        return nullptr;
    }
    m_cache[renderer->renderDevice()].insert(decoShadow.get(), d);
    return d.ninePatch;
}

} // namespace KWin

#include "moc_shadowitem.cpp"
