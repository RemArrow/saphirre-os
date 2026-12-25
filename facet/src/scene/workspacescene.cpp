/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>

    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later
*/

/*
 Design:

 When compositing is turned on, XComposite extension is used to redirect
 drawing of windows to pixmaps and XDamage extension is used to get informed
 about damage (changes) to window contents. This code is mostly in composite.cpp .

 Compositor::performCompositing() starts one painting pass. Painting is done
 by painting the screen, which in turn paints every window. Painting can be affected
 using effects, which are chained. E.g. painting a screen means that actually
 paintScreen() of the first effect is called, which possibly does modifications
 and calls next effect's paintScreen() and so on, until Scene::finalPaintScreen()
 is called.

 There are 3 phases of every paint (not necessarily done together):
 The pre-paint phase, the paint phase and the post-paint phase.

 The pre-paint phase is used to find out about how the painting will be actually
 done (i.e. what the effects will do). For example when only a part of the screen
 needs to be updated and no effect will do any transformation it is possible to use
 an optimized paint function. How the painting will be done is controlled
 by the mask argument, see PAINT_WINDOW_* and PAINT_SCREEN_* flags in scene.h .
 For example an effect that decides to paint a normal windows as translucent
 will need to modify the mask in its prePaintWindow() to include
 the PAINT_WINDOW_TRANSLUCENT flag. The paintWindow() function will then get
 the mask with this flag turned on and will also paint using transparency.

 The paint pass does the actual painting, based on the information collected
 using the pre-paint pass. After running through the effects' paintScreen()
 either paintGenericScreen() or optimized paintSimpleScreen() are called.
 Those call paintWindow() on windows (not necessarily all), possibly using
 clipping to optimize performance and calling paintWindow() first with only
 PAINT_WINDOW_OPAQUE to paint the opaque parts and then later
 with PAINT_WINDOW_TRANSLUCENT to paint the transparent parts. Function
 paintWindow() again goes through effects' paintWindow() until
 finalPaintWindow() is called, which calls the window's performPaint() to
 do the actual painting.

 The post-paint can be used for cleanups and is also used for scheduling
 repaints during the next painting pass for animations. Effects wanting to
 repaint certain parts can manually damage them during post-paint and repaint
 of these parts will be done during the next paint pass.

*/

#include "scene/workspacescene.h"
#include "compositor.h"
#include "core/backendoutput.h"
#include "core/graphicsbufferview.h"
#include "core/output.h"
#include "core/outputlayer.h"
#include "core/pixelgrid.h"
#include "core/renderdevice.h"
#include "core/renderloop.h"
#include "core/renderviewport.h"
#include "cursoritem.h"
#include "effect/effecthandler.h"
#include "opengl/eglbackend.h"
#include "opengl/eglcontext.h"
#include "scene/backgroundeffectitem.h"
#include "scene/decorationitem.h"
#include "scene/dndiconitem.h"
#include "scene/itemrenderer.h"
#include "scene/rootitem.h"
#include "scene/surfaceitem.h"
#include "scene/windowitem.h"
#include "utils/envvar.h"
#include "wayland/seat.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"

#include <KGlobalAccel>
#include <KLocalizedString>
#include <QAction>
#include <QtMath>

#include "core/regionbridge.h"
#include "facet/paint.h"
#include <QVarLengthArray>

