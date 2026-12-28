/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "compositor.h"

#include "config-kwin.h"
#if KWIN_BUILD_SCREENLOCKER
#include "locker/coverage.h"
#endif

#include "core/backendoutput.h"
#include "core/brightnessdevice.h"
#include "core/drm_formats.h"
#include "core/drmdevice.h"
#include "core/gpumanager.h"
#include "core/graphicsbufferview.h"
#include "core/outputbackend.h"
#include "core/outputlayer.h"
#include "core/renderbackend.h"
#include "core/renderdevice.h"
#include "core/renderloop.h"
#include "cursor.h"
#include "cursorsource.h"
#include "dbusinterface.h"
#include "effect/effecthandler.h"
#include "facet/choice.h"
#include "facet/light.h"
#include "facet/planes.h"
#include "ftrace.h"
#include "opengl/eglbackend.h"
#include "opengl/glplatform.h"
#include "outputconfigurationstore.h"
#include "renderloopdrivenqanimationdriver.h"
#include "scene/cursoritem.h"
#include "scene/itemrenderer_opengl.h"
#include "scene/surfaceitem.h"
#include "scene/surfaceitem_wayland.h"
#include "scene/workspacescene.h"
#include "utils/common.h"
#include "utils/envvar.h"
#include "wayland/surface.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"

#include <KCrash>
#include <QQuickWindow>
#include <QVarLengthArray>
#include <optional>
#include <ranges>
#include <sys/stat.h>

