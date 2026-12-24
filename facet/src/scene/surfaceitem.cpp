/*
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "scene/surfaceitem.h"
#include "core/pixelgrid.h"
#include "scene/itemrenderer.h"
#include "scene/scene.h"
#include "scene/texture.h"

using namespace std::chrono_literals;

#include "facet/surface.h"

namespace KWin
{

SurfaceItem::SurfaceItem(Item *parent)
    : Item(parent)
{
}

SurfaceItem::~SurfaceItem()
{
}

QSizeF SurfaceItem::destinationSize() const
{
    return m_destinationSize;
}

void SurfaceItem::setDestinationSize(const QSizeF &size)
{
    if (m_destinationSize != size) {
        m_destinationSize = size;
        setSize(size);
        discardQuads();
    }
}

GraphicsBuffer *SurfaceItem::buffer() const
{
    return m_bufferRef.get();
}

const FileDescriptor &SurfaceItem::syncFd() const
{
    return m_bufferSync;
}

void SurfaceItem::setBuffer(GraphicsBuffer *buffer, FileDescriptor &&syncFd)
{
    if (buffer) {
        m_bufferRef = buffer;
        m_bufferSync = std::move(syncFd);
        m_hasAlphaChannel = buffer->hasAlphaChannel();
        setBufferSize(buffer->size());
    } else {
        m_bufferRef = nullptr;
        m_hasAlphaChannel = false;
        setBufferSize(QSize(0, 0));
    }
}

void SurfaceItem::setBufferReleasePoint(const std::shared_ptr<SyncReleasePoint> &releasePoint)
{
    m_bufferReleasePoint = releasePoint;
}

RectF SurfaceItem::bufferSourceBox() const
{
    return m_bufferSourceBox;
}

void SurfaceItem::setBufferSourceBox(const RectF &box)
{
    if (m_bufferSourceBox != box) {
        m_bufferSourceBox = box;
        discardQuads();
    }
}

OutputTransform SurfaceItem::bufferTransform() const
{
    return m_surfaceToBufferTransform;
}

void SurfaceItem::setBufferTransform(OutputTransform transform)
{
    if (m_surfaceToBufferTransform != transform) {
        m_surfaceToBufferTransform = transform;
        m_bufferToSurfaceTransform = transform.inverted();
        discardQuads();
    }
}

QSize SurfaceItem::bufferSize() const
{
    return m_bufferSize;
}

void SurfaceItem::setBufferSize(const QSize &size)
{
    if (m_bufferSize != size) {
        m_bufferSize = size;
        discardQuads();
    }
}

static Facet::Surface mapping(const SurfaceItem *surface)
{
    return {surface->bufferSourceBox(), surface->bufferSize(), surface->destinationSize(), surface->bufferTransform().kind()};
}

RegionF SurfaceItem::mapFromBuffer(const Region &region) const
{
    const auto surface = mapping(this);
    RegionF result;
    for (const Rect &rect : region.rects()) {
        result += Facet::facet_surface_damage(surface, rect);
    }
    return result;
}

void SurfaceItem::addDamage(const Region &region)
{
    const auto now = std::chrono::steady_clock::now();
    if (m_lastDamage) {
        int64_t total = m_accumulatedTimeDiffs.value_or(0ns).count();
        const auto diff = now - *m_lastDamage;
        const auto oldest = m_lastDamageTimeDiffs.empty() ? 0ns : m_lastDamageTimeDiffs.front();
        if (Facet::facet_surface_sample(total, diff.count(), oldest.count(), m_lastDamageTimeDiffs.size())) {
            m_lastDamageTimeDiffs.pop_front();
        }
        m_lastDamageTimeDiffs.push_back(diff);
        m_accumulatedTimeDiffs = std::chrono::nanoseconds(total);
    }
    m_lastDamage = now;
    for (auto &[device, damage] : m_damage) {
        damage += region;
    }

    const auto surface = mapping(this);
    const RegionF damage = mapFromBuffer(region);
    const auto views = scene()->views();
    for (RenderView *view : views) {
        QPoint pad;
        Facet::facet_surface_padding(surface, view->scale(), pad);
        scheduleRepaint(view, pad.isNull() ? damage : damage.grownBy(QMarginsF(pad.x(), pad.y(), pad.x(), pad.y())));
    }

    Q_EMIT damaged();
}

void SurfaceItem::resetDamage(RenderDevice *device)
{
    m_damage[device] = Region{};
}

Region SurfaceItem::damage(RenderDevice *device) const
{
    const auto it = m_damage.find(device);
    return it == m_damage.end() ? Rect{QPoint(), m_bufferSize} : it->second;
}

Texture *SurfaceItem::texture(RenderDevice *device) const
{
    const auto it = m_textures.find(device);
    return it == m_textures.end() ? nullptr : it->second.get();
}

void SurfaceItem::preprocess(ItemRenderer *renderer)
{
    auto &texture = m_textures[renderer->renderDevice()];
    if (!buffer()) {
        texture.reset();
        return;
    }

    if (!texture || texture->size() != m_bufferSize) {
        texture = renderer->createTexture(buffer(), m_bufferSync, m_bufferReleasePoint, colorDescription());
        if (texture) {
            resetDamage(renderer->renderDevice());
        }
        return;
    }

    const Region region = damage(renderer->renderDevice());
    if (!region.isEmpty()) {
        texture->attach(buffer(), m_bufferSync, region, m_bufferReleasePoint, colorDescription());
        resetDamage(renderer->renderDevice());
    }
}

WindowQuadList SurfaceItem::buildQuads(ItemRenderer *renderer) const
{
    const RegionF region = shape();
    WindowQuadList quads;
    quads.reserve(region.rects().size());

    const auto surface = mapping(this);
    for (const RectF &rect : region.rects()) {
        Facet::facet_surface_quad(surface, rect, quads.emplaceBack());
    }
    return quads;
}

void SurfaceItem::releaseResources(RenderDevice *device)
{
    m_textures.erase(device);
    m_damage.erase(device);
}

ContentType SurfaceItem::contentType() const
{
    return ContentType::None;
}

void SurfaceItem::setScanoutHint(DrmDevice *device, const FormatModifierMap &drmFormats)
{
}

void SurfaceItem::freeze()
{
}

std::optional<std::chrono::nanoseconds> SurfaceItem::recursiveFrameTimeEstimation() const
{
    std::optional<std::chrono::nanoseconds> ret = frameTimeEstimation();
    const auto children = childItems();
    for (Item *child : children) {
        const auto other = static_cast<SurfaceItem *>(child)->recursiveFrameTimeEstimation();
        if (!other.has_value()) {
            continue;
        }
        if (ret.has_value()) {
            ret = std::min(*ret, *other);
        } else {
            ret = other;
        }
    }
    return ret;
}

std::optional<std::chrono::nanoseconds> SurfaceItem::frameTimeEstimation() const
{
    if (!m_lastDamage) {
        return std::nullopt;
    }
    const auto idle = std::chrono::steady_clock::now() - *m_lastDamage;
    const auto estimate = Facet::facet_surface_estimate(m_accumulatedTimeDiffs.value_or(0ns).count(), m_lastDamageTimeDiffs.size(), idle.count());
    return estimate < 0 ? std::nullopt : std::optional(std::chrono::nanoseconds(estimate));
}

bool SurfaceItem::hasAlphaChannel() const
{
    return m_hasAlphaChannel;
}

} // namespace KWin

#include "moc_surfaceitem.cpp"