namespace KWin
{

//****************************************
// Scene
//****************************************

WorkspaceScene::WorkspaceScene()
    : m_containerItem(std::make_unique<RootItem>(this))
    , m_overlayItem(std::make_unique<RootItem>(this))
    , m_cursorItem(std::make_unique<CursorItem>(m_overlayItem.get()))
{
    setGeometry(workspace()->geometry());
    connect(workspace(), &Workspace::geometryChanged, this, [this]() {
        setGeometry(workspace()->geometry());
    });

    connect(waylandServer()->seat(), &SeatInterface::dragStarted, this, &WorkspaceScene::createDndIconItem);
    connect(waylandServer()->seat(), &SeatInterface::dragEnded, this, &WorkspaceScene::destroyDndIconItem);

    // make sure it's over the dnd icon
    m_cursorItem->setZ(1);
    connect(Cursors::self(), &Cursors::hiddenChanged, this, &WorkspaceScene::updateCursor);
    connect(Cursors::self(), &Cursors::positionChanged, this, &WorkspaceScene::updateCursor);
    updateCursor();

    QAction *toggleAction = new QAction(this);
    toggleAction->setProperty("componentName", QStringLiteral("kwin"));
    toggleAction->setObjectName("Toggle Show Compositing");
    toggleAction->setText(i18n("Toggle “Show Compositing” effect"));
    KGlobalAccel::self()->setDefaultShortcut(toggleAction, QList<QKeySequence>());
    KGlobalAccel::self()->setShortcut(toggleAction, QList<QKeySequence>());
    connect(toggleAction, &QAction::triggered, this, [this]() {
        setLayerDebugging(!m_layerDebugging);
    });
}

WorkspaceScene::~WorkspaceScene()
{
}

void WorkspaceScene::attachRenderer(RenderDevice *device, std::unique_ptr<ItemRenderer> &&renderer)
{
    auto &ref = m_renderers[device];
    ref = std::move(renderer);
    ref->setLayerDebugging(m_layerDebugging);
}

void WorkspaceScene::detachRenderer(RenderDevice *device)
{
    releaseResources(device, m_containerItem.get());
    releaseResources(device, m_overlayItem.get());
    releaseResources(device, m_cursorItem.get());

    m_renderers.erase(device);
}

void WorkspaceScene::createDndIconItem()
{
    DragAndDropIcon *dragIcon = waylandServer()->seat()->dragIcon();
    if (!dragIcon) {
        return;
    }
    m_dndIcon = std::make_unique<DragAndDropIconItem>(dragIcon, m_overlayItem.get());

    auto updatePosition = [this]() {
        const auto position = waylandServer()->seat()->dragPosition();
        m_dndIcon->setPosition(position);
        m_dndIcon->setOutput(workspace()->outputAt(position));
    };

    updatePosition();
    connect(waylandServer()->seat(), &SeatInterface::dragMoved, m_dndIcon.get(), updatePosition);
}

void WorkspaceScene::destroyDndIconItem()
{
    m_dndIcon.reset();
}

void WorkspaceScene::updateCursor()
{
    if (Cursors::self()->isCursorHidden()) {
        m_cursorItem->setVisible(false);
    } else {
        m_cursorItem->setVisible(true);
        m_cursorItem->setPosition(Cursors::self()->currentCursor()->pos());
    }
}

Item *WorkspaceScene::containerItem() const
{
    return m_containerItem.get();
}

Item *WorkspaceScene::overlayItem() const
{
    return m_overlayItem.get();
}

Item *WorkspaceScene::cursorItem() const
{
    return m_cursorItem.get();
}

static bool checkForBlackBackground(Item *background)
{
    SurfaceItem *surface = qobject_cast<SurfaceItem *>(background);
    if (!surface) {
        return false;
    }
    if (!surface->buffer()
        || (!surface->buffer()->singlePixelAttributes() && !surface->buffer()->shmAttributes())
        || surface->buffer()->size() != QSize(1, 1)) {
        return false;
    }
    const GraphicsBufferView view(surface->buffer());
    if (!view.image()) {
        return false;
    }
    const QRgb rgb = view.image()->pixel(0, 0);
    const QVector3D encoded(qRed(rgb) / 255.0, qGreen(rgb) / 255.0, qBlue(rgb) / 255.0);
    const QVector3D nits = surface->colorDescription()->mapTo(encoded, ColorDescription(Colorimetry::BT709, TransferFunction(TransferFunction::linear), 100, 0, std::nullopt, std::nullopt), surface->renderingIntent());
    // below 0.1 nits, it shouldn't be noticeable that we replace it with black
    return nits.lengthSquared() <= (0.1 * 0.1);
}

// Borrow the scene for a pass. The scratch regions keep the returned spans alive until the next request.
struct PaintSource
{
    SceneView *view;
    RegionF opaque;
    Region dirty;

