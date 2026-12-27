/*
    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later
*/
#include "core/renderviewport.h"
#include "core/pixelgrid.h"
#include "core/regionbridge.h"
#include "core/rendertarget.h"

#include "facet/areas.h"

namespace KWin
{

static Facet::View coordinates(const RenderViewport &viewport)
{
    return {viewport.renderRect(), viewport.scale(), viewport.renderOffset()};
}

static QMatrix4x4 createProjectionMatrix(const RenderTarget &renderTarget, const QRect &rect, const QPoint &renderOffset)
{
    QMatrix4x4 ret;

    ret.scale(1, -1); // flip the y axis back
    ret *= renderTarget.transform().toMatrix();
    const auto scale = Facet::facet_projection_scale(renderTarget.transformedSize(), renderOffset);
    ret.scale(scale.x(), scale.y());
    ret.scale(1, -1); // undo ortho() flipping the y axis

    ret.ortho(rect);
    return ret;
}

RenderViewport::RenderViewport(const RectF &renderRect, double scale, const RenderTarget &renderTarget, const QPoint &renderOffset)
    : m_transform(renderTarget.transform())
    , m_transformBounds(m_transform.map(renderTarget.size()))
    , m_renderRect(renderRect)
    , m_scaledRenderRect(Facet::facet_scaled_rect({renderRect, scale, renderOffset}))
    , m_renderOffset(renderOffset)
    , m_projectionMatrix(createProjectionMatrix(renderTarget, m_scaledRenderRect, renderOffset))
    , m_scale(scale)
{
}

QMatrix4x4 RenderViewport::projectionMatrix() const
{
    return m_projectionMatrix;
}

RectF RenderViewport::renderRect() const
{
    return m_renderRect;
}

Rect RenderViewport::scaledRenderRect() const
{
    return m_scaledRenderRect;
}

double RenderViewport::scale() const
{
    return m_scale;
}

OutputTransform RenderViewport::transform() const
{
    return m_transform;
}

QPoint RenderViewport::renderOffset() const
{
    return m_renderOffset;
}

Rect RenderViewport::deviceRect() const
{
    return Rect(m_renderOffset, deviceSize());
}

QSize RenderViewport::deviceSize() const
{
    return m_scaledRenderRect.size();
}

RectF RenderViewport::mapToDeviceCoordinates(const RectF &logicalGeometry) const
{
    return Facet::facet_view_map(coordinates(*this), logicalGeometry, Facet::Mapping::ToDevice);
}

Rect RenderViewport::mapToDeviceCoordinatesAligned(const RectF &logicalGeometry) const
{
    return Facet::facet_view_aligned(coordinates(*this), logicalGeometry, Facet::Mapping::ToDevice);
}

Rect RenderViewport::mapToDeviceCoordinatesAligned(const Rect &logicalGeometry) const
{
    return Facet::facet_view_aligned(coordinates(*this), logicalGeometry, Facet::Mapping::ToDevice, false, true);
}

Region RenderViewport::mapToDeviceCoordinatesAligned(const Region &logicalGeometry) const
{
    return RegionBridge::take<Region>(Facet::facet_region_aligned(coordinates(*this), RegionBridge::view(logicalGeometry), Facet::Mapping::ToDevice, false, true));
}

RectF RenderViewport::mapFromDeviceCoordinates(const RectF &deviceGeometry) const
{
    return Facet::facet_view_map(coordinates(*this), deviceGeometry, Facet::Mapping::FromDevice);
}

Rect RenderViewport::mapFromDeviceCoordinatesAligned(const Rect &deviceGeometry) const
{
    return Facet::facet_view_aligned(coordinates(*this), deviceGeometry, Facet::Mapping::FromDevice);
}

Rect RenderViewport::mapFromDeviceCoordinatesContained(const Rect &deviceGeometry) const
{
    return Facet::facet_view_aligned(coordinates(*this), deviceGeometry, Facet::Mapping::FromDevice, true);
}

Region RenderViewport::mapFromDeviceCoordinatesAligned(const Region &deviceGeometry) const
{
    return RegionBridge::take<Region>(Facet::facet_region_aligned(coordinates(*this), RegionBridge::view(deviceGeometry), Facet::Mapping::FromDevice));
}

Region RenderViewport::mapFromDeviceCoordinatesContained(const Region &deviceGeometry) const
{
    return RegionBridge::take<Region>(Facet::facet_region_aligned(coordinates(*this), RegionBridge::view(deviceGeometry), Facet::Mapping::FromDevice, true));
}

RectF RenderViewport::mapToRenderTarget(const RectF &logicalGeometry) const
{
    return Facet::facet_view_map(coordinates(*this), logicalGeometry, Facet::Mapping::ToTarget, false, m_transform.kind(), m_transformBounds);
}

Rect RenderViewport::mapToRenderTarget(const Rect &logicalGeometry) const
{
    return Facet::facet_view_map(coordinates(*this), logicalGeometry, Facet::Mapping::ToTarget, true, m_transform.kind(), m_transformBounds).rounded();
}

QPoint RenderViewport::mapToRenderTarget(const QPoint &logicalGeometry) const
{
    return Facet::facet_target_point(coordinates(*this), logicalGeometry, true, m_transform.kind(), m_transformBounds).toPoint();
}

QPointF RenderViewport::mapToRenderTarget(const QPointF &logicalGeometry) const
{
    return Facet::facet_target_point(coordinates(*this), logicalGeometry, false, m_transform.kind(), m_transformBounds);
}

Region RenderViewport::mapToRenderTarget(const Region &logicalGeometry) const
{
    return RegionBridge::take<Region>(Facet::facet_region_target(coordinates(*this), RegionBridge::view(logicalGeometry), Facet::Mapping::ToTarget, m_transform.kind(), m_transformBounds));
}

RectF RenderViewport::mapToRenderTargetTexture(const RectF &logicalGeometry) const
{
    return Facet::facet_view_map(coordinates(*this), logicalGeometry, Facet::Mapping::ToTexture, false);
}

Rect RenderViewport::mapToRenderTargetTexture(const Rect &logicalGeometry) const
{
    return Facet::facet_view_map(coordinates(*this), logicalGeometry, Facet::Mapping::ToTexture, true).rounded();
}

QPoint RenderViewport::mapToRenderTargetTexture(const QPoint &logicalGeometry) const
{
    return Facet::facet_target_point(coordinates(*this), logicalGeometry, true).toPoint();
}

QPointF RenderViewport::mapToRenderTargetTexture(const QPointF &logicalGeometry) const
{
    return Facet::facet_target_point(coordinates(*this), logicalGeometry, false);
}

Region RenderViewport::mapToRenderTargetTexture(const Region &logicalGeometry) const
{
    return RegionBridge::take<Region>(Facet::facet_region_target(coordinates(*this), RegionBridge::view(logicalGeometry), Facet::Mapping::ToTexture));
}

}