namespace KWin
{

Compositor *Compositor::create(QObject *parent)
{
    Q_ASSERT(!s_compositor);
    auto *compositor = new Compositor(parent);
    s_compositor = compositor;
    return compositor;
}

Compositor *Compositor::s_compositor = nullptr;
Compositor *Compositor::self()
{
    return s_compositor;
}

Compositor::Compositor(QObject *workspace)
    : QObject(workspace)
    , m_allowOverlaysEnv(environmentVariableBoolValue("KWIN_USE_OVERLAYS"))
    , m_renderLoopDrivenAnimationDriver(new RenderLoopDrivenQAnimationDriver(this))
    , m_resetTimer(std::make_unique<QTimer>())
{
    // register DBus
    new CompositorDBusInterface(this);

    m_renderLoopDrivenAnimationDriver->install();
    connect(m_renderLoopDrivenAnimationDriver, &RenderLoopDrivenQAnimationDriver::started, this, [this]() {
        // foreach output, schedule repaint on render loop
        for (const auto &it : m_primaryViews) {
            RenderLoop *loop = it.first;
            loop->scheduleRepaint();
        }
    });

    FTraceLogger::create();

    connect(GpuManager::self(), &GpuManager::renderDeviceRemoved, this, [this](RenderDevice *device) {
        if (m_primaryDevice != device) {
            kwinApp()->scene()->detachRenderer(device);
            return;
        }
        if (GpuManager::self()->renderDevices().empty()) {
            qCFatal(KWIN_CORE, "All GPUs were removed!");
            return;
        }
        qCWarning(KWIN_CORE, "Primary GPU %s was removed", qPrintable(m_primaryDevice->path()));
        stop();
        m_primaryDevice = nullptr;
        // this will choose a new render device
        start();
        qCWarning(KWIN_CORE, "Switched primary GPU to %s", qPrintable(m_primaryDevice->path()));
        Q_EMIT primaryGpuChanged();
    });

    m_resetTimer->setSingleShot(true);
    m_resetTimer->setInterval(0);
    connect(m_resetTimer.get(), &QTimer::timeout, this, &Compositor::reinitialize);
}

Compositor::~Compositor()
{
    Q_EMIT aboutToDestroy();
    stop(); // this can't be called in the destructor of Compositor
    s_compositor = nullptr;
}

BackendOutput *Compositor::findOutput(RenderLoop *loop) const
{
    const auto outputs = kwinApp()->outputBackend()->outputs();
    for (BackendOutput *output : outputs) {
        if (output->renderLoop() == loop) {
            return output;
        }
    }
    return nullptr;
}

void Compositor::reinitialize()
{
    // Restart compositing
    stop();
    start();
}

void Compositor::handleFrameRequested(RenderLoop *renderLoop)
{
    composite(renderLoop);
}

bool Compositor::isActive()
{
    return m_state == State::On;
}

RenderBackend *Compositor::backend() const
{
    return m_backend.get();
}

RenderDevice *Compositor::primaryDevice() const
{
    return m_primaryDevice;
}

static QVariantHash collectCrashInformation(const EglBackend *backend)
{
    const GLPlatform *glPlatform = backend->openglContext()->glPlatform();

    QVariantHash gpuInformation;
    gpuInformation[QStringLiteral("api_type")] = QStringLiteral("OpenGL");
    gpuInformation[QStringLiteral("name")] = QString::fromUtf8(glPlatform->glRendererString());
    if (backend->renderDevice()->drmDevice() && backend->renderDevice()->drmDevice()->pciDeviceInfo()) {
        const auto pciInfo = backend->renderDevice()->drmDevice()->pciDeviceInfo();
        gpuInformation[QStringLiteral("id")] = QString::number(pciInfo->device_id, 16);
        gpuInformation[QStringLiteral("vendor_id")] = QString::number(pciInfo->vendor_id, 16);
    }
    if (glPlatform->driverVersion().isValid()) {
        gpuInformation[QStringLiteral("version")] = glPlatform->driverVersion().toString();
    }

    return gpuInformation;
}

static QList<QByteArray> splitPathList(const QByteArray &input)
{
    QList<QByteArray> ret;
    Facet::facet_paths_split(input.constData(), input.size(), &ret, [](void *list, const char *path, size_t length) {
        static_cast<QList<QByteArray> *>(list)->append(QByteArray(path, length));
    });
    return ret;
}

const auto s_drmDevicesEnv = splitPathList(qgetenv("KWIN_DRM_DEVICES"));

static RenderDevice *selectRenderDevice()
{
    for (const QByteArray &path : s_drmDevicesEnv) {
        struct stat buf;
        if (stat(path.data(), &buf) == -1) {
            qCWarning(KWIN_CORE) << "Failed to fstat drm fd" << path;
            continue;
        }
        RenderDevice *device = GpuManager::self()->compatibleRenderDevice(buf.st_rdev);
        if (device) {
            return device;
        }
    }
    if (!s_drmDevicesEnv.isEmpty()) {
        return GpuManager::self()->softwareDevice();
    }

    const auto &devices = GpuManager::self()->renderDevices();
    if (devices.empty()) {
        return nullptr;
    }
    const auto all = kwinApp()->outputBackend()->outputs();
    // A display that is off needs no pictures. When KWin starts, all of them are, but it may know already which ones it will
    // switch on. Their first test needs a graphics card, so this can't wait for that.
    auto outputs = all | std::views::filter(&BackendOutput::isEnabled) | std::ranges::to<QList>();
    if (outputs.isEmpty()) {
        outputs = OutputConfigurationStore::expectedOutputs(all);
    }
    if (outputs.isEmpty()) {
        outputs = all;
    }
    QVarLengthArray<Facet::Card, 4> cards;
    for (const auto &device : devices) {
        Facet::Card card{.software = device->eglDisplay()->isSoftwareRenderer()};
        for (BackendOutput *output : outputs) {
            if (output->scanoutDevice() && GpuManager::self()->compatibleRenderDevice(&*output->scanoutDevice()) == device.get()) {
                card.internal += output->isInternal();
                card.desktop += !output->isNonDesktop();
                card.displays++;
            }
        }
        cards.push_back(card);
    }
    return devices[Facet::facet_cards_best(cards.constData(), cards.size())].get();
}

bool Compositor::attemptOpenGLCompositing()
{
    RenderDevice *device = m_primaryDevice;
    if (!device) {
        device = selectRenderDevice();
        if (!device) {
            qCWarning(KWIN_CORE, "Found no render device!");
            return false;
        }
        qCDebug(KWIN_CORE, "Chose %s as the primary GPU", qPrintable(device->path()));
    }
    std::unique_ptr<EglBackend> backend = kwinApp()->outputBackend()->createOpenGLBackend(device);
    if (!backend->init()) {
        if (!m_primaryDevice) {
            device = GpuManager::self()->softwareDevice();
            backend = kwinApp()->outputBackend()->createOpenGLBackend(device);
            if (backend->init()) {
                qCWarning(KWIN_CORE, "Falling back to a software device!");
            } else {
                return false;
            }
        } else {
            qCWarning(KWIN_CORE, "Initializing OpenGL renderer failed!");
            return false;
        }
    }
    m_primaryDevice = device;

    KCrash::setGPUData(collectCrashInformation(backend.get()));

    const QByteArray forceEnv = qgetenv("KWIN_COMPOSE");
    if (!forceEnv.isEmpty()) {
        if (qstrcmp(forceEnv, "O2") == 0 || qstrcmp(forceEnv, "O2ES") == 0) {
            qCDebug(KWIN_CORE) << "OpenGL 2 compositing enforced by environment variable";
        } else {
            // OpenGL 2 disabled by environment variable
            return false;
        }
    } else {
        if (backend->openglContext()->glPlatform()->recommendedCompositor() < OpenGLCompositing) {
            qCDebug(KWIN_CORE) << "Driver does not recommend OpenGL compositing";
            return false;
        }
    }

    // We only support the OpenGL 2+ shader API, not GL_ARB_shader_objects
    if (!backend->openglContext()->hasVersion(Version(2, 0))) {
        qCDebug(KWIN_CORE) << "OpenGL 2.0 is not supported";
        return false;
    }
    m_backend = std::move(backend);
    qCDebug(KWIN_CORE) << "OpenGL compositing has been successfully initialized";
    return true;
}

void Compositor::createRenderer()
{
    // If compositing has been restarted, try to use the last used compositing type.
    const QList<CompositingType> availableCompositors = kwinApp()->outputBackend()->supportedCompositors();
    QList<CompositingType> candidateCompositors;

    if (m_selectedCompositor != NoCompositing) {
        candidateCompositors.append(m_selectedCompositor);
    } else {
        candidateCompositors = availableCompositors;

        const auto userConfigIt = std::find(candidateCompositors.begin(), candidateCompositors.end(), options->compositingMode());
        if (userConfigIt != candidateCompositors.end()) {
            candidateCompositors.erase(userConfigIt);
            candidateCompositors.prepend(options->compositingMode());
        } else {
            qCWarning(KWIN_CORE) << "Configured compositor not supported by Platform. Falling back to defaults";
        }
    }

    for (auto type : std::as_const(candidateCompositors)) {
        bool stop = false;
        switch (type) {
        case OpenGLCompositing:
            qCDebug(KWIN_CORE) << "Attempting to load the OpenGL scene";
            stop = attemptOpenGLCompositing();
            break;
        case QPainterCompositing:
            stop = true;
            break;
        case NoCompositing:
            qCDebug(KWIN_CORE) << "Starting without compositing...";
            stop = true;
            break;
        }

        if (stop) {
            break;
        } else if (qEnvironmentVariableIsSet("KWIN_COMPOSE")) {
            qCCritical(KWIN_CORE) << "Could not fulfill the requested compositing mode in KWIN_COMPOSE:" << type << ". Exiting.";
            qApp->quit();
        }
    }
}

void Compositor::start()
{
    if (kwinApp()->isTerminating()) {
        return;
    }
    if (m_state != State::Off) {
        return;
    }

    Q_EMIT aboutToToggleCompositing();
    m_state = State::Starting;

    if (!m_backend) {
        createRenderer();
    }

    if (!m_backend) {
        m_state = State::Off;

        qCCritical(KWIN_CORE) << "The used windowing system requires compositing";
        qCCritical(KWIN_CORE) << "We are going to quit KWin now as it is broken";
        qApp->quit();
        return;
    }

    if (m_selectedCompositor == NoCompositing) {
        m_selectedCompositor = m_backend->compositingType();

        switch (m_selectedCompositor) {
        case NoCompositing:
            break;
        case OpenGLCompositing:
            QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
            break;
        case QPainterCompositing:
            QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
            break;
        }
    }

    const auto &devices = GpuManager::self()->renderDevices();
    for (const auto &device : devices) {
        kwinApp()->scene()->attachRenderer(device.get(), std::make_unique<ItemRendererOpenGL>(device.get()));
        connect(device.get(), &RenderDevice::resetDetected, this, &Compositor::gpuResetDetected);
    }

    handleOutputsChanged();
    connect(workspace(), &Workspace::outputsChanged, this, &Compositor::handleOutputsChanged);
    connect(kwinApp()->outputBackend(), &OutputBackend::outputRemoved, this, &Compositor::removeOutput);

    m_state = State::On;

    // Sets also the 'effects' pointer.
    new EffectsHandler(this, kwinApp()->scene());

    Q_EMIT compositingToggled(true);
}

void Compositor::stop()
{
    if (m_state == State::Off || m_state == State::Stopping) {
        return;
    }
    m_state = State::Stopping;
    Q_EMIT aboutToToggleCompositing();
    Q_EMIT aboutToStop();

    // Some effects might need access to effect windows when they are about to
    // be destroyed, for example to unreference deleted windows, so we have to
    // make sure that effect windows outlive effects.
    delete effects;
    effects = nullptr;

    disconnect(workspace(), &Workspace::outputsChanged, this, &Compositor::handleOutputsChanged);
    disconnect(kwinApp()->outputBackend(), &OutputBackend::outputRemoved, this, &Compositor::removeOutput);

    if (m_backend->compositingType() == OpenGLCompositing) {
        // some layers need a context current for destruction
        (void)static_cast<EglBackend *>(m_backend.get())->openglContext()->makeCurrent();
    }

    const auto loops = m_primaryViews | std::views::transform([](const auto &pair) {
        return pair.first;
    }) | std::ranges::to<QList>();
    for (RenderLoop *loop : loops) {
        removeOutput(findOutput(loop));
    }

    const auto &devices = GpuManager::self()->renderDevices();
    for (const auto &device : devices) {
        kwinApp()->scene()->detachRenderer(device.get());
        disconnect(device.get(), &RenderDevice::resetDetected, this, &Compositor::gpuResetDetected);
    }

    m_backend.reset();

    m_state = State::Off;
    Q_EMIT compositingToggled(false);
}

void Compositor::gpuResetDetected()
{
    m_resetTimer->start();
}

static bool isTearingRequested(const Item *item)
{
    if (item->presentationHint() == PresentationModeHint::Async) {
        return true;
    }

    const auto childItems = item->childItems();
    return std::ranges::any_of(childItems, [](const Item *childItem) {
        return isTearingRequested(childItem);
    });
}

static Facet::Raster raster(LogicalOutput *logicalOutput, BackendOutput *backendOutput, double scale)
{
    return {logicalOutput->geometryF().topLeft(), scale, backendOutput->deviceOffset(), backendOutput->transform().kind(), backendOutput->pixelSize()};
}

static bool prepareDirectScanout(RenderView *view, LogicalOutput *logicalOutput, BackendOutput *backendOutput, const std::shared_ptr<OutputFrame> &frame)
{
    if (!view->isVisible() || !view->layer()->scanoutDevice()) {
        return false;
    }
    const auto layer = view->layer();
    const auto candidate = view->scanoutCandidate();
    layer->setScanoutCandidate(candidate);
    if (!candidate) {
        return false;
    }
    const auto buffer = candidate->buffer();
    if (!buffer) {
        return false;
    }
    const auto attrs = buffer->dmabufAttributes();
    if (!attrs) {
        return false;
    }
    const auto compatibleDevice = GpuManager::self()->compatibleRenderDevice(layer->scanoutDevice());
    if (attrs->device != layer->scanoutDevice()->deviceId() && (!compatibleDevice || attrs->device != compatibleDevice->deviceId())) {
        // Disallow direct scanout between GPUs, as
        // - there are some significant driver bugs with direct scanout from other GPUs,
        //   like https://gitlab.freedesktop.org/drm/amd/-/issues/2075
        // - with implicit modifiers, direct scanout on secondary GPUs
        //   is also very unlikely to yield the correct results.
        // - requesting clients to re-allocate from an incompatible device can trigger
        //   driver bugs as well (like rendering freezing on Nvidia, when asked to
        //   re-allocate for an integrated GPU)
        return false;
    }

    const auto info = FormatInfo::get(attrs->format);
    const auto bufferType = info && info->floatingPoint ? ColorPipeline::InputType::FloatingPoint : ColorPipeline::InputType::FixedPoint;

    layer->setTargetRect(Facet::facet_raster_place(raster(logicalOutput, backendOutput, view->scale()), candidate->mapToView(candidate->rect(), view)));
    layer->setEnabled(true);
    layer->setSourceRect(candidate->bufferSourceBox());
    layer->setBufferTransform(candidate->bufferTransform());
    layer->setOffloadTransform(candidate->bufferTransform().combine(backendOutput->transform().inverted()));
    layer->setColor(candidate->colorDescription(), candidate->renderingIntent(), ColorPipeline::create(candidate->colorDescription(), backendOutput->layerBlendingColor(), candidate->renderingIntent(), bufferType));
    if (!layer->earlyScanoutChecks()) {
        return false;
    }
    const bool tearing = frame->presentationMode() == PresentationMode::Async || frame->presentationMode() == PresentationMode::AdaptiveAsync;
    const auto formats = tearing ? layer->supportedAsyncDrmFormats() : layer->supportedDrmFormats();
    if (!formats.containsFormat(attrs->format, attrs->modifier) || !layer->importScanoutBuffer(candidate->buffer(), candidate->syncFd().duplicate(), frame)) {
        candidate->setScanoutHint(layer->scanoutDevice(), formats);
        return false;
    }
    return true;
}

static bool prepareRendering(RenderView *view, LogicalOutput *logicalOutput, BackendOutput *backendOutput, uint32_t requiredAlphaBits)
{
    if (!view->isVisible()) {
        return false;
    }
    // Beside a mirrored display there are black bars, which belong to the picture.
    const QSize border(view->renderOffset().x(), view->renderOffset().y());
    const auto drawing = Facet::facet_raster_drawing(raster(logicalOutput, backendOutput, backendOutput->scale()), view->viewport(), border, view->hotspot() * view->scale(), backendOutput->modeSize());
    if (!drawing.visible) {
        return false;
    }

    const auto layer = view->layer();
    const double reference = backendOutput->colorDescription()->referenceLuminance();
    const double maxOutputLuminance = backendOutput->colorDescription()->maxHdrLuminance().value_or(reference);
    const double usedMaxLuminance = std::min(view->desiredHdrHeadroom() * reference, maxOutputLuminance);
    layer->setSourceRect(Rect(QPoint(0, 0), drawing.rect.size()));
    layer->setTargetRect(drawing.rect);
    layer->setHotspot(drawing.hotspot);
    layer->setEnabled(true);
    layer->setOffloadTransform(OutputTransform::Normal);
    layer->setBufferTransform(backendOutput->transform());
    layer->setColor(backendOutput->layerBlendingColor()->withHdrMetadata(reference, usedMaxLuminance), RenderingIntent::AbsoluteColorimetricNoAdaptation, ColorPipeline{});
    layer->setRequiredAlphaBits(requiredAlphaBits);
    return layer->preparePresentationTest();
}

static bool renderLayer(RenderView *view, LogicalOutput *logicalOutput, BackendOutput *backendOutput, const std::shared_ptr<OutputFrame> &frame, const Region &surfaceDamage)
{
    auto beginInfo = view->layer()->beginFrame(frame.get());
    if (!beginInfo) {
        return false;
    }
    auto &[renderTarget, repaint] = beginInfo.value();
    const Region bufferDamage = surfaceDamage.united(repaint).intersected(renderTarget.transformedRect());
    view->paint(renderTarget, view->renderOffset(), bufferDamage);
    return view->layer()->endFrame(bufferDamage, surfaceDamage, frame.get());
}

static OutputLayer *findLayer(std::span<OutputLayer *const> layers, OutputLayerType type)
{
    const auto it = std::ranges::find_if(layers, [type](OutputLayer *layer) {
        return layer->type() == type;
    });
    return it == layers.end() ? nullptr : *it;
}

// The layers of a display that may be used, and what goes on which of them.
struct LayerPlan
{
    LayerPlan(SceneView *sceneView, const QList<OutputLayer *> &all, bool overlays, bool cursor)
        : sceneView(sceneView)
    {
        for (OutputLayer *layer : all) {
            offers.push_back({uint32_t(offers.size()), layer->type(), layer->minZpos(), layer->maxZpos(), layer->zpos(), 0, 0});
        }
        offers.resize(Facet::facet_slots_sort(offers.data(), offers.size(), overlays, cursor));
        for (Facet::Slot &slot : offers) {
            layers.push_back(all[slot.index]);
            const auto recommended = layers.back()->recommendedSizes();
            slot.firstSize = sizes.size();
            slot.sizes = recommended.size();
            sizes.append(recommended.constData(), recommended.size());
        }
    }

