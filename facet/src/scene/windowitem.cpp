/*
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "scene/windowitem.h"
#include "effect/effecthandler.h"
#include "internalwindow.h"
#include "scene/decorationitem.h"
#include "scene/shadowitem.h"
#include "scene/surfaceitem_internal.h"
#include "scene/surfaceitem_wayland.h"
#include "virtualdesktops.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"
#if KWIN_BUILD_X11
#include "x11window.h"
#endif

#include <KDecoration3/Decoration>

#include "facet/surface.h"

namespace KWin
{

WindowItem::WindowItem(Window *window, Item *parent)
    : Item(parent)
    , m_windowContainer(std::make_unique<Item>(this))
    , m_window(window)
{
    connect(window, &Window::decorationChanged, this, &WindowItem::updateDecorationItem);
    updateDecorationItem();

    connect(window, &Window::shadowChanged, this, &WindowItem::updateShadowItem);
    updateShadowItem();

    connect(window, &Window::frameGeometryChanged, this, &WindowItem::updateGeometry);
    updateGeometry();

    if (!window->readyForPainting()) {
        connect(window, &Window::readyForPaintingChanged, this, &WindowItem::updateVisibility);
    }
    connect(window, &Window::lockScreenOverlayChanged, this, &WindowItem::updateVisibility);
    connect(window, &Window::minimizedChanged, this, &WindowItem::updateVisibility);
    connect(window, &Window::hiddenChanged, this, &WindowItem::updateVisibility);
    connect(window, &Window::hiddenByShowDesktopChanged, this, &WindowItem::updateVisibility);
    connect(window, &Window::activitiesChanged, this, &WindowItem::updateVisibility);
    connect(window, &Window::desktopsChanged, this, &WindowItem::updateVisibility);
    connect(window, &Window::offscreenRenderingChanged, this, &WindowItem::updateVisibility);
    connect(window, &Window::interactiveMoveResizeFinished, this, &WindowItem::updateVisibility);
    connect(window, &Window::outputChanged, this, &WindowItem::updateVisibility);
    connect(waylandServer(), &WaylandServer::lockStateChanged, this, &WindowItem::updateVisibility);
    connect(workspace(), &Workspace::currentActivityChanged, this, &WindowItem::updateVisibility);
    connect(workspace(), &Workspace::currentDesktopChanged, this, &WindowItem::updateVisibility);
    connect(workspace(), &Workspace::dpmsStateChanged, this, &WindowItem::updateVisibility);
    updateVisibility();

    connect(window, &Window::opacityChanged, this, &WindowItem::updateOpacity);
    connect(window, &Window::opacityChanged, this, &WindowItem::markDamaged);
    updateOpacity();

    connect(window, &Window::stackingOrderChanged, this, &WindowItem::updateStackingOrder);
    updateStackingOrder();

    connect(window, &Window::closed, this, &WindowItem::freeze);

    m_effectWindow = std::make_unique<EffectWindow>(this);
}

WindowItem::~WindowItem()
{
}

SurfaceItem *WindowItem::surfaceItem() const
{
    return m_surfaceItem.get();
}

DecorationItem *WindowItem::decorationItem() const
{
    return m_decorationItem.get();
}

ShadowItem *WindowItem::shadowItem() const
{
    return m_shadowItem.get();
}

Window *WindowItem::window() const
{
    return m_window;
}

EffectWindow *WindowItem::effectWindow() const
{
    return m_effectWindow.get();
}

Item *WindowItem::windowContainer() const
{
    return m_windowContainer.get();
}

static void forceVisible(int reason, int change, int &hidden, int &desktop, int &minimize, int &activity)
{
    int counts[] = {hidden, desktop, minimize, activity};
    Facet::facet_window_force(counts, reason, change);
    std::tie(hidden, desktop, minimize, activity) = std::tuple(counts[0], counts[1], counts[2], counts[3]);
}

void WindowItem::refVisible(int reason)
{
    forceVisible(reason, 1, m_forceVisibleByHiddenCount, m_forceVisibleByDesktopCount, m_forceVisibleByMinimizeCount, m_forceVisibleByActivityCount);
    updateVisibility();
}

void WindowItem::unrefVisible(int reason)
{
    forceVisible(reason, -1, m_forceVisibleByHiddenCount, m_forceVisibleByDesktopCount, m_forceVisibleByMinimizeCount, m_forceVisibleByActivityCount);
    updateVisibility();
}

void WindowItem::elevate()
{
    // Not ideal, but it's also highly unlikely that there are more than 1000 windows. The
    // elevation constantly increases so it's possible to force specific stacking order. It
    // can potentially overflow, but it's unlikely to happen because windows are elevated
    // rarely.
    static int elevation = 1000;

    m_elevation = elevation++;
    updateStackingOrder();
}

void WindowItem::deelevate()
{
    m_elevation.reset();
    updateStackingOrder();
}

bool WindowItem::computeVisibility() const
{
    return Facet::facet_window_visible({
        .ready = m_window->readyForPainting(),
        .locked = waylandServer()->isScreenLocked(),
        .lockScreen = m_window->isLockScreen(),
        .inputMethod = m_window->isInputMethod(),
        .lockOverlay = m_window->isLockScreenOverlay(),
        .interactive = m_window->isInteractiveResize() || m_window->isInteractiveMove(),
        .hidden = m_window->isHidden() || m_window->isHiddenByShowDesktop(),
        .desktop = m_window->isOnCurrentDesktop(),
        .minimized = m_window->isMinimized(),
        .activity = m_window->isOnCurrentActivity(),
        .forced = {m_forceVisibleByHiddenCount, m_forceVisibleByDesktopCount, m_forceVisibleByMinimizeCount, m_forceVisibleByActivityCount},
    });
}

void WindowItem::updateVisibility()
{
    const bool visible = computeVisibility();
    setVisible(visible);

    if (m_window->readyForPainting()) {
        const bool dpmsOff = workspace()->dpmsState() != Workspace::DpmsState::On;
        m_window->setSuspended(Facet::facet_window_suspend(visible, dpmsOff, m_window->isOffscreenRendering()));
    }
}

void WindowItem::updateGeometry()
{
    setPosition(m_window->pos());
    m_windowContainer->setSize(m_window->frameGeometry().size());
}

void WindowItem::addSurfaceItemDamageConnects(Item *item)
{
    auto surfaceItem = static_cast<SurfaceItem *>(item);
    connect(surfaceItem, &SurfaceItem::damaged, this, &WindowItem::markDamaged);
    connect(surfaceItem, &SurfaceItem::childAdded, this, &WindowItem::addSurfaceItemDamageConnects);
    connect(surfaceItem, &SurfaceItem::childRemoved, this, &WindowItem::markDamaged);
    connect(surfaceItem, &SurfaceItem::visibleChanged, this, &WindowItem::markDamaged);
    const auto childItems = item->childItems();
    for (const auto &child : childItems) {
        addSurfaceItemDamageConnects(child);
    }
}

void WindowItem::updateSurfaceItem(std::unique_ptr<SurfaceItem> &&surfaceItem)
{
    m_surfaceItem = std::move(surfaceItem);

    if (m_surfaceItem) {
        connect(m_window, &Window::bufferGeometryChanged, this, &WindowItem::updateSurfacePosition);
        connect(m_window, &Window::frameGeometryChanged, this, &WindowItem::updateSurfacePosition);
        connect(m_window, &Window::borderRadiusChanged, this, &WindowItem::updateBorderRadius);
        addSurfaceItemDamageConnects(m_surfaceItem.get());

        updateSurfacePosition();
        updateBorderRadius();
    } else {
        disconnect(m_window, &Window::bufferGeometryChanged, this, &WindowItem::updateSurfacePosition);
        disconnect(m_window, &Window::frameGeometryChanged, this, &WindowItem::updateSurfacePosition);
        disconnect(m_window, &Window::borderRadiusChanged, this, &WindowItem::updateBorderRadius);
    }
}

void WindowItem::updateSurfacePosition()
{
    const RectF bufferGeometry = m_window->bufferGeometry();
    const RectF frameGeometry = m_window->frameGeometry();

    m_surfaceItem->setPosition(Facet::facet_surface_position(bufferGeometry.topLeft(), frameGeometry.topLeft()));
}

void WindowItem::updateBorderRadius()
{
    m_windowContainer->setBorderRadius(m_window->borderRadius());
}

void WindowItem::updateShadowItem()
{
    Shadow *shadow = m_window->shadow();
    if (shadow) {
        if (!m_shadowItem || m_shadowItem->shadow() != shadow) {
            m_shadowItem = std::make_unique<ShadowItem>(shadow, m_window, this);
        }
        m_shadowItem->stackBefore(m_windowContainer.get());
        markDamaged();
    } else {
        m_shadowItem.reset();
    }
}

void WindowItem::updateDecorationItem()
{
    if (m_window->isDeleted()) {
        return;
    }
    if (m_window->decoration()) {
        m_decorationItem = std::make_unique<DecorationItem>(m_window->decoration(), m_window, m_windowContainer.get());
        if (m_surfaceItem) {
            m_decorationItem->stackBefore(m_surfaceItem.get());
        }
        connect(m_window->decoration(), &KDecoration3::Decoration::damaged, this, &WindowItem::markDamaged);
        markDamaged();
    } else {
        m_decorationItem.reset();
    }
}

void WindowItem::updateOpacity()
{
    setOpacity(m_window->opacity());
}

void WindowItem::updateStackingOrder()
{
    setZ(m_elevation.value_or(m_window->stackingOrder()));
}

void WindowItem::markDamaged()
{
    Q_EMIT m_window->damaged(m_window);
}

void WindowItem::freeze()
{
    if (m_surfaceItem) {
        m_surfaceItem->freeze();
    }
}

#if KWIN_BUILD_X11
WindowItemX11::WindowItemX11(X11Window *window, Item *parent)
    : WindowItem(window, parent)
{
    initialize();

    // Xwayland windows and Wayland surfaces are associated asynchronously.
    connect(window, &Window::surfaceChanged, this, &WindowItemX11::initialize);
}

void WindowItemX11::initialize()
{
    if (!window()->surface()) {
        updateSurfaceItem(nullptr);
    } else {
        updateSurfaceItem(std::make_unique<SurfaceItemXwayland>(static_cast<X11Window *>(window()), m_windowContainer.get()));
    }
}
#endif

WindowItemWayland::WindowItemWayland(Window *window, Item *parent)
    : WindowItem(window, parent)
{
    updateSurfaceItem(std::make_unique<SurfaceItemWayland>(window->surface(), m_windowContainer.get()));
}

WindowItemInternal::WindowItemInternal(InternalWindow *window, Item *parent)
    : WindowItem(window, parent)
{
    updateSurfaceItem(std::make_unique<SurfaceItemInternal>(window, m_windowContainer.get()));
}

} // namespace KWin

#include "moc_windowitem.cpp"
