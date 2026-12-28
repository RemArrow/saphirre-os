/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2022 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "drm_layer.h"
#include "core/graphicsbuffer.h"
#include "drm_buffer.h"
#include "drm_gpu.h"
#include "drm_output.h"
#include "drm_pipeline.h"
#include "facet/crtcs.h"

#include <QMatrix4x4>
#include <drm_fourcc.h>

namespace KWin
{

DrmOutputLayer::DrmOutputLayer(BackendOutput *output, OutputLayerType type)
    : OutputLayer(output, type)
{
}

DrmOutputLayer::DrmOutputLayer(BackendOutput *output, OutputLayerType type, int zpos, int minZpos, int maxZpos)
    : OutputLayer(output, type, zpos, minZpos, maxZpos)
{
}

DrmOutputLayer::~DrmOutputLayer() = default;

static_assert(int(OutputLayerType::Primary) == 0 && int(OutputLayerType::CursorOnly) == 1 && int(OutputLayerType::EfficientOverlay) == 2 && int(OutputLayerType::GenericLayer) == 3);

static int heightOf(DrmPlane *plane, uint64_t (DrmProperty::*which)() const)
{
    return plane->zpos.isValid() ? (plane->zpos.*which)() : Facet::facet_plane_usual_height(uint32_t(plane->type.enumValue()));
}

DrmPipelineLayer::DrmPipelineLayer(DrmPlane *plane)
    : DrmOutputLayer(nullptr, Facet::facet_plane_role(uint32_t(plane->type.enumValue()), plane->gpu()->drmDevice()->isVirtualMachine()), heightOf(plane, &DrmProperty::value), heightOf(plane, &DrmProperty::minValue), heightOf(plane, &DrmProperty::maxValue))
    , m_plane(plane)
{
}

DrmPipelineLayer::DrmPipelineLayer(DrmPlane::TypeIndex type)
    : DrmOutputLayer(nullptr, Facet::facet_plane_role(uint32_t(type), true))
{
}

DrmPlane *DrmPipelineLayer::plane() const
{
    return m_plane;
}

DrmPipeline *DrmPipelineLayer::pipeline() const
{
    return drmOutput()->pipeline();
}

DrmGpu *DrmPipelineLayer::gpu() const
{
    return pipeline()->gpu();
}

DrmOutput *DrmPipelineLayer::drmOutput() const
{
    return static_cast<DrmOutput *>(m_output.get());
}

static const FormatModifierMap s_legacyFormats = {{DRM_FORMAT_XRGB8888, {DRM_FORMAT_MOD_INVALID, DRM_FORMAT_MOD_LINEAR}}};
static const FormatModifierMap s_legacyCursorFormats = {{DRM_FORMAT_ARGB8888, {DRM_FORMAT_MOD_LINEAR}}};

bool DrmPipelineLayer::needsLowBandwidth() const
{
    return m_plane->gpu()->forceLowBandwidthMode() && m_type == OutputLayerType::Primary;
}

FormatModifierMap DrmPipelineLayer::supportedDrmFormats() const
{
    if (m_plane) {
        if (needsLowBandwidth()) {
            return m_plane->lowBandwidthFormats();
        } else {
            return m_plane->formats();
        }
    } else if (m_type == OutputLayerType::CursorOnly) {
        return s_legacyCursorFormats;
    } else {
        return s_legacyFormats;
    }
}

FormatModifierMap DrmPipelineLayer::supportedAsyncDrmFormats() const
{
    if (m_plane) {
        // tearing isn't worth a dark display
        return needsLowBandwidth() ? m_plane->lowBandwidthFormats() : m_plane->tearingFormats();
    } else {
        return {};
    }
}

const FormatModifierMap &DrmPipelineLayer::chooseDrawnFormats()
{
    // Modesets don't tear. Whether a picture does is only known after its test, so it's too late for the first one.
    m_drawnFormats = drmOutput()->shouldDisableNonPrimaryPlanes() && !gpu()->needsModeset() ? supportedAsyncDrmFormats() : FormatModifierMap();
    if (m_drawnFormats.isEmpty()) {
        m_drawnFormats = supportedDrmFormats();
    }
    return m_drawnFormats;
}

QList<QSize> DrmPipelineLayer::recommendedSizes() const
{
    if (m_plane) {
        return m_plane->recommendedSizes();
    } else if (m_type == OutputLayerType::CursorOnly && pipeline()) {
        return {gpu()->cursorSize()};
    } else {
        return {};
    }
}

}