    // From top to bottom
    void setItems(const QList<Item *> &candidates, Item *scene)
    {
        items = candidates;
        items.push_back(scene);
        for (Item *item : std::as_const(items)) {
            const auto role = item == scene ? Facet::Role::Scene : qobject_cast<CursorItem *>(item) ? Facet::Role::Cursor : Facet::Role::Surface;
            const bool cursor = role == Facet::Role::Cursor;
            parts.push_back({role, sizes.isEmpty() ? RectF() : item->mapToView(cursor ? item->boundingRect() : item->rect(), sceneView)});
        }
    }

    // Uses nothing if there isn't even a layer for the scene.
    void assign(Facet::Attempt attempt)
    {
        uses.resize(parts.size(), {}); // without a value, Qt leaves anything there
        uses.resize(Facet::facet_slots_assign(attempt, parts.constData(), parts.size(), offers.data(), offers.size(), sizes.constData(), sizes.size(),
                                               {sceneView->viewport(), sceneView->scale(), {}}, uses.data()));
        for (qsizetype i = 0; i < offers.size(); ++i) {
            if (layers[i]->zpos() != offers[i].place) {
                layers[i]->setZpos(offers[i].place);
            }
        }
    }

    Facet::Attempt retry(bool again) const
    {
        return Facet::facet_slots_retry(uses.constData(), uses.size(), again);
    }

