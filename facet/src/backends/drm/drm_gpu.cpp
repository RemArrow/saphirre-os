/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2020 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "drm_gpu.h"

#include "config-kwin.h"

#include "core/gbmgraphicsbufferallocator.h"
#include "core/gpumanager.h"
#include "core/session.h"
#include "drm_backend.h"
#include "drm_buffer.h"
#include "drm_commit.h"
#include "drm_commit_thread.h"
#include "drm_connector.h"
#include "drm_crtc.h"
#include "drm_egl_backend.h"
#include "drm_layer.h"
#include "drm_logging.h"
#include "drm_output.h"
#include "drm_pipeline.h"
#include "drm_plane.h"
#include "drm_virtual_output.h"
#include "facet/crtcs.h"
#include "utils/envvar.h"

#include <QFile>
#include <algorithm>
#include <cstdint>
#include <drm_fourcc.h>
#include <errno.h>
#include <fcntl.h>
#include <gbm.h>
#include <libdrm/drm_mode.h>
#include <poll.h>
#include <ranges>
#include <unistd.h>
#include <xf86drm.h>
#include <xf86drmMode.h>

#ifndef DRM_CLIENT_CAP_CURSOR_PLANE_HOTSPOT
#define DRM_CLIENT_CAP_CURSOR_PLANE_HOTSPOT 6
#endif
#ifndef DRM_CAP_ATOMIC_ASYNC_PAGE_FLIP
#define DRM_CAP_ATOMIC_ASYNC_PAGE_FLIP 0x15
#endif
#ifndef DRM_CLIENT_CAP_PLANE_COLOR_PIPELINE
#define DRM_CLIENT_CAP_PLANE_COLOR_PIPELINE 7
#endif

using namespace std::chrono_literals;