    Facet::View coordinates() const
    {
        return {view->viewport(), view->scale(), view->renderOffset()};
    }

    Facet::Source source()
    {
        return {
            .context = this,
            .draws = [](void *context, Item *item, bool holes) {
                auto view = static_cast<PaintSource *>(context)->view;
                return view->shouldRenderItem(item) || (holes && view->shouldRenderHole(item));
            },
            .rounded = [](Item *item) { return !item->borderRadius().isNull(); },
            .clips = [](Item *item, const Facet::Corner &corner) {
                return corner.owner->borderRadius().clips(item->rect(), corner.bounds);
            },
            .opaque = [](void *context, Item *item, const Facet::Corner &corner) {
                auto &area = static_cast<PaintSource *>(context)->opaque;
                area = item->opaque();
                if (corner.owner) {
                    area = corner.owner->borderRadius().clip(area, corner.bounds);
                }
                return Facet::Parts<RectF>{area.rects().data(), size_t(area.rects().size())};
            },
            .surface = [](Item *item) -> Facet::Buffer {
                auto surface = dynamic_cast<SurfaceItem *>(item);
                auto buffer = surface ? surface->buffer() : nullptr;
                if (!buffer || !buffer->dmabufAttributes()) {
                    return {};
                }
                const auto info = FormatInfo::get(buffer->dmabufAttributes()->format);
                const auto interval = surface->frameTimeEstimation();
                return {true, info ? info->bitsPerPixel : UINT32_MAX, interval ? interval->count() : -1};
            },
            .black = checkForBlackBackground,
            .take = [](void *context, Item *item) {
                auto self = static_cast<PaintSource *>(context);
                self->dirty = item->takeDeviceRepaints(self->view);
                const auto parts = self->dirty.rects();
                return Facet::Parts<Rect>{parts.data(), size_t(parts.size())};
            },
            .background = [](Item *item) -> int64_t {
                if (auto background = qobject_cast<BackgroundEffectItem *>(item)) {
                    return background->pixelsToExpandRepaintsBelowOpaqueRegions();
                }
                return -1;
            },
        };
    }
};

static const bool s_forceSoftwareCursor = environmentVariableBoolValue("KWIN_FORCE_SW_CURSOR").value_or(false);

QList<Item *> WorkspaceScene::layerCandidates(ssize_t maxTotalCount) const
{
    PaintSource paint{painted_delegate};
    auto source = paint.source();
    const Facet::Request request{containerItem(), overlayItem(), cursorItem(), maxTotalCount, s_forceSoftwareCursor, effects->blocksDirectScanout()};
    QList<Item *> result;
    Facet::facet_layers(Facet::tree, source, paint.coordinates(), request, &result, [](void *list, Item *const *items, size_t count) {
        *static_cast<QList<Item *> *>(list) = QList<Item *>(items, items + count);
    });
    return result;
}

static double getDesiredHdrHeadroom(Item *item)
{
    if (!item->isVisible()) {
        return 1;
    }
    double ret = 1;
    const auto children = item->childItems();
    for (const auto &child : children) {
        ret = std::max(ret, getDesiredHdrHeadroom(child));
    }
    const auto &color = item->colorDescription();
    if (color->maxHdrLuminance() && *color->maxHdrLuminance() > color->referenceLuminance()) {
        return std::max(ret, *color->maxHdrLuminance() / color->referenceLuminance());
    } else {
        return ret;
    }
}

double WorkspaceScene::desiredHdrHeadroom() const
{
    double maxHeadroom = 1;
    for (const auto &item : stacking_order) {
        if (!item->window()->frameGeometry().intersects(painted_delegate->viewport())) {
            continue;
        }
        maxHeadroom = std::max(maxHeadroom, getDesiredHdrHeadroom(item));
    }
    return maxHeadroom;
}

void WorkspaceScene::frame(SceneView *delegate, OutputFrame *frame)
{
    LogicalOutput *logicalOutput = delegate->logicalOutput();
    const auto frameTime = std::chrono::duration_cast<std::chrono::milliseconds>(logicalOutput->backendOutput()->renderLoop()->lastPresentationTimestamp());
    m_containerItem->framePainted(delegate, logicalOutput, frame, frameTime);
    if (m_overlayItem) {
        m_overlayItem->framePainted(delegate, logicalOutput, frame, frameTime);
    }
}

void WorkspaceScene::prePaint(SceneView *delegate, OutputFrame *frame)
{
    painted_delegate = delegate;
    painted_screen = painted_delegate->logicalOutput();

    m_containerItem->prepareFrame(painted_delegate, painted_screen, painted_delegate->nextPresentationTimestamp());
    m_overlayItem->prepareFrame(painted_delegate, painted_screen, painted_delegate->nextPresentationTimestamp());

    createStackingOrder();

    // preparation step
    effects->startPaint();

    ScreenPrePaintData prePaintData;
    prePaintData.mask = 0;
    prePaintData.screen = painted_screen;
    prePaintData.view = delegate;
    prePaintData.frame = frame;

    effects->makeOpenGLContextCurrent();
    Q_EMIT preFrameRender();

    effects->prePaintScreen(prePaintData);
    m_paintContext.deviceDamage = painted_delegate->mapToDeviceCoordinatesAligned(prePaintData.paint) & painted_delegate->deviceRect();
    m_paintContext.mask = prePaintData.mask;
    m_paintContext.phase2Data.clear();

    if (m_paintContext.mask & (PAINT_SCREEN_TRANSFORMED | PAINT_SCREEN_WITH_TRANSFORMED_WINDOWS)) {
        preparePaintGenericScreen();
    } else {
        preparePaintSimpleScreen();
    }
}

static void resetRepaintsHelper(Item *item, SceneView *delegate)
{
    if (delegate->shouldRenderItem(item)) {
        item->resetRepaints(delegate);
    }

    const auto childItems = item->childItems();
    for (Item *childItem : childItems) {
        resetRepaintsHelper(childItem, delegate);
    }
}

void WorkspaceScene::preparePaintGenericScreen()
{
    for (WindowItem *windowItem : std::as_const(stacking_order)) {
        resetRepaintsHelper(windowItem, painted_delegate);

        WindowPrePaintData data;
        data.mask = m_paintContext.mask;

        effects->prePaintWindow(painted_delegate, windowItem->effectWindow(), data);
        m_paintContext.phase2Data.append(Phase2Data{
            .item = windowItem,
            .deviceRegion = Region::infinite(),
            .deviceOpaque = Region{},
            .mask = data.mask,
        });
    }
}

void WorkspaceScene::preparePaintSimpleScreen()
{
    for (WindowItem *windowItem : std::as_const(stacking_order)) {
        Window *window = windowItem->window();
        WindowPrePaintData data;
        data.mask = m_paintContext.mask;

        effects->prePaintWindow(painted_delegate, windowItem->effectWindow(), data);

        PaintSource paint{painted_delegate};
        auto source = paint.source();
        auto opaque = RegionBridge::take<Region>(Facet::facet_opaque(Facet::tree, source, paint.coordinates(), windowItem, window->opacity(), data.mask & PAINT_WINDOW_TRANSLUCENT));
        m_paintContext.phase2Data.append(Phase2Data{
            .item = windowItem,
            .deviceRegion = Region{},
            .deviceOpaque = std::move(opaque),
            .mask = data.mask,
        });
    }
}

// The regions in the paint context must stay available to effects between passes.
struct PaintPass
{
    QVarLengthArray<Facet::Phase, 48> windows;

