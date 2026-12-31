/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2021 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "drm_pipeline.h"

#include <errno.h>

#include "core/drm_formats.h"
#include "core/iccprofile.h"
#include "core/session.h"
#include "drm_backend.h"
#include "drm_buffer.h"
#include "drm_commit.h"
#include "drm_commit_thread.h"
#include "drm_connector.h"
#include "drm_crtc.h"
#include "drm_egl_backend.h"
#include "drm_gpu.h"
#include "drm_layer.h"
#include "drm_logging.h"
#include "drm_output.h"
#include "drm_plane.h"
#include "utils/envvar.h"
#include "utils/kernel.h"

#include <drm_fourcc.h>
#include <gbm.h>

using namespace std::literals;

namespace KWin
{

DrmPipeline::DrmPipeline(DrmConnector *conn)
    : m_connector(conn)
    , m_commitThread(std::make_unique<DrmCommitThread>(conn->gpu(), conn->connectorName()))
{
}

DrmPipeline::~DrmPipeline()
{
    // the commit thread may still access the pipeline until it's stopped
    // so it must be deleted before everything else
    m_commitThread.reset();
}

std::expected<void, OutputError> DrmPipeline::testPresent(const std::shared_ptr<OutputFrame> &frame)
{
    if (!gpu()->atomicModeSetting()) {
        // we can do nothing but hope for the best
        // the compositor will have to do a fallback for when the real present fails
        return {};
    }
    // test the full state with all planes, to take pending commits into account
    return DrmPipeline::commitPipelinesAtomic({this}, gpu(), CommitMode::Test, frame, {});
}

std::expected<void, OutputError> DrmPipeline::present(const QList<OutputLayer *> &layersToUpdate, const std::shared_ptr<OutputFrame> &frame)
{
    Q_ASSERT(m_pending.crtc);
    if (gpu()->atomicModeSetting()) {
        // NOTE that this assumes testPresentation has been called before and succeeded
        // only give the actual state update to the commit thread, so that it can potentially reorder the commits
        auto partialUpdate = std::make_unique<DrmAtomicCommit>(gpu(), QList{this});
        partialUpdate->requestPageflipEvent(m_pending.crtc->id());
        auto ret = prepareAtomicPresentation(partialUpdate.get(), frame);
        if (!ret) {
            return ret;
        }
        for (const auto layer : layersToUpdate) {
            const auto pipelineLayer = static_cast<DrmPipelineLayer *>(layer);
            ret = prepareAtomicPlane(partialUpdate.get(), pipelineLayer->plane(), pipelineLayer, frame);
            if (!ret) {
                return ret;
            }
        }
        if (layersToUpdate.isEmpty()) {
            // work around amdgpu not giving us a valid pageflip timestamp
            // if the commit doesn't contain a drm plane
            ret = prepareAtomicPlane(partialUpdate.get(), m_pending.layers.front()->plane(), m_pending.layers.front(), frame);
            if (!ret) {
                return ret;
            }
        }
        if (m_pending.needsModesetProperties) {
            ret = prepareAtomicModeset(partialUpdate.get());
            if (!ret) {
                return ret;
            }
        }
        m_next.needsModesetProperties = m_pending.needsModesetProperties = false;
        m_commitThread->addCommit(std::move(partialUpdate));
        return {};
    } else {
        return presentLegacy(layersToUpdate, frame);
    }
}

void DrmPipeline::maybeModeset(const std::shared_ptr<OutputFrame> &frame)
{
    m_modesetPresentPending = true;
    gpu()->maybeModeset(this, frame);
}

std::expected<void, OutputError> DrmPipeline::commitPipelines(const QList<DrmPipeline *> &pipelines, DrmGpu *gpu, CommitMode mode, const QList<DrmObject *> &unusedObjects)
{
    if (gpu->atomicModeSetting()) {
        return commitPipelinesAtomic(pipelines, gpu, mode, nullptr, unusedObjects);
    } else {
        return commitPipelinesLegacy(pipelines, gpu, mode, unusedObjects);
    }
}

std::expected<void, OutputError> DrmPipeline::commitPipelinesAtomic(const QList<DrmPipeline *> &pipelines, DrmGpu *gpu, CommitMode mode, const std::shared_ptr<OutputFrame> &frame, const QList<DrmObject *> &unusedObjects)
{
    const auto commit = std::make_unique<DrmAtomicCommit>(gpu, pipelines);
    if (mode == CommitMode::Test) {
        // if there's a modeset pending, the tests on top of that state
        // also have to allow modesets or they'll always fail
        const bool wantsModeset = std::ranges::any_of(pipelines, [](DrmPipeline *pipeline) {
            return pipeline->needsModeset();
        });
        if (wantsModeset) {
            mode = CommitMode::TestAllowModeset;
        }
    }
    for (DrmPipeline *pipeline : pipelines) {
        auto ret = pipeline->prepareAtomicCommit(commit.get(), mode, frame);
        if (!ret) {
            return ret;
        }
    }
    for (DrmObject *unused : unusedObjects) {
        unused->disable(commit.get());
    }
    switch (mode) {
    case CommitMode::TestAllowModeset: {
        const auto ret = commit->testAllowModeset();
        if (!ret) {
            return ret;
        }
        const bool withoutModeset = std::ranges::all_of(pipelines, [&frame](DrmPipeline *pipeline) {
            // always require a modeset for turning off displays, it makes other logic easier to follow
            const bool oldActive = pipeline->m_next.enabled && pipeline->m_next.active;
            if (oldActive && !pipeline->activePending()) {
                return false;
            }
            auto commit = std::make_unique<DrmAtomicCommit>(pipeline->gpu(), QList{pipeline});
            return pipeline->prepareAtomicCommit(commit.get(), CommitMode::TestAllowModeset, frame) && commit->test();
        });
        for (DrmPipeline *pipeline : pipelines) {
            pipeline->m_pending.needsModeset = !withoutModeset;
            pipeline->m_pending.needsModesetProperties = true;
        }
        return {};
    }
    case CommitMode::CommitModeset: {
        // The kernel fails commits with DRM_MODE_PAGE_FLIP_EVENT when a crtc is disabled in the commit
        // and already was disabled before, to work around some quirks in old userspace.
        // Instead of using DRM_MODE_PAGE_FLIP_EVENT | DRM_MODE_ATOMIC_NONBLOCK, do the modeset in a blocking
        // fashion without page flip events and trigger the pageflip notification directly
        const auto ret = commit->commitModeset();
        if (!ret) {
            return ret;
        }
        for (const auto pipeline : pipelines) {
            if (pipeline->m_pending.needsModeset) {
                // what didn't work before may work now
                pipeline->m_failedCommits = 0;
                pipeline->m_refused.clear();
            }
            pipeline->m_next.needsModeset = pipeline->m_pending.needsModeset = false;
            pipeline->m_shownCrtc = pipeline->activePending() ? pipeline->m_pending.crtc : nullptr;
        }
        commit->pageFlipped(std::chrono::steady_clock::now().time_since_epoch());
        return {};
    }
    case CommitMode::Test: {
        return commit->test();
    }
    default:
        Q_UNREACHABLE();
    }
}

std::expected<void, OutputError> DrmPipeline::prepareAtomicCommit(DrmAtomicCommit *commit, CommitMode mode, const std::shared_ptr<OutputFrame> &frame)
{
    if (activePending()) {
        auto ret = prepareAtomicPresentation(commit, frame);
        if (!ret) {
            return ret;
        }
        for (const auto &layer : m_pending.layers) {
            ret = prepareAtomicPlane(commit, layer->plane(), layer, frame);
            if (!ret) {
                return ret;
            }
        }
        if (mode == CommitMode::TestAllowModeset || mode == CommitMode::CommitModeset || m_pending.needsModesetProperties) {
            ret = prepareAtomicModeset(commit);
            if (!ret) {
                return ret;
            }
        }
    } else {
        prepareAtomicDisable(commit);
    }
    return {};
}

std::expected<void, OutputError> DrmPipeline::prepareAtomicPresentation(DrmAtomicCommit *commit, const std::shared_ptr<OutputFrame> &frame)
{
    commit->setPresentationMode(m_pending.presentationMode);
    if (m_connector->contentType.isValid()) {
        commit->addEnum(m_connector->contentType, m_pending.contentType);
    }

    if (m_pending.crtc->vrrEnabled.isValid()) {
        commit->setVrr(m_pending.crtc, m_pending.presentationMode == PresentationMode::AdaptiveSync || m_pending.presentationMode == PresentationMode::AdaptiveAsync);
    }

    const ColorPipeline &colorPipeline = m_pending.crtcColorPipeline;
    if (!m_pending.crtc->postBlendingPipeline) {
        if (!colorPipeline.isIdentity()) {
            return std::unexpected(OutputError{
                .code = OutputErrorCode::ColorPipeline,
                .message = QStringLiteral("The driver doesn't support any post-blending color pipeline"),
            });
        }
    } else {
        if (!m_pending.crtc->postBlendingPipeline->matchPipeline(commit, colorPipeline)) {
            return std::unexpected(OutputError{
                .code = OutputErrorCode::ColorPipeline,
                .message = QStringLiteral("Post-blending color pipeline doesn't match"),
            });
        }
    }

    return {};
}

template<size_t N>
static std::array<Facet::Offer, N> offers(const DrmProperty *const (&properties)[N])
{
    std::array<Facet::Offer, N> all;
    std::ranges::transform(properties, all.begin(), &DrmProperty::offer);
    return all;
}

static std::expected<void, OutputError> answer(Facet::Refusal refusal)
{
    switch (refusal) {
    case Facet::Refusal::None:
        return {};
    case Facet::Refusal::Hdr:
        return std::unexpected(OutputError{OutputErrorCode::InvalidApiUsage, QStringLiteral("Can't enable HDR without driver support")});
    case Facet::Refusal::WideColor:
        return std::unexpected(OutputError{OutputErrorCode::InvalidApiUsage, QStringLiteral("Can't enable WCG without driver support")});
    case Facet::Refusal::Rotation:
        return std::unexpected(OutputError{OutputErrorCode::OtherHardwareLimitation, QStringLiteral("Plane doesn't support requested rotation")});
    case Facet::Refusal::LimitedRgb:
        return std::unexpected(OutputError{OutputErrorCode::ColorPipeline, QStringLiteral("Can't represent limited RGB encoding without a color pipeline")});
    case Facet::Refusal::Yuv:
        return std::unexpected(OutputError{OutputErrorCode::ColorPipeline, QStringLiteral("Plane doesn't support configuring YCbCr encoding")});
    }
    Q_UNREACHABLE();
}

std::expected<void, OutputError> DrmPipeline::prepareAtomicPlane(DrmAtomicCommit *commit, DrmPlane *plane, DrmPipelineLayer *layer, const std::shared_ptr<OutputFrame> &frame)
{
    if (!layer->isEnabled()) {
        plane->disable(commit);
        return {};
    }
    const auto fb = layer->currentBuffer();
    if (!fb) {
        return std::unexpected(OutputError{
            .code = OutputErrorCode::InvalidApiUsage,
            .message = QStringLiteral("Can't present without a buffer"),
        });
    }
    // in the order of Facet::OfPlane
    const DrmProperty *const properties[]{&plane->rotation, &plane->crtcId, &plane->vmHotspotX, &plane->vmHotspotY, &plane->alpha, &plane->pixelBlendMode,
                                          &plane->zpos, &plane->fbDamage, &plane->colorPipeline, &plane->colorEncoding, &plane->colorRange};
    const Facet::DriverPlan plan = Facet::facet_picture_plan(offers(properties).data(), Facet::Picture{
        .crtc = m_pending.crtc->id(),
        .transform = uint32_t(layer->offloadTransform().kind()),
        .hotspotX = layer->hotspot().x(),
        .hotspotY = layer->hotspot().y(),
        .height = layer->zpos(),
        .plain = layer->colorPipeline().isIdentity(),
        .fullRange = layer->colorDescription()->range() == EncodingRange::Full,
        .nvidia = gpu()->drmDevice()->isNvidia(),
        .yuv = uint32_t(layer->colorDescription()->yuvCoefficients()),
    });
    for (const auto &[property, named, value] : plan.steps()) {
        switch (property) {
        case Facet::OfPlane::Buffer:
            commit->addBuffer(plane, fb, frame);
            plane->set(commit, layer->sourceRect().toRect(), layer->targetRect());
            break;
        case Facet::OfPlane::MatchColors: {
            const auto colorPipelines = plane->colorPipelines();
            const auto it = std::ranges::find_if(colorPipelines, [&](DrmColorOp *pipeline) {
                return pipeline->colorOp()->matchPipeline(commit, layer->colorPipeline());
            });
            if (it == colorPipelines.end()) {
                // TODO re-allow merging with post-blending pipeline
                return std::unexpected(OutputError{
                    .code = OutputErrorCode::ColorPipeline,
                    .message = QStringLiteral("Failed to match per-plane color pipeline"),
                });
            }
            commit->addProperty(plane->colorPipeline, (*it)->id());
            break;
        }
        default:
            commit->addProperty(*properties[property], named ? properties[property]->valueFor(value) : value);
        }
    }
    return answer(plan.refusal);
}

void DrmPipeline::prepareAtomicDisable(DrmAtomicCommit *commit)
{
    m_connector->disable(commit);
    if (m_pending.crtc) {
        m_pending.crtc->disable(commit);
        for (const auto layer : m_pending.layers) {
            if (DrmPlane *plane = layer->plane()) {
                plane->disable(commit);
            }
        }
    }
}

// as DrmConnector::ScalingMode, or -1
static const int s_forceScalingMode = QStringList{"NONE", "FULL", "CENTER", "FULL_ASPECT"}.indexOf(qEnvironmentVariable("KWIN_DRM_FORCE_SCALING_MODE"));

std::expected<void, OutputError> DrmPipeline::prepareAtomicModeset(DrmAtomicCommit *commit)
{
    DrmConnector *const connector = m_connector;
    DrmCrtc *const crtc = m_pending.crtc;
    // in the order of Facet::OfScreen
    const DrmProperty *const properties[]{&connector->crtcId, &connector->broadcastRGB, &connector->linkStatus, &connector->overscan, &connector->underscan,
                                          &connector->underscanVBorder, &connector->underscanHBorder, &connector->maxBpc, &connector->hdrMetadata, &connector->abmLevel,
                                          &connector->colorspace, &connector->scalingMode, &crtc->sharpnessStrength, &crtc->active, &crtc->modeId};
    const auto flags = m_pending.mode->flags();
    Facet::Wishes wishes{
        .crtc = crtc->id(),
        .rgbRange = uint32_t(m_pending.rgbRange),
        .overscan = m_pending.overscan,
        .maxBits = m_pending.maxBpc,
        .width = m_pending.mode->size().width(),
        .height = m_pending.mode->size().height(),
        .hdr = m_pending.hdr,
        .wideColor = m_pending.wcg,
        .accurate = m_output->colorPowerTradeoff() == BackendOutput::ColorPowerTradeoff::PreferAccuracy,
        .internal = connector->isInternal(),
        .madeUp = (flags & OutputModeline::Flag::Generated) && !(flags & OutputModeline::Flag::Custom),
        .backlightSaving = m_output->abmLevel(),
        .forcedScaling = s_forceScalingMode,
        .sharpness = m_output->nextState().sharpnessSetting,
    };
    const Facet::DriverPlan plan = Facet::facet_modeset_plan(offers(properties).data(), wishes);
    m_pending.overscan = wishes.overscan;
    for (const auto &[property, named, value] : plan.steps()) {
        switch (property) {
        case Facet::OfScreen::HdrMetadata: {
            const auto metadata = createHdrMetadata();
            if (!metadata && m_pending.hdr && connector->edid()->supportsPQ()) {
                // without it, the display would show the HDR picture as a normal one
                return DrmCommit::errnoToError();
            }
            commit->addBlob(connector->hdrMetadata, metadata);
            break;
        }
        case Facet::OfScreen::Mode:
            commit->addBlob(crtc->modeId, m_pending.mode->blob());
            break;
        case Facet::OfScreen::PlainColors:
            for (DrmAbstractColorOp *op = crtc->legacyPreBlendPipeline; op; op = op->next()) {
                op->bypass(commit);
            }
            break;
        default:
            commit->addProperty(*properties[property], named ? properties[property]->valueFor(value) : value);
        }
    }
    return answer(plan.refusal);
}

std::expected<void, OutputError> DrmPipeline::presentAsync(OutputLayer *layer, std::optional<std::chrono::nanoseconds> allowedVrrDelay)
{
    if (needsModeset() || !m_pending.crtc || !m_pending.active) {
        return std::unexpected(OutputError{
            .code = OutputErrorCode::NeedsModeset,
            .message = QStringLiteral("needs modeset"),
        });
    }
    // We need to make sure that on vmwgfx software cursor is selected
    // until Broadcom fixes hw cursor issues with vmwgfx. Otherwise
    // the cursor is missing.
    if (gpu()->drmDevice()->isVmwgfx()) {
        return std::unexpected(OutputError{
            .code = OutputErrorCode::OtherHardwareLimitation,
            .message = QStringLiteral("vmgfx cursor plane is invisible"),
        });
    }
    const auto drmLayer = static_cast<DrmPipelineLayer *>(layer);
    if (drmLayer->plane()) {
        // test the full state, to take pending commits into account
        auto err = DrmPipeline::commitPipelinesAtomic({this}, gpu(), CommitMode::Test, nullptr, {});
        if (!err.has_value()) {
            return err;
        }
        // only give the actual state update to the commit thread, so that it can potentially reorder the commits
        auto partialUpdate = std::make_unique<DrmAtomicCommit>(gpu(), QList{this});
        partialUpdate->requestPageflipEvent(m_pending.crtc->id());
        err = prepareAtomicPlane(partialUpdate.get(), drmLayer->plane(), drmLayer, nullptr);
        if (!err.has_value()) {
            return err;
        }
        partialUpdate->setAllowedVrrDelay(allowedVrrDelay);
        m_commitThread->addCommit(std::move(partialUpdate));
        return {};
    } else {
        return setCursorLegacy(drmLayer);
    }
}

void DrmPipeline::applyPendingChanges()
{
    m_next = m_pending;
    const auto safetyMargin = m_commitThread->setModeInfo(m_pending.mode->refreshRate(), m_pending.mode->vblankTime());
    m_output->renderLoop()->setPresentationSafetyMargin(safetyMargin);
    m_output->renderLoop()->setRefreshRate(m_pending.mode->refreshRate());
}

DrmConnector *DrmPipeline::connector() const
{
    return m_connector;
}

DrmGpu *DrmPipeline::gpu() const
{
    return m_connector->gpu();
}

void DrmPipeline::pageFlipped(std::chrono::nanoseconds timestamp)
{
    RenderLoopPrivate::get(m_output->renderLoop())->notifyVblank(timestamp);
    const auto safetyMargin = m_commitThread->pageFlipped(timestamp);
    // the commit thread adjusts the safety margin on every commit
    m_output->renderLoop()->setPresentationSafetyMargin(safetyMargin);
    m_output->maybeUpdateDpmsState();
    if (gpu()->needsModeset()) {
        gpu()->maybeModeset(nullptr, nullptr);
    }
}

void DrmPipeline::commitWorked(const std::unordered_set<DrmPlane *> &planes)
{
    // The pointer still moving says nothing about the picture below it. But with a new picture, nobody waits for planes that
    // aren't in use anymore.
    const bool isPicture = !m_pending.layers.isEmpty() && planes.contains(m_pending.layers.front()->plane());
    std::erase_if(m_refused, [&](DrmPlane *plane) {
        return planes.contains(plane) || (isPicture && std::ranges::none_of(m_pending.layers, [plane](const DrmPipelineLayer *layer) {
            return layer->plane() == plane && layer->isEnabled();
        }));
    });
    if (m_refused.empty()) {
        m_failedCommits = 0;
    }
}

void DrmPipeline::commitFailed(const std::unordered_set<DrmPlane *> &planes)
{
    // The test of it had worked, so nobody else knows. What was in the commit is lost, and without another one, the old
    // picture stays until something changes. The driver may have changed its mind because it needs a modeset, and it only
    // does one if it's allowed to. If it keeps refusing, it isn't asked forever.
    m_refused.insert(planes.begin(), planes.end());
    if (++m_failedCommits <= 3) {
        gpu()->startOver();
        return;
    }
    if (m_failedCommits == 4) {
        m_output->repairPresentation();
    }
    if (gpu()->needsModeset()) {
        // the others may have waited only for this commit
        gpu()->maybeModeset(nullptr, nullptr);
    }
}

// Also has all of them painted again.
void DrmPipeline::claimLayers()
{
    for (const auto layer : std::as_const(m_pending.layers)) {
        layer->setOutput(m_output);
    }
}

void DrmPipeline::setOutput(DrmOutput *output)
{
    m_output = output;
    claimLayers();
}

DrmOutput *DrmPipeline::output() const
{
    return m_output;
}

bool DrmPipeline::needsModeset() const
{
    return m_pending.needsModeset;
}

bool DrmPipeline::isActiveOn(const DrmCrtc *crtc) const
{
    // until a modeset has worked, the screen is still where it was before
    return m_shownCrtc == crtc || (m_next.crtc == crtc && m_next.enabled && m_next.active);
}

bool DrmPipeline::activePending() const
{
    return m_pending.crtc && m_pending.mode && m_pending.active;
}

void DrmPipeline::revertPendingChanges()
{
    m_pending = m_next;
    // the outputs share the layers, and a test may have given them to another one
    claimLayers();
}

DrmCommitThread *DrmPipeline::commitThread() const
{
    return m_commitThread.get();
}

bool DrmPipeline::modesetPresentPending() const
{
    return m_modesetPresentPending;
}

void DrmPipeline::resetModesetPresentPending()
{
    m_modesetPresentPending = false;
}

DrmCrtc *DrmPipeline::crtc() const
{
    return m_pending.crtc;
}

std::shared_ptr<DrmConnectorMode> DrmPipeline::mode() const
{
    return m_pending.mode;
}

bool DrmPipeline::active() const
{
    return m_pending.active;
}

bool DrmPipeline::enabled() const
{
    return m_pending.enabled;
}

QList<DrmPipelineLayer *> DrmPipeline::layers() const
{
    return m_pending.layers;
}

PresentationMode DrmPipeline::presentationMode() const
{
    return m_pending.presentationMode;
}

uint32_t DrmPipeline::overscan() const
{
    return m_pending.overscan;
}

BackendOutput::RgbRange DrmPipeline::rgbRange() const
{
    return m_pending.rgbRange;
}

DrmConnector::DrmContentType DrmPipeline::contentType() const
{
    return m_pending.contentType;
}

const std::shared_ptr<IccProfile> &DrmPipeline::iccProfile() const
{
    return m_pending.iccProfile;
}

void DrmPipeline::setCrtc(DrmCrtc *crtc)
{
    m_pending.crtc = crtc;
}

void DrmPipeline::setMode(const std::shared_ptr<DrmConnectorMode> &mode)
{
    m_pending.mode = mode;
}

void DrmPipeline::setActive(bool active)
{
    m_pending.active = active;
}

void DrmPipeline::setEnable(bool enable)
{
    m_pending.enabled = enable;
}

void DrmPipeline::setLayers(const QList<DrmPipelineLayer *> &layers)
{
    m_pending.layers = layers;
    claimLayers();
}

void DrmPipeline::setPresentationMode(PresentationMode mode)
{
    m_pending.presentationMode = mode;
}

void DrmPipeline::setOverscan(uint32_t overscan)
{
    m_pending.overscan = overscan;
}

void DrmPipeline::setRgbRange(BackendOutput::RgbRange range)
{
    m_pending.rgbRange = range;
}

void DrmPipeline::setCrtcColorPipeline(const ColorPipeline &pipeline)
{
    m_pending.crtcColorPipeline = pipeline;
}

const ColorPipeline &DrmPipeline::crtcColorPipeline() const
{
    return m_pending.crtcColorPipeline;
}

void DrmPipeline::setHighDynamicRange(bool hdr)
{
    m_pending.hdr = hdr;
}

void DrmPipeline::setWideColorGamut(bool wcg)
{
    m_pending.wcg = wcg;
}

void DrmPipeline::setMaxBpc(uint32_t max)
{
    m_pending.maxBpc = max;
}

void DrmPipeline::setContentType(DrmConnector::DrmContentType type)
{
    m_pending.contentType = type;
}

void DrmPipeline::setIccProfile(const std::shared_ptr<IccProfile> &profile)
{
    m_pending.iccProfile = profile;
}

std::shared_ptr<DrmBlob> DrmPipeline::createHdrMetadata() const
{
    const Edid *edid = m_connector->edid();
    // without HDR, don't send any metadata, to ensure that experience stays the same
    if (!m_pending.hdr || !edid->supportsPQ()) {
        return nullptr;
    }
    const hdr_output_metadata data{
        .metadata_type = 0,
        .hdmi_metadata_type1 = Facet::facet_modeset_metadata(edid->nativeColorimetry().value_or(Colorimetry::BT709), edid->desiredMaxFrameAverageLuminance().value_or(0), edid->desiredMinLuminance()),
    };
    return DrmBlob::create(gpu(), &data, sizeof(data));
}

}