namespace KWin
{

static const std::optional<bool> s_modifiersEnv = environmentVariableBoolValue("KWIN_DRM_USE_MODIFIERS");
static const std::optional<bool> s_colorPipelineEnv = environmentVariableBoolValue("KWIN_DRM_USE_COLOR_PIPELINE");

DrmGpu::DrmGpu(DrmBackend *backend, int fd, std::unique_ptr<DrmDevice> &&device)
    : m_fd(fd)
    , m_drmDevice(std::move(device))
    , m_atomicModeSetting(false)
    , m_platform(backend)
{
    uint64_t capability = 0;

    if (drmGetCap(fd, DRM_CAP_CURSOR_WIDTH, &capability) == 0) {
        m_cursorSize.setWidth(capability);
    } else {
        m_cursorSize.setWidth(64);
    }

    if (drmGetCap(fd, DRM_CAP_CURSOR_HEIGHT, &capability) == 0) {
        m_cursorSize.setHeight(capability);
    } else {
        m_cursorSize.setHeight(64);
    }

    int ret = drmGetCap(fd, DRM_CAP_TIMESTAMP_MONOTONIC, &capability);
    if (ret == 0 && capability == 1) {
        m_presentationClock = CLOCK_MONOTONIC;
    } else {
        m_presentationClock = CLOCK_REALTIME;
    }

    if (s_modifiersEnv.has_value() && *s_modifiersEnv == false) {
        qCDebug(KWIN_DRM, "modifier support disabled by environment variable");
    } else {
        m_addFB2ModifiersSupported = drmGetCap(fd, DRM_CAP_ADDFB2_MODIFIERS, &capability) == 0 && capability == 1;
        qCDebug(KWIN_DRM) << "drmModeAddFB2WithModifiers is" << (m_addFB2ModifiersSupported ? "supported" : "not supported") << "on GPU" << this;
    }

    // find out what driver this kms device is using
    if (m_drmDevice->isNvidia()) {
        QFile moduleVersion("/sys/module/nvidia_drm/version");
        if (moduleVersion.open(QIODeviceBase::OpenModeFlag::ReadOnly)) {
            m_nvidiaDriverVersion = Version::parseString(moduleVersion.readLine(100));
        }
    }

    m_socketNotifier = std::make_unique<QSocketNotifier>(fd, QSocketNotifier::Read);
    connect(m_socketNotifier.get(), &QSocketNotifier::activated, this, &DrmGpu::dispatchEvents);

    initDrmResources();

    if (m_atomicModeSetting == false) {
        m_asyncPageflipSupported = drmGetCap(fd, DRM_CAP_ASYNC_PAGE_FLIP, &capability) == 0 && capability == 1;
    } else {
        m_asyncPageflipSupported = drmGetCap(fd, DRM_CAP_ATOMIC_ASYNC_PAGE_FLIP, &capability) == 0 && capability == 1;
    }

    m_delayedModesetTimer.setInterval(0);
    m_delayedModesetTimer.setSingleShot(true);
    connect(&m_delayedModesetTimer, &QTimer::timeout, this, &DrmGpu::doModeset);
    m_sharpnessSupported = std::ranges::all_of(m_crtcs, [](const std::unique_ptr<DrmCrtc> &crtc) {
        return crtc->sharpnessStrength.isValid();
    });

    // Make sure the render device list is up to date, otherwise we may first
    // select software rendering and only later switch to the render node
    GpuManager::self()->scanForRenderDevices();
    if (!GpuManager::self()->softwareDevice()) {
        // fallback for software rendering
        auto fallbackDevice = RenderDevice::open(m_drmDevice->path(), m_fd);
        m_kmsRenderDevice = fallbackDevice.get();
        if (!fallbackDevice) {
            qCWarning(KWIN_DRM, "Opening render device for %s failed", qPrintable(m_drmDevice->path()));
        } else {
            GpuManager::self()->addDevice(std::move(fallbackDevice));
        }
    }
    updateRenderDevice();
    connect(GpuManager::self(), &GpuManager::renderDeviceAdded, this, &DrmGpu::updateRenderDevice);
    connect(GpuManager::self(), &GpuManager::renderDeviceRemoved, this, &DrmGpu::updateRenderDevice);
}

DrmGpu::~DrmGpu()
{
    // clean up all `DrmFramebuffer`s before destroying the egl display
    removeOutputs();
    m_planeLayerMap.clear();
    m_legacyLayerMap.clear();
    m_legacyCursorLayerMap.clear();
    m_pipelineMap.clear();
    m_crtcs.clear();
    m_connectors.clear();
    m_planes.clear();
    m_socketNotifier.reset();
    if (m_kmsRenderDevice) {
        disconnect(GpuManager::self(), &GpuManager::renderDeviceRemoved, this, &DrmGpu::updateRenderDevice);
        GpuManager::self()->removeDevice(m_kmsRenderDevice);
        m_kmsRenderDevice = nullptr;
    }
}

FileDescriptor DrmGpu::createNonMasterFd() const
{
    char *path = drmGetDeviceNameFromFd2(m_fd);
    FileDescriptor fd{open(path, O_RDWR | O_CLOEXEC)};
    free(path);
    if (!fd.isValid()) {
        qCWarning(KWIN_DRM) << "Could not open DRM fd for leasing!" << strerror(errno);
    } else {
        if (drmIsMaster(fd.get())) {
            if (drmDropMaster(fd.get()) != 0) {
                qCWarning(KWIN_DRM) << "Could not create a non-master DRM fd for leasing!" << strerror(errno);
                return FileDescriptor{};
            }
        }
    }
    return fd;
}

clockid_t DrmGpu::presentationClock() const
{
    return m_presentationClock;
}

static std::vector<Facet::Plane> describePlanes(const std::vector<std::unique_ptr<DrmPlane>> &planes, const std::vector<std::unique_ptr<DrmCrtc>> &crtcs)
{
    return planes | std::views::transform([&crtcs](const auto &plane) {
        return Facet::Plane{
            .kind = uint32_t(plane->type.enumValue()),
            .possible = plane->possibleCrtcs(),
            .crtc = uint32_t(plane->crtcId.value()),
            .taken = std::ranges::contains(crtcs, plane.get(), &DrmCrtc::primaryPlane),
        };
    }) | std::ranges::to<std::vector>();
}

void DrmGpu::initDrmResources()
{
    // try atomic mode setting
    bool isEnvVarSet = false;
    bool noAMS = qEnvironmentVariableIntValue("KWIN_DRM_NO_AMS", &isEnvVarSet) != 0 && isEnvVarSet;
    // always set the cap, so autotests can read back properties,
    // even when this DrmGpu otherwise only uses legacy modesetting
    const bool atomicSuccessful = drmSetClientCap(m_fd, DRM_CLIENT_CAP_ATOMIC, 1) == 0;
    if (noAMS) {
        qCWarning(KWIN_DRM) << "Atomic Mode Setting requested off via environment variable. Using legacy mode on GPU" << this;
    } else if (atomicSuccessful) {
        if (m_drmDevice->isVirtualMachine()) {
            // ATOMIC must be set before attempting CURSOR_PLANE_HOTSPOT
            if (drmSetClientCap(m_fd, DRM_CLIENT_CAP_CURSOR_PLANE_HOTSPOT, 1) != 0) {
                qCWarning(KWIN_DRM, "Atomic Mode Setting disabled on GPU %s because of cursor offset issues in virtual machines", qPrintable(m_drmDevice->path()));
                drmSetClientCap(m_fd, DRM_CLIENT_CAP_ATOMIC, 0);
                noAMS = true;
            }
        }
        // Set the plane color pipeline cap now, after ATOMIC and before enumerating planes and
        // CRTCs: the kernel only exposes the per-plane COLOR_PIPELINE property once this cap is
        // set, and DrmCrtc::updateProperties() reads colorPipelineSupported() while building its
        // (cached) post-blend pipeline. Setting it after initDrmResources() would leave it false
        // during that setup, so the legacy CRTC CTM would wrongly stay active on capable hardware.
        m_colorPipelineSupported = s_colorPipelineEnv.value_or(false) && drmSetClientCap(m_fd, DRM_CLIENT_CAP_PLANE_COLOR_PIPELINE, 1) == 0;

        DrmUniquePtr<drmModePlaneRes> planeResources(drmModeGetPlaneResources(m_fd));
        if (planeResources && !noAMS) {
            qCDebug(KWIN_DRM) << "Using Atomic Mode Setting on gpu" << this;
            qCDebug(KWIN_DRM) << "Number of planes on GPU" << this << ":" << planeResources->count_planes;
            // create the plane objects
            for (unsigned int i = 0; i < planeResources->count_planes; ++i) {
                auto plane = std::make_unique<DrmPlane>(this, planeResources->planes[i]);
                if (plane->init()) {
                    m_allObjects << plane.get();
                    m_planes.push_back(std::move(plane));
                }
            }
            if (m_planes.empty()) {
                qCWarning(KWIN_DRM) << "Failed to create any plane. Falling back to legacy mode on GPU " << this;
            }
        } else {
            qCWarning(KWIN_DRM) << "Failed to get plane resources. Falling back to legacy mode on GPU " << this;
        }
    } else {
        qCWarning(KWIN_DRM) << "drmSetClientCap for Atomic Mode Setting failed. Using legacy mode on GPU" << this;
    }

    m_atomicModeSetting = !m_planes.empty();

    DrmUniquePtr<drmModeRes> resources(drmModeGetResources(m_fd));
    if (!resources) {
        qCCritical(KWIN_DRM) << "drmModeGetResources for getting CRTCs failed on GPU" << this;
        return;
    }
    for (int i = 0; i < resources->count_crtcs; ++i) {
        const uint32_t crtcId = resources->crtcs[i];
        const auto planes = describePlanes(m_planes, m_crtcs);
        const ptrdiff_t number = Facet::facet_planes_primary(planes.data(), planes.size(), crtcId, i);
        DrmPlane *primary = number < 0 ? nullptr : m_planes[number].get();
        if (m_atomicModeSetting && !primary) {
            qCWarning(KWIN_DRM) << "Could not find a suitable primary plane for crtc" << resources->crtcs[i];
            continue;
        }
        auto crtc = std::make_unique<DrmCrtc>(this, crtcId, i, primary);
        if (!crtc->init()) {
            continue;
        }
        m_allObjects << crtc.get();
        m_crtcs.push_back(std::move(crtc));
    }
}

bool DrmGpu::updateOutputs()
{
    DrmUniquePtr<drmModeRes> resources(drmModeGetResources(m_fd));
    if (!resources) {
        qCWarning(KWIN_DRM) << "drmModeGetResources failed:" << strerror(errno);
        return false;
    }

    // In principle these things are supposed to be detected through the wayland protocol.
    // In practice SteamVR doesn't always behave correctly
    if (DrmUniquePtr<drmModeLesseeListRes> lessees{drmModeListLessees(m_fd)}) {
        for (const DrmOutput *output : std::as_const(m_drmOutputs)) {
            if (output->lease()) {
                const bool leaseActive = std::ranges::any_of(std::span(lessees->lessees, lessees->count), [output](uint32_t id) {
                    return output->lease()->lesseeId() == id;
                });
                if (!leaseActive) {
                    Q_EMIT output->lease()->revokeRequested();
                }
            }
        }
    } else {
        qCWarning(KWIN_DRM) << "drmModeListLessees() failed:" << strerror(errno);
    }

    // update crtc properties
    for (const auto &crtc : std::as_const(m_crtcs)) {
        crtc->updateProperties();
    }
    // update plane properties
    for (const auto &plane : std::as_const(m_planes)) {
        plane->updateProperties();
    }

    // check for added and removed connectors
    QList<DrmConnector *> existing;
    QList<DrmOutput *> addedOutputs;
    for (int i = 0; i < resources->count_connectors; ++i) {
        const uint32_t currentConnector = resources->connectors[i];
        const auto it = std::ranges::find_if(m_connectors, [currentConnector](const auto &connector) {
            return connector->id() == currentConnector;
        });
        if (it == m_connectors.end()) {
            auto conn = std::make_shared<DrmConnector>(this, currentConnector);
            if (!conn->init()) {
                continue;
            }
            existing.push_back(conn.get());
            m_allObjects.push_back(conn.get());
            m_connectors.push_back(std::move(conn));
        } else {
            (*it)->updateProperties();
            existing.push_back(it->get());
        }
    }
    for (auto it = m_connectors.begin(); it != m_connectors.end();) {
        DrmConnector *conn = it->get();
        const auto output = findOutput(conn->id());
        const bool stillExists = existing.contains(conn);
        if (!stillExists || !conn->isConnected()) {
            if (output) {
                removeOutput(output);
            }
        } else if (!output) {
            qCDebug(KWIN_DRM, "New %soutput on GPU %s: %s", conn->isNonDesktop() ? "non-desktop " : "", qPrintable(m_drmDevice->path()), qPrintable(conn->modelName()));
            auto &pipeline = m_pipelineMap[conn];
            pipeline = std::make_unique<DrmPipeline>(conn);
            m_pipelines.push_back(pipeline.get());
            auto output = new DrmOutput(*it, pipeline.get());
            m_drmOutputs << output;
            addedOutputs << output;
            Q_EMIT outputAdded(output);
            pipeline->setActive(true);
            pipeline->setEnable(false);
            pipeline->setMode(conn->modes().front());
            pipeline->applyPendingChanges();
        } else {
            output->updateConnectorProperties();
        }
        if (stillExists) {
            if (conn->isConnected() && conn->linkStatus.isValid() && conn->linkStatus.enumValue() == DrmConnector::LinkStatus::Bad) {
                qCWarning(KWIN_DRM, "Bad link status detected on connector %s", qPrintable(conn->connectorName()));
                // force a modeset, to renegotiate the connection
                m_forceModeset = true;
            }
            it++;
        } else {
            m_allObjects.removeOne(it->get());
            it = m_connectors.erase(it);
        }
    }
    return true;
}

void DrmGpu::removeOutputs()
{
    const auto outputs = m_drmOutputs;
    for (DrmOutput *output : outputs) {
        removeOutput(output);
    }
}

static const std::chrono::milliseconds s_checkCrtcTimeout = environmentVariableIntValue("KWIN_DRM_PENDING_CONFIG_TIMEOUT").transform([](int value) {
    return std::chrono::milliseconds(value);
}).value_or(3s);

std::expected<void, OutputError> DrmGpu::testPendingConfiguration()
{
    // only change resources that aren't currently leased away
    const auto isLeased = [this](const auto *object, auto DrmPipeline::*ofPipeline) {
        return std::ranges::any_of(m_drmOutputs, [&](const DrmOutput *output) {
            return output->lease() && (output->pipeline()->*ofPipeline)() == object;
        });
    };
    struct Attempt
    {
        DrmGpu *gpu;
        std::vector<DrmPipeline *> pipelines; // one for each connector, or nullptr
        std::vector<DrmCrtc *> crtcs;
        std::expected<void, OutputError> result;

        void apply(const int *chosen) const
        {
            for (size_t i = 0; i < pipelines.size(); ++i) {
                if (chosen[i] >= -1) {
                    pipelines[i]->setCrtc(chosen[i] < 0 ? nullptr : crtcs[chosen[i]]);
                }
            }
        }
    } attempt{.gpu = this};
    std::vector<Facet::Connector> connectors;
    std::vector<Facet::Crtc> crtcs;
    for (const auto &conn : m_connectors) {
        if (isLeased(conn.get(), &DrmPipeline::connector)) {
            continue;
        }
        const auto it = m_pipelineMap.find(conn.get());
        DrmPipeline *pipeline = it == m_pipelineMap.end() ? nullptr : it->second.get();
        connectors.push_back({
            .crtc = uint32_t(conn->crtcId.value()),
            .possible = conn->possibleCrtcs(),
            .known = pipeline != nullptr,
            .wants = pipeline && pipeline->enabled() && conn->isConnected(),
        });
        attempt.pipelines.push_back(pipeline);
    }
    for (const auto &crtc : m_crtcs) {
        if (!isLeased(crtc.get(), &DrmPipeline::crtc)) {
            crtcs.push_back({.id = crtc->id(), .index = uint32_t(crtc->pipeIndex())});
            attempt.crtcs.push_back(crtc.get());
        }
    }
    const bool hasPreferAccuracy = std::ranges::any_of(m_drmOutputs, [](const auto &output) {
        return output->colorPowerTradeoff() == BackendOutput::ColorPowerTradeoff::PreferAccuracy;
    });
    const Facet::CrtcRules rules{
        .atomic = m_atomicModeSetting,
        .canSave = m_addFB2ModifiersSupported || hasPreferAccuracy,
        .patience = std::chrono::nanoseconds(s_checkCrtcTimeout).count(),
    };
    const Facet::CrtcDriver driver{
        .context = &attempt,
        .now = [] {
            return int64_t(std::chrono::nanoseconds(std::chrono::steady_clock::now().time_since_epoch()).count());
        },
        .test = [](void *context, const int *chosen, bool saving) {
            const auto attempt = static_cast<Attempt *>(context);
            attempt->apply(chosen);
            attempt->gpu->m_forceLowBandwidthMode = saving;
            attempt->result = attempt->gpu->testPipelines();
            return attempt->result ? Facet::crtcsWork : int(attempt->result.error().code);
        },
    };
    std::vector<int> chosen(connectors.size());
    m_lastLowBandwidthMode = m_forceLowBandwidthMode;
    const auto answer = Facet::facet_crtcs_assign(connectors.data(), connectors.size(), crtcs.data(), crtcs.size(), rules, driver, chosen.data());
    attempt.apply(chosen.data());
    m_forceLowBandwidthMode = answer.saving;
    switch (OutputErrorCode(answer.result)) {
    case OutputErrorCode::Timeout:
        return std::unexpected(OutputError{
            .code = OutputErrorCode::Timeout,
            .message = QStringLiteral("Checking CRTC assignments timed out"),
        });
    case OutputErrorCode::NotEnoughCrtcs:
        return std::unexpected(OutputError{
            .code = OutputErrorCode::NotEnoughCrtcs,
            .message = QStringLiteral("More outputs are enabled than there are CRTCs"),
        });
    default:
        return attempt.result;
    }
}

void DrmGpu::revertPendingConfiguration()
{
    // The test gave CRTCs and layers to all of them, not only to those that were to change
    const auto pipelines = unleasedPipelines();
    for (DrmPipeline *pipeline : pipelines) {
        pipeline->revertPendingChanges();
    }
    m_forceLowBandwidthMode = m_lastLowBandwidthMode;
    if (!m_atomicModeSetting) {
        // here, a test already changes what is on the screens
        if (const auto ret = testPipelines(); !ret) {
            qCWarning(KWIN_DRM, "Going back to the old output configuration failed: %s", qPrintable(ret.error().message));
        }
    }
}

void DrmGpu::keepPendingConfiguration()
{
    const auto pipelines = unleasedPipelines();
    for (DrmPipeline *pipeline : pipelines) {
        pipeline->applyPendingChanges();
    }
}

QList<DrmPipeline *> DrmGpu::unleasedPipelines() const
{
    QList<DrmPipeline *> ret;
    std::ranges::copy_if(m_pipelines, std::back_inserter(ret), [](const DrmPipeline *pipeline) {
        return !pipeline->output()->lease();
    });
    return ret;
}

void DrmGpu::releaseUnusedBuffers()
{
    const auto isLayerUsed = [this](DrmPipelineLayer *layer) {
        return std::ranges::any_of(m_pipelines, [layer](const auto &pipeline) {
            return pipeline->layers().contains(layer);
        });
    };
    for (const auto &[plane, layer] : m_planeLayerMap) {
        if (!isLayerUsed(layer.get())) {
            layer->releaseBuffers();
        }
    }
    for (const auto &[crtc, layer] : m_legacyLayerMap) {
        if (!isLayerUsed(layer.get())) {
            layer->releaseBuffers();
        }
    }
    for (const auto &[crtc, layer] : m_legacyCursorLayerMap) {
        if (!isLayerUsed(layer.get())) {
            layer->releaseBuffers();
        }
    }
}

std::expected<void, OutputError> DrmGpu::testPipelines()
{
    const auto pipelines = unleasedPipelines();
    if (pipelines.empty()) {
        // nothing to do
        return {};
    }
    assignOutputLayers();
    for (DrmPipeline *pipeline : pipelines) {
        if (!pipeline->enabled()) {
            continue;
        }
        // reset all outputs to their most basic configuration (primary plane without scaling)
        // for the test, and set the target rects appropriately
        const auto layers = pipeline->layers();
        for (auto layer : layers) {
            if (layer->type() == OutputLayerType::Primary) {
                layer->setTargetRect(Rect(QPoint(0, 0), pipeline->mode()->size()));
                layer->setSourceRect(Rect(QPoint(0, 0), pipeline->mode()->size()));
                layer->setEnabled(true);
                // the last picture may have been one of a program, with its own rotation and colors
                layer->setOffloadTransform(OutputTransform::Normal);
                layer->setColor(pipeline->output()->layerBlendingColor(), RenderingIntent::AbsoluteColorimetricNoAdaptation, ColorPipeline{});
                layer->setRequiredAlphaBits(0);
                // ensure we have suitable buffers for the test
                if (!layer->preparePresentationTest()) {
                    return std::unexpected(OutputError{
                        .code = OutputErrorCode::Other,
                        .message = QStringLiteral("Preparing test buffer failed"),
                    });
                }
            } else {
                layer->setEnabled(false);
            }
        }
    }
    return DrmPipeline::commitPipelines(pipelines, this, DrmPipeline::CommitMode::TestAllowModeset, unusedModesetObjects());
}

DrmOutput *DrmGpu::findOutput(quint32 connector)
{
    auto it = std::ranges::find_if(m_drmOutputs, [connector](DrmOutput *o) {
        return o->connector()->id() == connector;
    });
    if (it != m_drmOutputs.constEnd()) {
        return *it;
    }
    return nullptr;
}

bool DrmGpu::isIdle() const
{
    return std::ranges::none_of(m_pipelines, [](DrmPipeline *pipeline) {
        return pipeline->commitThread()->pageflipsPending();
    });
}

static std::chrono::nanoseconds convertTimestamp(const timespec &timestamp)
{
    return std::chrono::seconds(timestamp.tv_sec) + std::chrono::nanoseconds(timestamp.tv_nsec);
}

static std::chrono::nanoseconds convertTimestamp(clockid_t sourceClock, clockid_t targetClock,
                                                 const timespec &timestamp)
{
    if (sourceClock == targetClock) {
        return convertTimestamp(timestamp);
    }

    timespec sourceCurrentTime = {};
    timespec targetCurrentTime = {};

    clock_gettime(sourceClock, &sourceCurrentTime);
    clock_gettime(targetClock, &targetCurrentTime);

    const auto delta = convertTimestamp(sourceCurrentTime) - convertTimestamp(timestamp);
    return convertTimestamp(targetCurrentTime) - delta;
}

void DrmGpu::pageFlipHandler(int fd, unsigned int sequence, unsigned int sec, unsigned int usec, unsigned int crtc_id, void *user_data)
{
    const auto commit = DrmCommit::take(reinterpret_cast<uintptr_t>(user_data));
    if (!commit) {
        // The commit may have been destroyed while the device was paused, or
        // this may be a duplicate event. Neither may complete a newer commit.
        return;
    }
    const auto gpu = commit->gpu();
    const bool defunct = std::erase_if(gpu->m_defunctCommits, [commit](const auto &defunct) {
        return defunct.get() == commit;
    }) != 0;
    if (defunct) {
        return;
    }

    // The static_cast<> here are for a 32-bit environment where
    // sizeof(time_t) == sizeof(unsigned int) == 4 . Putting @p sec
    // into a time_t cuts off the most-significant bit (after the
    // year 2038), similarly long can't hold all the bits of an
    // unsigned multiplication.
    std::chrono::nanoseconds timestamp = convertTimestamp(gpu->presentationClock(), CLOCK_MONOTONIC,
                                                          {static_cast<time_t>(sec), static_cast<long>(usec * 1000)});
    if (timestamp == std::chrono::nanoseconds::zero()) {
        // in some cases this can happen a lot,
        // see https://gitlab.freedesktop.org/drm/amd/-/issues/4359 for example
        static uint64_t s_warningCounter = 0;
        s_warningCounter++;
        if (s_warningCounter == 10) {
            qCDebug(KWIN_DRM, "Too many invalid timestamps received, suppressing future warnings");
        } else if (s_warningCounter < 10) {
            qCDebug(KWIN_DRM, "Got invalid timestamp (sec: %u, usec: %u) on gpu %s",
                    sec, usec, qPrintable(gpu->drmDevice()->path()));
        }
        timestamp = std::chrono::steady_clock::now().time_since_epoch();
    }
    commit->pageFlipped(timestamp);
}

void DrmGpu::dispatchEvents()
{
    drmEventContext context = {};
    context.version = 3;
    context.page_flip_handler2 = pageFlipHandler;
    drmHandleEvent(m_fd, &context);
}

void DrmGpu::startOver()
{
    m_forceModeset = true;
    const auto pipelines = unleasedPipelines();
    for (DrmPipeline *pipeline : pipelines) {
        if (pipeline->activePending()) {
            pipeline->claimLayers();
            if (!m_atomicModeSetting) {
                DrmPipeline::forgetShownCrtc(this, pipeline->crtc());
            }
        }
    }
    maybeModeset(nullptr, nullptr);
}

void DrmGpu::lookAgain()
{
    // not right now, as this can delete whoever asks for it
    QTimer::singleShot(0, m_platform, [backend = m_platform]() {
        backend->updateOutputs();
    });
}

void DrmGpu::addDefunctCommit(std::unique_ptr<DrmCommit> &&commit)
{
    Q_ASSERT(QThread::currentThread() == QCoreApplication::instance()->thread());
    m_defunctCommits.push_back(std::move(commit));
}

void DrmGpu::removeOutput(DrmOutput *output)
{
    qCDebug(KWIN_DRM) << "Removing output" << output;
    m_drmOutputs.removeOne(output);
    Q_EMIT outputRemoved(output);
    m_pipelines.removeOne(output->pipeline());
    m_pendingModesetFrames.erase(output->pipeline());
    m_pipelineMap.erase(output->connector());
    output->removePipeline();
    output->unref();
    // force a modeset to make sure unused objects are cleaned up
    m_forceModeset = true;
    if (m_pipelines.isEmpty() || !m_pendingModesetFrames.empty()) {
        // with no pipelines left, no presentation will trigger the modeset,
        // and the others may have waited only for this one
        maybeModeset(nullptr, nullptr);
    }
}

DrmBackend *DrmGpu::platform() const
{
    return m_platform;
}

const QList<DrmPipeline *> DrmGpu::pipelines() const
{
    return m_pipelines;
}

std::unique_ptr<DrmLease> DrmGpu::leaseOutputs(const QList<DrmOutput *> &outputs)
{
    const bool alreadyLeased = std::ranges::any_of(outputs, [](DrmOutput *output) {
        return output->lease();
    });
    if (alreadyLeased) {
        return nullptr;
    }

    // allocate crtcs for the outputss
    for (DrmOutput *output : outputs) {
        output->pipeline()->setEnable(true);
        output->pipeline()->setActive(false);
    }
    auto revert = qScopeGuard([this] {
        revertPendingConfiguration();
    });
    const auto ret = testPendingConfiguration();
    if (!ret) {
        qCWarning(KWIN_DRM, "Output configuration for a drm lease failed: %s", qPrintable(ret.error().message));
        return nullptr;
    }

    const auto pipelines = unleasedPipelines();
    const bool isInUse = std::ranges::any_of(pipelines, [&outputs](const DrmPipeline *pipeline) {
        return std::ranges::any_of(outputs, [pipeline](const DrmOutput *output) {
            return output->pipeline()->crtc() && pipeline->isActiveOn(output->pipeline()->crtc());
        });
    });
    if (m_atomicModeSetting && isInUse) { // without it, the test has already moved the desktop
        // The kernel wouldn't let the program use a CRTC with a screen of the desktop, and after the lease, it wouldn't let
        // that screen leave it either. So the desktop moves now, and the next request can work.
        qCWarning(KWIN_DRM, "The desktop still uses what a drm lease needs. It works with the next request");
        revert.dismiss();
        for (DrmOutput *output : outputs) {
            output->pipeline()->setEnable(false);
            output->pipeline()->setCrtc(nullptr);
        }
        assignOutputLayers();
        keepPendingConfiguration();
        startOver();
        return nullptr;
    }

    QList<uint32_t> objects;
    for (DrmOutput *output : outputs) {
        if (!output->addLeaseObjects(objects)) {
            return nullptr;
        }
    }

    uint32_t lesseeId;
    FileDescriptor fd{drmModeCreateLease(m_fd, objects.constData(), objects.count(), 0, &lesseeId)};
    if (!fd.isValid()) {
        qCWarning(KWIN_DRM) << "Could not create DRM lease!" << strerror(errno);
        qCWarning(KWIN_DRM) << "Tried to lease the following" << objects.count() << "resources:";
        for (const uint32_t res : std::as_const(objects)) {
            qCWarning(KWIN_DRM) << res;
        }
        return nullptr;
    } else {
        qCDebug(KWIN_DRM) << "Created lease for" << objects.count() << "resources:";
        for (const uint32_t res : std::as_const(objects)) {
            qCDebug(KWIN_DRM) << res;
        }
        revert.dismiss();
        auto lease = std::make_unique<DrmLease>(this, std::move(fd), lesseeId, outputs);
        // Screens that are off may have other CRTCs now. If a later change doesn't work, they have to get those back, and not
        // the ones that are in the lease.
        keepPendingConfiguration();
        return lease;
    }
}

QList<DrmOutput *> DrmGpu::drmOutputs() const
{
    return m_drmOutputs;
}

int DrmGpu::fd() const
{
    return m_fd;
}

DrmDevice *DrmGpu::drmDevice() const
{
    return m_drmDevice.get();
}

bool DrmGpu::atomicModeSetting() const
{
    return m_atomicModeSetting;
}

bool DrmGpu::addFB2ModifiersSupported() const
{
    return m_addFB2ModifiersSupported;
}

bool DrmGpu::forceLowBandwidthMode() const
{
    return m_forceLowBandwidthMode;
}

bool DrmGpu::asyncPageflipSupported() const
{
    return m_asyncPageflipSupported;
}

bool DrmGpu::sharpnessSupported() const
{
    return m_sharpnessSupported;
}

bool DrmGpu::colorPipelineSupported() const
{
    return m_colorPipelineSupported;
}

std::optional<Version> DrmGpu::nvidiaDriverVersion() const
{
    return m_nvidiaDriverVersion;
}

bool DrmGpu::isRemoved() const
{
    return m_isRemoved;
}

void DrmGpu::setRemoved()
{
    m_isRemoved = true;
}

bool DrmGpu::needsModeset() const
{
    return m_forceModeset
        || !m_pendingModesetFrames.empty()
        || std::ranges::any_of(m_pipelines, [](DrmPipeline *pipeline) {
        return !pipeline->output()->lease() && pipeline->needsModeset();
    });
}

void DrmGpu::maybeModeset(DrmPipeline *pipeline, const std::shared_ptr<OutputFrame> &frame)
{
    if (pipeline && frame) {
        m_pendingModesetFrames.emplace(pipeline, frame);
    }
    const auto pipelines = unleasedPipelines();
    const bool presentPendingForAll = std::ranges::all_of(pipelines, [](const DrmPipeline *pipeline) {
        return pipeline->modesetPresentPending() || !pipeline->activePending();
    });
    if (!presentPendingForAll) {
        // commit only once all pipelines are ready for presentation
        return;
    }
    if (!isIdle()) {
        // doing a modeset with pending pageflips would crash
        return;
    }
    if (m_inModeset) {
        return;
    }
    // Modesets need to be done asynchronously, to match how presentation
    // normally works. This is necessary because the Compositor adds presentation
    // time feedbacks to the OutputFrame after calling LogicalOutput::present
    m_delayedModesetTimer.start();
}

void DrmGpu::doModeset()
{
    const auto pipelines = unleasedPipelines();
    if (pipelines.empty()) {
        m_pendingModesetFrames.clear();
        if (m_forceModeset) {
            // when the last output is removed, there's no pipeline commit left
            // to disable the now unused objects with. Disable them explicitly,
            // otherwise the kernel keeps scanning out to a disconnected connector
            const auto ret = DrmPipeline::commitPipelines(pipelines, this, DrmPipeline::CommitMode::CommitModeset, unusedModesetObjects());
            if (!ret) {
                qCWarning(KWIN_DRM, "Failed to disable unused drm resources: %s", qPrintable(ret.error().message));
            } else {
                m_defunctCommits.clear();
            }
        }
        m_forceModeset = false;
        return;
    }
    m_inModeset = true;
    const auto ret = DrmPipeline::commitPipelines(pipelines, this, DrmPipeline::CommitMode::CommitModeset, unusedModesetObjects());
    for (DrmPipeline *pipeline : std::as_const(pipelines)) {
        if (pipeline->modesetPresentPending()) {
            pipeline->resetModesetPresentPending();
        }
    }
    m_forceModeset = false;
    if (ret) {
        for (const auto &[pipeline, frame] : m_pendingModesetFrames) {
            frame->presented(std::chrono::steady_clock::now().time_since_epoch(), PresentationMode::VSync);
        }
        // nothing from before this is on the screens, also if nobody has ever said that it was there
        m_defunctCommits.clear();
    } else {
        qCCritical(KWIN_DRM, "Modeset failed: %s", qPrintable(ret.error().message));
        if (ret.error().code == OutputErrorCode::NoPermission) {
            // somebody else has the card now, which says nothing about the configuration
            lookAgain();
        } else {
            QTimer::singleShot(0, m_platform, [backend = m_platform]() {
                backend->goBack();
            });
        }
    }
    m_pendingModesetFrames.clear();
    m_inModeset = false;
    if (ret) {
        m_platform->checkTrial();
    }
}

QList<DrmObject *> DrmGpu::unusedModesetObjects() const
{
    QList<DrmObject *> ret = m_allObjects;
    for (const DrmPipeline *pipeline : m_pipelines) {
        ret.removeOne(pipeline->connector());
        if (pipeline->crtc()) {
            ret.removeOne(pipeline->crtc());
            // for modesets, only the primary plane should be enabled
            ret.removeOne(pipeline->crtc()->primaryPlane());
        }
    }
    return ret;
}

QSize DrmGpu::cursorSize() const
{
    return m_cursorSize;
}

void DrmGpu::releaseBuffers()
{
    for (DrmPipeline *pipeline : std::as_const(m_pipelines)) {
        pipeline->setLayers({});
        pipeline->applyPendingChanges();
    }
    for (const auto &plane : std::as_const(m_planes)) {
        plane->releaseCurrentBuffer();
        m_planeLayerMap.erase(plane.get());
    }
    for (const auto &crtc : std::as_const(m_crtcs)) {
        crtc->releaseCurrentBuffer();
        m_legacyLayerMap.erase(crtc.get());
        m_legacyCursorLayerMap.erase(crtc.get());
    }
}

void DrmGpu::createLayers()
{
    if (m_atomicModeSetting) {
        for (const auto &plane : m_planes) {
            m_planeLayerMap[plane.get()] = m_platform->renderBackend()->createDrmPlaneLayer(plane.get());
        }
    } else {
        for (const auto &crtc : m_crtcs) {
            m_legacyLayerMap[crtc.get()] = m_platform->renderBackend()->createDrmPlaneLayer(this, DrmPlane::TypeIndex::Primary);
            m_legacyCursorLayerMap[crtc.get()] = m_platform->renderBackend()->createDrmPlaneLayer(this, DrmPlane::TypeIndex::Cursor);
        }
    }
    assignOutputLayers();
    for (DrmPipeline *pipeline : std::as_const(m_pipelines)) {
        pipeline->applyPendingChanges();
    }
}

void DrmGpu::assignOutputLayers()
{
    struct Layers
    {
        DrmGpu *gpu;
        std::vector<QList<DrmPipelineLayer *>> ofPipelines;
    } layers{.gpu = this};
    std::vector<int> screens;
    for (DrmPipeline *pipeline : std::as_const(m_pipelines)) {
        DrmCrtc *crtc = pipeline->enabled() ? pipeline->crtc() : nullptr;
        // Programs get only the primary plane with a lease. The other ones are for the desktop.
        screens.push_back(crtc && !pipeline->output()->lease() ? crtc->pipeIndex() : pipeline->enabled() ? -1 : -2);
        auto &list = layers.ofPipelines.emplace_back();
        if (crtc && m_atomicModeSetting) {
            list = {m_planeLayerMap[crtc->primaryPlane()].get()};
        } else if (crtc) {
            list = {m_legacyLayerMap[crtc].get(), m_legacyCursorLayerMap[crtc].get()};
        }
    }
    const auto planes = describePlanes(m_planes, m_crtcs);
    Facet::facet_planes_share(planes.data(), planes.size(), screens.data(), screens.size(), &layers, [](void *context, size_t screen, size_t plane) {
        const auto layers = static_cast<Layers *>(context);
        layers->ofPipelines[screen].push_back(layers->gpu->m_planeLayerMap[layers->gpu->m_planes[plane].get()].get());
    });
    for (const auto &[pipeline, list] : std::views::zip(std::as_const(m_pipelines), std::as_const(layers.ofPipelines))) {
        pipeline->setLayers(list);
    }
}

std::shared_ptr<DrmFramebuffer> DrmGpu::importBuffer(GraphicsBuffer *buffer, FileDescriptor &&readFence)
{
    const DmaBufAttributes *attributes = buffer->dmabufAttributes();
    if (Q_UNLIKELY(!attributes)) {
        return nullptr;
    }

    const auto it = m_fbCache.constFind(buffer);
    if (it != m_fbCache.constEnd()) {
        return std::make_shared<DrmFramebuffer>(it->lock(), buffer, std::move(readFence));
    }

    uint32_t handles[] = {0, 0, 0, 0};
    auto cleanup = qScopeGuard([this, &handles]() {
        for (int i = 0; i < 4; ++i) {
            if (handles[i] == 0) {
                continue;
            }
            bool closed = false;
            for (int j = 0; j < i; ++j) {
                if (handles[i] == handles[j]) {
                    closed = true;
                    break;
                }
            }
            if (closed) {
                continue;
            }
            drmCloseBufferHandle(m_fd, handles[i]);
        }
    });
    for (int i = 0; i < attributes->planeCount; ++i) {
        if (drmPrimeFDToHandle(m_fd, attributes->fd[i].get(), &handles[i]) != 0) {
            qCWarning(KWIN_DRM, "drmPrimeFDToHandle failed: %s", strerror(errno));
            return nullptr;
        }
    }

    uint32_t framebufferId = 0;
    int ret;
    if (addFB2ModifiersSupported() && attributes->modifier != DRM_FORMAT_MOD_INVALID) {
        uint64_t modifier[4] = {0, 0, 0, 0};
        for (int i = 0; i < attributes->planeCount; ++i) {
            modifier[i] = attributes->modifier;
        }
        ret = drmModeAddFB2WithModifiers(m_fd,
                                         attributes->width,
                                         attributes->height,
                                         attributes->format,
                                         handles,
                                         attributes->pitch.data(),
                                         attributes->offset.data(),
                                         modifier,
                                         &framebufferId,
                                         DRM_MODE_FB_MODIFIERS);
    } else {
        ret = drmModeAddFB2(m_fd,
                            attributes->width,
                            attributes->height,
                            attributes->format,
                            handles,
                            attributes->pitch.data(),
                            attributes->offset.data(),
                            &framebufferId,
                            0);
        if (ret == -EOPNOTSUPP && attributes->planeCount == 1) {
            ret = drmModeAddFB(m_fd,
                               attributes->width,
                               attributes->height,
                               24, 32,
                               attributes->pitch[0],
                               handles[0],
                               &framebufferId);
        }
    }

    if (ret != 0) {
        return nullptr;
    }

    auto fbData = std::make_shared<DrmFramebufferData>(this, framebufferId, buffer);
    m_fbCache[buffer] = fbData;
    connect(buffer, &GraphicsBuffer::destroyed, this, &DrmGpu::forgetBufferObject);
    return std::make_shared<DrmFramebuffer>(fbData, buffer, std::move(readFence));
}

void DrmGpu::forgetBuffer(GraphicsBuffer *buf)
{
    disconnect(buf, &GraphicsBuffer::destroyed, this, &DrmGpu::forgetBufferObject);
    m_fbCache.remove(buf);
}

void DrmGpu::forgetBufferObject(QObject *buf)
{
    m_fbCache.remove(static_cast<GraphicsBuffer *>(buf));
}

QList<OutputLayer *> DrmGpu::compatibleOutputLayers(BackendOutput *output) const
{
    if (auto virt = qobject_cast<DrmVirtualOutput *>(output)) {
        return {virt->primaryLayer()};
    }
    // TODO once dynamic ownership of layers is defined somehow,
    // additionally return planes that aren't currently in use
    return static_cast<DrmOutput *>(output)->pipeline()->layers() | std::ranges::to<QList<OutputLayer *>>();
}

RenderDevice *DrmGpu::renderDevice() const
{
    return m_renderDevice;
}

void DrmGpu::setRenderDevice(RenderDevice *device)
{
    if (m_renderDevice == device) {
        return;
    }
    m_renderDevice = device;
    Q_EMIT renderDeviceChanged();
}

void DrmGpu::updateRenderDevice()
{
    if (RenderDevice *renderDev = GpuManager::self()->compatibleRenderDevice(m_drmDevice.get())) {
        setRenderDevice(renderDev);
    } else {
        qCWarning(KWIN_DRM, "Couldn't find any render device for %s", qPrintable(m_drmDevice->path()));
        setRenderDevice(nullptr);
    }
}

DrmLease::DrmLease(DrmGpu *gpu, FileDescriptor &&fd, uint32_t lesseeId, const QList<DrmOutput *> &outputs)
    : m_gpu(gpu)
    , m_fd(std::move(fd))
    , m_lesseeId(lesseeId)
    , m_outputs(outputs)
{
    for (const auto output : m_outputs) {
        output->leased(this);
    }
}

DrmLease::~DrmLease()
{
    qCDebug(KWIN_DRM, "Revoking lease with leaseID %d", m_lesseeId);
    drmModeRevokeLease(m_gpu->fd(), m_lesseeId);
    for (DrmOutput *output : m_outputs) {
        output->leaseEnded();
        output->pipeline()->setEnable(false);
    }
}

FileDescriptor &DrmLease::fd()
{
    return m_fd;
}

uint32_t DrmLease::lesseeId() const
{
    return m_lesseeId;
}

}

QDebug &operator<<(QDebug &s, const KWin::DrmGpu *gpu)
{
    s << gpu->drmDevice()->path();
    return s;
}

#include "moc_drm_gpu.cpp"