    PaintPass(auto &items, SceneView *view, const RenderViewport *viewport = nullptr)
    {
        for (auto &data : items) {
            const bool transformed = data.mask & Scene::PAINT_WINDOW_TRANSFORMED;
            Rect bounds;
            if (viewport && !transformed) {
                bounds = viewport->mapToDeviceCoordinatesAligned(data.item->mapToScene(data.item->boundingRect()));
            }
            auto surface = data.item->surfaceItem();
            windows.push_back(Facet::Phase{
                data.item, RegionBridge::view(data.deviceRegion), RegionBridge::view(data.deviceOpaque), bounds,
                transformed, bool(data.mask & Scene::PAINT_WINDOW_TRANSLUCENT), view->shouldRenderItem(surface) || view->shouldRenderHole(surface),
                &data.deviceRegion, &data.deviceOpaque,
            });
        }
    }

    Facet::Pass pass() const
    {
        return {windows.constData(), size_t(windows.size()), [](Region *out, const Rect *parts, size_t count) {
            if (count < 2) {
                *out = count ? Region(*parts) : Region();
            } else {
                *out = Region::fromSortedRects(QList<Rect>(parts, parts + count));
            }
        }};
    }
};

Region WorkspaceScene::collectDamage()
{
    if (m_paintContext.mask & (PAINT_SCREEN_TRANSFORMED | PAINT_SCREEN_WITH_TRANSFORMED_WINDOWS)) {
        resetRepaintsHelper(m_overlayItem.get(), painted_delegate);
        m_paintContext.deviceDamage = painted_delegate->deviceRect();
        return m_paintContext.deviceDamage;
    }
    const Region layer = painted_delegate->layer()->deviceRepaints();
    PaintSource paint{painted_delegate};
    auto source = paint.source();
    PaintPass pass(m_paintContext.phase2Data, painted_delegate);
    m_paintContext.deviceDamage = RegionBridge::take<Region>(Facet::facet_damage(Facet::tree, source, paint.coordinates(), pass.pass(), overlayItem(),
                                                                               RegionBridge::view(layer), RegionBridge::view(m_paintContext.deviceDamage)));
    return m_paintContext.deviceDamage & painted_delegate->deviceRect();
}

void WorkspaceScene::postPaint()
{
    effects->postPaintScreen();

    painted_delegate = nullptr;
    painted_screen = nullptr;
    clearStackingOrder();
}

void WorkspaceScene::paint(const RenderTarget &renderTarget, const QPoint &deviceOffset, const Region &deviceRegion)
{
    RenderViewport viewport(painted_delegate->viewport(), painted_delegate->scale(), renderTarget, deviceOffset);
    auto &renderer = m_renderers[painted_delegate->renderDevice()];

    if (!renderer->beginFrame(renderTarget, viewport)) {
        return;
    }

    if (!effects->paintScreen(renderTarget, viewport, m_paintContext.mask, deviceRegion, painted_screen)) {
        return;
    }

    Q_EMIT frameRendered();
    renderer->endFrame();
}

// the function that'll be eventually called by paintScreen() above
bool WorkspaceScene::finalPaintScreen(const RenderTarget &renderTarget, const RenderViewport &viewport, int mask, const Region &deviceRegion, LogicalOutput *screen)
{
    if (mask & (PAINT_SCREEN_TRANSFORMED | PAINT_SCREEN_WITH_TRANSFORMED_WINDOWS)) {
        return paintGenericScreen(renderTarget, viewport, mask, screen);
    } else {
        return paintSimpleScreen(renderTarget, viewport, mask, deviceRegion);
    }
}

// The generic painting code that can handle even transformations.
// It simply paints bottom-to-top.
bool WorkspaceScene::paintGenericScreen(const RenderTarget &renderTarget, const RenderViewport &viewport, int, LogicalOutput *screen)
{
    auto &renderer = m_renderers[painted_delegate->renderDevice()];
    renderer->renderBackground(renderTarget, viewport, Region::infinite());

    for (const Phase2Data &paintData : std::as_const(m_paintContext.phase2Data)) {
        if (!paintWindow(renderTarget, viewport, paintData.item, paintData.mask, paintData.deviceRegion)) {
            return false;
        }
    }

    const Rect bounds = viewport.mapToDeviceCoordinates(m_overlayItem->mapToScene(m_overlayItem->boundingRect())).toRect();
    return renderer->renderItem(renderTarget, viewport, m_overlayItem.get(), PAINT_SCREEN_TRANSFORMED, bounds, WindowPaintData{}, [this](Item *item) {
        return !painted_delegate->shouldRenderItem(item);
    }, [this](Item *item) {
        return painted_delegate->shouldRenderHole(item);
    });
}

// The optimized case without any transformations at all.
// It can paint only the requested region and can use clipping
// to reduce painting and improve performance.
bool WorkspaceScene::paintSimpleScreen(const RenderTarget &renderTarget, const RenderViewport &viewport, int, const Region &deviceRegion)
{
    auto &renderer = m_renderers[painted_delegate->renderDevice()];

    PaintPass pass(m_paintContext.phase2Data, painted_delegate, &viewport);
    const auto visible = RegionBridge::take<Region>(Facet::facet_cull(pass.pass(), RegionBridge::view(deviceRegion), viewport.deviceRect()));

    renderer->renderBackground(renderTarget, viewport, visible);

    for (const Phase2Data &paintData : std::as_const(m_paintContext.phase2Data)) {
        if (!paintWindow(renderTarget, viewport, paintData.item, paintData.mask, paintData.deviceRegion)) {
            return false;
        }
    }

    const Rect bounds = viewport.mapToDeviceCoordinates(m_overlayItem->mapToScene(m_overlayItem->boundingRect())).toRect();
    const Region deviceRepaint = deviceRegion & bounds;
    if (!deviceRepaint.isEmpty()) {
        return renderer->renderItem(renderTarget, viewport, m_overlayItem.get(), PAINT_SCREEN_TRANSFORMED, deviceRepaint, WindowPaintData{}, [this](Item *item) {
            return !painted_delegate->shouldRenderItem(item);
        }, [this](Item *item) {
            return painted_delegate->shouldRenderHole(item);
        });
    } else {
        return true;
    }
}

void WorkspaceScene::createStackingOrder()
{
    QList<Item *> items = m_containerItem->sortedChildItems();
    for (Item *item : std::as_const(items)) {
        WindowItem *windowItem = static_cast<WindowItem *>(item);
        if (painted_delegate && painted_delegate->shouldHideWindow(windowItem->window())) {
            continue;
        }
        if (windowItem->isVisible()) {
            windowItem->window()->ref();
            stacking_order.append(windowItem);
        }
    }
}

void WorkspaceScene::clearStackingOrder()
{
    for (WindowItem *windowItem : std::as_const(stacking_order)) {
        windowItem->window()->unref();
    }
    stacking_order.clear();
}

bool WorkspaceScene::paintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, WindowItem *item, int mask, const Region &deviceRegion)
{
    if (deviceRegion.isEmpty()) { // completely clipped
        return true;
    }

    WindowPaintData data;
    return effects->paintWindow(renderTarget, viewport, item->effectWindow(), mask, deviceRegion, data);
}