    SceneView *const sceneView;
    QList<OutputLayer *> layers;
    QVarLengthArray<Facet::Slot, 8> offers;
    QVarLengthArray<QSize, 8> sizes;
    QList<Item *> items;
    QVarLengthArray<Facet::Part, 8> parts;
    // From bottom to top
    QVarLengthArray<Facet::Use, 8> uses;
};

std::pair<QList<Compositor::LayerData>, std::expected<void, OutputError>> Compositor::setupLayers(const LayerPlan &plan,
                                                                                                  LogicalOutput *logicalOutput,
                                                                                                  BackendOutput *backendOutput,
                                                                                                  const std::shared_ptr<OutputFrame> &frame,
                                                                                                  std::unordered_set<OutputLayer *> &toUpdate)
{
    if (plan.uses.isEmpty()) {
        return std::make_pair(QList<LayerData>(), std::unexpected(OutputError{
                                                      .code = OutputErrorCode::Other,
                                                      .message = QStringLiteral("no layer fits"),
                                                  }));
    }
    SceneView *const sceneView = plan.sceneView;
    QList<OutputLayer *> unusedOutputLayers = plan.layers;
    QList<LayerData> layers;
    auto &overlayViews = m_overlayViews[backendOutput->renderLoop()];
    auto &timers = m_overlayTimers[backendOutput->renderLoop()];

    for (const Facet::Use &use : plan.uses) {
        OutputLayer *layer = plan.layers[use.slot];
        Item *item = plan.items[use.part];
        const bool isCursor = use.role == Facet::Role::Cursor;
        if (use.role == Facet::Role::Scene) {
            sceneView->setLayer(layer);
            layers.push_back(LayerData{
                .view = sceneView,
                .directScanout = false,
                .directScanoutOnly = false,
                .highPriority = true,
                .surfaceDamage = Region(),
                .requiredAlphaBits = use.alphaBits,
            });
            overlayViews.erase(layer);
            timers.erase(layer);
            unusedOutputLayers.removeOne(layer);
            continue;
        }
        auto &view = overlayViews[layer];
        if (!view || view->item() != item) {
            if (isCursor) {
                // special handling for the cursor
                view = std::make_unique<ItemTreeView>(sceneView, item, logicalOutput, backendOutput, layer);
                const auto &timer = timers[layer] = std::make_unique<QTimer>();
                timer->setSingleShot(true);
                timer->setInterval(0);

                connect(layer, &OutputLayer::repaintScheduled, timer.get(), qOverload<>(&QTimer::start));
                connect(timer.get(), &QTimer::timeout, view.get(), [logicalOutput, backendOutput, cursorView = view.get()]() {
                    // this just deals with moving the plane asynchronously, for improved latency.
                    // enabling and disabling the cursor image still happen in composite()
                    const auto outputLayer = cursorView->layer();
                    if (!outputLayer->isEnabled()
                        || !outputLayer->deviceRepaints().isEmpty()
                        || !cursorView->isVisible()) {
                        // composite() handles this
                        return;
                    }
                    std::optional<std::chrono::nanoseconds> maxVrrCursorDelay;
                    if (backendOutput->renderLoop()->repaintDriver()) {
                        maxVrrCursorDelay = std::chrono::nanoseconds(Facet::facet_cursor_delay(backendOutput->minVrrRefreshRateHz().value_or(0)));
                    }
                    outputLayer->setTargetRect(Facet::facet_raster_place(raster(logicalOutput, backendOutput, backendOutput->scale()), cursorView->viewport()));
                    outputLayer->setEnabled(true);
                    if (cursorView->needsRepaint()) {
                        if (!prepareRendering(cursorView, logicalOutput, backendOutput, 8)) {
                            return;
                        }
                        if (!renderLayer(cursorView, logicalOutput, backendOutput, nullptr, cursorView->collectDamage())) {
                            return;
                        }
                    }
                    if (backendOutput->presentAsync(outputLayer, maxVrrCursorDelay)) {
                        // prevent composite() from also pushing an update with the cursor layer
                        // to avoid adding cursor updates that are synchronized with primary layer updates
                        outputLayer->resetRepaints();
                    }
                });
            } else {
                view = std::make_unique<ItemView>(sceneView, item, logicalOutput, backendOutput, layer);
                timers.erase(layer);
            }
        } else {
            const auto it = timers.find(layer);
            if (it != timers.end()) {
                it->second->stop();
            }
        }
        layers.push_back(LayerData{
            .view = view.get(),
            .directScanout = !isCursor,
            .directScanoutOnly = !isCursor,
            .highPriority = isCursor,
            .surfaceDamage = Region(),
            .requiredAlphaBits = use.alphaBits,
        });
        view->setUnderlay(use.under);
        unusedOutputLayers.removeOne(layer);
    }

    // disable entirely unused output layers
    for (OutputLayer *layer : unusedOutputLayers) {
        overlayViews.erase(layer);
        timers.erase(layer);
        layer->setEnabled(false);
        // TODO only add the layer to `toUpdate` when necessary
        toUpdate.insert(layer);
    }

    // If a single layer covers the whole output, try to move the trailing encode of its color
    // pipeline (the panel OETF, which the plane's own gamma often can't represent) to the
    // output's post blending stage, by re-targeting the layer at a linear intermediate
    // colorspace. That keeps the layer on direct scanout instead of falling back to shader
    // composition. It's only safe with a single layer though, as the post blending stage
    // applies to the whole output
    bool postBlendOffloaded = false;
    if (layers.size() == 1 && layers[0].directScanout) {
        RenderView *const view = layers[0].view;
        SurfaceItem *const candidate = view->layer()->scanoutDevice() ? view->scanoutCandidate() : nullptr;
        // note that layerBlendingColor may already be an intermediate from the last frame's offload
        const auto baseBlend = backendOutput->blendingColor();
        if (candidate && !ColorPipeline::create(candidate->colorDescription(), baseBlend, candidate->renderingIntent(), ColorPipeline::InputType::FixedPoint).isIdentity()) {
            const auto linearBlend = baseBlend->withTransferFunction(TransferFunction(TransferFunction::linear, 0, baseBlend->transferFunction().maxLuminance));
            // the output merges this before its own post blending color management, so that the
            // shared blend space encode cancels and the panel OETF ends up after blending
            const auto postBlend = ColorPipeline::create(linearBlend, baseBlend, RenderingIntent::AbsoluteColorimetricNoAdaptation, ColorPipeline::InputType::FixedPoint);
            postBlendOffloaded = backendOutput->setPostBlendPipeline(postBlend, linearBlend);
        }
    }
    if (!postBlendOffloaded) {
        backendOutput->resetPostBlendPipeline();
    }

    // import buffers and prepare rendering
    for (auto &layer : layers) {
        if (layer.directScanout && !prepareDirectScanout(layer.view, logicalOutput, backendOutput, frame)) {
            return std::make_pair(layers, std::unexpected(OutputError{
                                              .code = OutputErrorCode::Other,
                                              .message = QStringLiteral("preparing direct scanout failed"),
                                          }));
        }
    }
    for (auto &layer : layers) {
        if (!layer.directScanout && !prepareRendering(layer.view, logicalOutput, backendOutput, layer.requiredAlphaBits)) {
            return std::make_pair(layers, std::unexpected(OutputError{
                                              .code = OutputErrorCode::Other,
                                              .message = QStringLiteral("preparing rendering failed"),
                                          }));
        }
    }
    return std::make_pair(layers, backendOutput->testPresentation(frame));
}

static Facet::Light light(const BackendOutput *output, const RenderLoop *renderLoop)
{
    const auto brightness = output->currentBrightness();
    const auto device = output->brightnessDevice();
    return {
        .wish = output->brightnessSetting(),
        .now = brightness.value_or(0),
        .dimmingWish = output->dimming(),
        .dimming = output->currentDimming(),
        .refreshRate = renderLoop->refreshRate(),
        .steps = device ? std::max(device->brightnessSteps(), 0) : -1,
        .known = brightness.has_value(),
        .hdr = output->highDynamicRange(),
        .internal = output->isInternal(),
        .automatic = output->lastBrightnessAdjustmentReason() == BackendOutput::BrightnessReason::AutomaticBrightness,
    };
}

void Compositor::composite(RenderLoop *renderLoop)
{
    WorkspaceScene *scene = kwinApp()->scene();
    BackendOutput *output = findOutput(renderLoop);
    LogicalOutput *logicalOutput = workspace()->findOutput(output);
    const auto primaryView = m_primaryViews[renderLoop].get();
    fTraceDuration("Paint (", output->name(), ")");

    // This must come first.
    renderLoop->prepareNewFrame();
    primaryView->setNextPresentationTimestamp(renderLoop->nextPresentationTimestamp(), output->refreshRate(), renderLoop->repaintDriver());

    if (m_renderLoopDrivenAnimationDriver->isRunning()) {
        m_renderLoopDrivenAnimationDriver->advanceToNextFrame(renderLoop->nextPresentationTimestamp());
    }

    auto totalTimeQuery = std::make_unique<CpuRenderTimeQuery>();
    // 60 Hz for a mode without a refresh rate, as for the commits
    auto frame = std::make_shared<OutputFrame>(renderLoop, std::chrono::nanoseconds(1'000'000'000'000 / (output->refreshRate() ? output->refreshRate() : 60'000)));
#if KWIN_BUILD_SCREENLOCKER
    if (const auto generation = ScreenLocker::Locker::self()->acquiring()) {
        frame->addFeedback(std::make_shared<LockFeedback>(generation, output), {});
    }
#endif
    const Facet::Shine shine = Facet::facet_light_next(light(output, renderLoop));
    frame->setBrightness(shine.brightness);
    frame->setDimmingFactor(shine.dimming);

    Window *const activeWindow = workspace()->activeWindow();
    SurfaceItem *const activeFullscreenItem = activeWindow && activeWindow->isFullScreen() && activeWindow->frameGeometry().intersects(primaryView->viewport()) ? activeWindow->surfaceItem() : nullptr;
    frame->setContentType(activeWindow && activeFullscreenItem ? activeFullscreenItem->contentType() : ContentType::None);

    const bool wantsAdaptiveSync = activeWindow && activeWindow->frameGeometry().intersects(primaryView->viewport()) && activeWindow->wantsAdaptiveSync();
    const bool tearing = (output->capabilities() & BackendOutput::Capability::Tearing) && options->allowTearing() && activeFullscreenItem && activeWindow->wantsTearing(isTearingRequested(activeFullscreenItem));
    frame->setPresentationMode(Facet::facet_frame_mode(output->capabilities() & BackendOutput::Capability::Vrr, int(output->vrrPolicy()), wantsAdaptiveSync, tearing));

    primaryView->prePaint(frame.get());

    // This has to happen right after prePaint, so that the scene's stacking order is valid.
    const Facet::Light lightNow = light(output, renderLoop);
    const bool boost = Facet::facet_light_can_boost(lightNow) && output->edrPolicy() == BackendOutput::EdrPolicy::Always;
    Facet::Headroom headroom = Facet::facet_light_boost(lightNow, boost ? primaryView->desiredHdrHeadroom() : 1.0, output->maxPossibleArtificialHdrHeadroom(),
                                                        output->artificialHdrHeadroom(), frame->refreshDuration().count());
    frame->setArtificialHdrHeadroom(headroom.next);

    LayerPlan plan(primaryView, m_backend->compatibleOutputLayers(output), m_allowOverlaysEnv.value_or(output->recommendsOverlayUse()), !m_brokenCursors.contains(renderLoop));
    plan.setItems(scene->layerCandidates(plan.layers.size()), scene->containerItem());
    plan.assign(Facet::Attempt::Everything);

    std::unordered_set<OutputLayer *> toUpdate;
    auto [layers, result] = setupLayers(plan, logicalOutput, output, frame, toUpdate);

    // test and downgrade the configuration until the test is successful
    for (auto attempt = plan.retry(false); !result && attempt != Facet::Attempt::Nothing; attempt = plan.retry(true)) {
        plan.assign(attempt);
        std::tie(layers, result) = setupLayers(plan, logicalOutput, output, frame, toUpdate);
    }

    const auto renderLayers = [&]() -> std::expected<void, OutputError> {
        for (auto &layer : layers) {
            if (!layer.view->layer()->needsRepaint()) {
                continue;
            }
            toUpdate.insert(layer.view->layer());
            layer.surfaceDamage |= layer.view->collectDamage();
            layer.surfaceDamage |= layer.view->layer()->deviceRepaints();
            layer.view->layer()->resetRepaints();
            if (layer.view->layer()->isEnabled() && !layer.directScanout) {
                if (!renderLayer(layer.view, logicalOutput, output, frame, layer.surfaceDamage)) {
                    return std::unexpected(OutputError{
                        .code = OutputErrorCode::Other,
                        .message = QStringLiteral("Rendering a layer failed"),
                    });
                }
            }
        }
        return {};
    };
    const auto present = [&]() {
        // TODO make Output::present take a set instead of a list
        return output->present(toUpdate | std::ranges::to<QList>(), frame);
    };

    // now actually render the layers that need rendering
    if (result) {
        // before rendering, enable and disable all the views that need it,
        // which may add repaints to other layers
        for (auto &layer : layers) {
            layer.view->setExclusive(layer.view->layer()->isEnabled());
        }

        // Note that effects may schedule repaints while rendering
        renderLoop->newFramePrepared();
        result = renderLayers();
    } else {
        renderLoop->newFramePrepared();
    }

    // NOTE that this does not count the time spent in BackendOutput::present,
    // but the drm backend, where that's necessary, tracks that time itself
    totalTimeQuery->end();
    frame->addRenderTimeQuery(std::move(totalTimeQuery));
    result = result.and_then(present);
    if (!result) {
        // legacy modesetting can't do (useful) presentation tests
        // and even with atomic modesetting, drivers are buggy and atomic tests
        // sometimes have false positives

        // same fallbacks as above
        bool again = false;
        for (auto attempt = plan.retry(false); !result && attempt != Facet::Attempt::Nothing; attempt = plan.retry(true)) {
            plan.assign(attempt);
            std::tie(layers, result) = setupLayers(plan, logicalOutput, output, frame, toUpdate);
            result = result.and_then(renderLayers).and_then(present);
            if (result && again) {
                // Disabling the cursor layer helped... so disable it permanently,
                // to prevent constantly attempting to render the hardware cursor again.
                // This should only ever happen with legacy modesetting, where
                // presentation can't be tested.
                // TODO move this to the drm backend?
                qCWarning(KWIN_CORE, "Disabling hardware cursor because of presentation failure");
                m_brokenCursors.insert(renderLoop);
            }
            again = true;
        }
    }

    scene->frame(primaryView, frame.get());
    primaryView->postPaint();

    // the layers have to stay valid until after postPaint, so this needs to happen after it
    if (!result) {
        qCWarning(KWIN_CORE, "Failed to find a working output layer configuration: %s", qPrintable(result.error().message));
        qCWarning(KWIN_CORE, "Enabled layers:");
        for (const auto &layer : layers) {
            if (!layer.view->layer()->isEnabled()) {
                continue;
            }
            qCWarning(KWIN_CORE) << "src" << layer.view->layer()->sourceRect() << "-> dst" << layer.view->layer()->targetRect();
        }
        output->repairPresentation();
    }

    headroom.next = *frame->artificialHdrHeadroom();
    const bool unfinished = Facet::facet_light_unfinished(light(output, renderLoop), {*frame->brightness(), *frame->dimmingFactor()}, headroom);
    if (unfinished || m_renderLoopDrivenAnimationDriver->isRunning()) {
        // we're currently running an animation, for example to change the brightness
        renderLoop->scheduleRepaint();
    }
}

void Compositor::handleOutputsChanged()
{
    for (auto &[loop, layer] : m_primaryViews) {
        disconnect(loop, &RenderLoop::frameRequested, this, &Compositor::handleFrameRequested);
    }
    m_overlayTimers.clear();
    m_overlayViews.clear();
    m_primaryViews.clear();
    const auto outputs = kwinApp()->outputBackend()->outputs();
    for (BackendOutput *output : outputs) {
        if (LogicalOutput *logicalOutput = workspace()->findOutput(output)) {
            addOutput(logicalOutput, output);
        }
    }
}

void Compositor::addOutput(LogicalOutput *logicalOutput, BackendOutput *backendOutput)
{
    if (backendOutput->isPlaceholder()) {
        return;
    }
    assignOutputLayers(logicalOutput, backendOutput);
    connect(backendOutput->renderLoop(), &RenderLoop::frameRequested, this, &Compositor::handleFrameRequested);
}

void Compositor::removeOutput(BackendOutput *output)
{
    if (output->isPlaceholder()) {
        return;
    }
    disconnect(output->renderLoop(), &RenderLoop::frameRequested, this, &Compositor::handleFrameRequested);
    m_overlayTimers.erase(output->renderLoop());
    m_overlayViews.erase(output->renderLoop());
    m_primaryViews.erase(output->renderLoop());
    m_brokenCursors.erase(output->renderLoop());
}

void Compositor::assignOutputLayers(LogicalOutput *logicalOutput, BackendOutput *backendOutput)
{
    const auto layers = m_backend->compatibleOutputLayers(backendOutput);
    const auto primaryLayer = findLayer(layers, OutputLayerType::Primary);
    Q_ASSERT(primaryLayer);
    auto &sceneView = m_primaryViews[backendOutput->renderLoop()];
    if (sceneView) {
        sceneView->setLayer(primaryLayer);
    } else {
        sceneView = std::make_unique<SceneView>(kwinApp()->scene(), logicalOutput, backendOutput, primaryLayer, m_primaryDevice);
        sceneView->setScale(backendOutput->scale());
        sceneView->setRenderOffset(backendOutput->deviceOffset());
        const auto updateViewport = [view = sceneView.get(), logicalOutput, backendOutput]() {
            // this matches how the renderer snaps elements to the pixel grid
            const Rect scaled = logicalOutput->geometryF().scaled(backendOutput->scale()).rounded();
            view->setViewport(scaled.scaled(1.0 / backendOutput->scale()));
        };
        updateViewport();
        connect(logicalOutput, &LogicalOutput::geometryChanged, sceneView.get(), updateViewport);
        connect(backendOutput, &BackendOutput::scaleChanged, sceneView.get(), [view = sceneView.get(), backendOutput]() {
            view->setScale(backendOutput->scale());
        });
        connect(backendOutput, &BackendOutput::deviceOffsetChanged, sceneView.get(), [view = sceneView.get(), backendOutput]() {
            view->setRenderOffset(backendOutput->deviceOffset());
        });
    }
    // will be re-assigned in the next composite() pass
    m_overlayViews.erase(backendOutput->renderLoop());
    m_overlayTimers.erase(backendOutput->renderLoop());
}

} // namespace KWin

#include "moc_compositor.cpp"
