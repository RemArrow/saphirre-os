/*
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "plugins/slidingnotifications/slidingnotifications.h"
#include "core/renderviewport.h"
#include "effect/effecthandler.h"
#include "scene/windowitem.h"
#include "wayland/surface.h"
#include "window.h"

using namespace std::chrono_literals;

namespace KWin
{

static RectF panelGeometry(const EffectWindow *window)
{
    // The layer-shell protocol has no concept of window geometry, but for the animation
    // purposes, we want to know the actual bounds of the panel. Use the input shape instead.
    if (window->surface()) {
        return window->surface()->input().boundingRect().translated(window->window()->mapFromLocal(QPointF(0, 0)));
    } else {
        return window->frameGeometry();
    }
}

static QPointF slideOffset(const EffectWindow *notification)
{
    std::vector<Facet::Obstacle> obstacles;
    for (const auto stack = effects->stackingOrder(); const EffectWindow *window : stack) {
        if (window->isHidden()) {
            continue;
        }
        if (window->isNotification() || window->isCriticalNotification()) {
            obstacles.push_back({window->frameGeometry(), false});
        } else if (window->isDock()) {
            obstacles.push_back({panelGeometry(window), true});
        }
    }
    return Facet::facet_notice_way_out(notification->frameGeometry(), notification->screen()->geometryF(), obstacles.data(), obstacles.size());
}

// How slowly notifications move at the moment, or 0 if they don't
static double pace()
{
    return effects->hasActiveFullScreenEffect() ? 0 : Facet::facet_notice_pace(effects->animationTimeFactor());
}

NotificationAnimation::NotificationAnimation(EffectWindow *window)
    : window(window)
    , effect(window->windowItem())
    , deletedRef(window)
{
    window->setData(WindowForceBlurRole, true);
}

NotificationAnimation::~NotificationAnimation()
{
    window->setData(WindowForceBlurRole, QVariant());
}

void NotificationAnimation::advance(RenderView *view)
{
    const auto slide = notice.isSliding ? slideClock.tick(view) : 0ms;
    const auto way = notice.makesWay ? wayClock.tick(view) : 0ms;
    Facet::facet_notice_advance(notice, slide.count(), way.count());
}

RectF NotificationAnimation::dirtyArea() const
{
    return Facet::facet_notice_damage(notice, window->expandedGeometry(), window->pos(), window->screen()->geometryF());
}

SlidingNotificationsEffect::SlidingNotificationsEffect()
{
    connect(effects, &EffectsHandler::windowAdded, this, &SlidingNotificationsEffect::onWindowAdded);
    connect(effects, &EffectsHandler::windowClosed, this, &SlidingNotificationsEffect::onWindowClosed);
}

bool SlidingNotificationsEffect::isActive() const
{
    return !m_animations.empty();
}

int SlidingNotificationsEffect::requestedEffectChainPosition() const
{
    return 40;
}

bool SlidingNotificationsEffect::blocksDirectScanout() const
{
    return false;
}

void SlidingNotificationsEffect::prePaintWindow(RenderView *view, EffectWindow *window, WindowPrePaintData &data)
{
    if (auto it = m_animations.find(window); it != m_animations.end()) {
        auto &[window, animation] = *it;

        data.setTransformed();
        animation->advance(view);
    }

    effects->prePaintWindow(view, window, data);
}

bool SlidingNotificationsEffect::paintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *window, int mask, const Region &deviceGeometry, WindowPaintData &data)
{
    const auto it = m_animations.find(window);
    if (it == m_animations.end()) {
        return effects->paintWindow(renderTarget, viewport, window, mask, deviceGeometry, data);
    }

    const Facet::Notice &notice = it->second->notice;
    Region clipped = deviceGeometry;
    if (notice.isSliding) {
        clipped &= viewport.mapToDeviceCoordinates(window->screen()->geometryF()).rounded();
    }
    const auto [slide, way, opacity] = Facet::facet_notice_shown(notice, window->pos());
    data += slide;
    data += way;
    data.multiplyOpacity(opacity);

    return effects->paintWindow(renderTarget, viewport, window, mask, clipped, data);
}

void SlidingNotificationsEffect::postPaintScreen()
{
    std::erase_if(m_animations, [](const auto &it) {
        const auto &[window, animation] = it;
        return Facet::facet_notice_finished(animation->notice);
    });

    for (const auto &[window, animation] : m_animations) {
        window->addLayerRepaint(animation->dirtyArea());
    }

    effects->postPaintScreen();
}

bool SlidingNotificationsEffect::supported()
{
    return effects->animationsSupported();
}

static bool isNotice(const EffectWindow *window)
{
    return window->isNotification() || window->isCriticalNotification();
}

NotificationAnimation &SlidingNotificationsEffect::animate(EffectWindow *window)
{
    auto &animation = m_animations[window];
    if (!animation) {
        animation = std::make_unique<NotificationAnimation>(window);
    }
    return *animation;
}

void SlidingNotificationsEffect::onWindowAdded(EffectWindow *window)
{
    if (!isNotice(window)) {
        return;
    }
    connect(window, &EffectWindow::windowFrameGeometryChanged, this, &SlidingNotificationsEffect::onWindowFrameGeometryChanged);

    if (const double slowly = pace()) {
        window->setData(WindowAddedGrabRole, QVariant::fromValue(static_cast<void *>(this)));
        NotificationAnimation &animation = animate(window);
        Facet::facet_notice_appear(animation.notice, slideOffset(window), slowly);
        animation.slideClock.reset();
        window->addLayerRepaint(animation.dirtyArea());
    }
}

void SlidingNotificationsEffect::onWindowClosed(EffectWindow *window)
{
    if (const double slowly = isNotice(window) ? pace() : 0) {
        window->setData(WindowClosedGrabRole, QVariant::fromValue(static_cast<void *>(this)));
        NotificationAnimation &animation = animate(window);
        Facet::facet_notice_leave(animation.notice, slideOffset(window), slowly);
        window->addLayerRepaint(animation.dirtyArea());
    }
}

void SlidingNotificationsEffect::onWindowFrameGeometryChanged(EffectWindow *window, const RectF &oldGeometry)
{
    const double slowly = pace();
    if (slowly && Facet::facet_notice_makes_way(oldGeometry, window->frameGeometry(), m_animations.contains(window))) {
        NotificationAnimation &animation = animate(window);
        Facet::facet_notice_make_way(animation.notice, oldGeometry.topLeft(), window->pos(), slowly);
        window->addLayerRepaint(animation.dirtyArea());
    }
}

}