// the function that'll be eventually called by paintWindow() above
bool WorkspaceScene::finalPaintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceRegion, WindowPaintData &data)
{
    return effects->drawWindow(renderTarget, viewport, w, mask, deviceRegion, data);
}

// will be eventually called from drawWindow()
bool WorkspaceScene::finalDrawWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceRegion, WindowPaintData &data)
{
    // TODO: Reconsider how the CrossFadeEffect captures the initial window contents to remove
    // null pointer delegate checks

    auto &renderer = m_renderers[painted_delegate ? painted_delegate->renderDevice() : Compositor::self()->primaryDevice()];
    return renderer->renderItem(renderTarget, viewport, w->windowItem(), mask, deviceRegion, data, [this](Item *item) {
        return painted_delegate && !painted_delegate->shouldRenderItem(item);
    }, [this](Item *item) {
        return painted_delegate && painted_delegate->shouldRenderHole(item);
    });
}

bool WorkspaceScene::animationsSupported() const
{
    return !Compositor::self()->primaryDevice()->eglDisplay()->isSoftwareRenderer();
}

void WorkspaceScene::setLayerDebugging(bool enable)
{
    if (m_layerDebugging == enable) {
        return;
    }
    m_layerDebugging = enable;
    for (const auto &[device, renderer] : m_renderers) {
        renderer->setLayerDebugging(enable);
    }
    addRepaintFull();
}

} // namespace

#include "moc_workspacescene.cpp"
