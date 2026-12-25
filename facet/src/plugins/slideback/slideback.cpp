/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2009 Michael Zanetti <michael_zanetti@gmx.net>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "facet/slideback.h"
#include "slideback.h"
#include "core/renderviewport.h"
#include "effect/effecthandler.h"

namespace KWin
{

SlideBackEffect::SlideBackEffect()
{
    m_tabboxActive = 0;
    m_justMapped = m_upmostWindow = nullptr;
    connect(effects, &EffectsHandler::windowAdded, this, &SlideBackEffect::slotWindowAdded);
    connect(effects, &EffectsHandler::windowDeleted, this, &SlideBackEffect::slotWindowDeleted);
    connect(effects, &EffectsHandler::tabBoxAdded, this, &SlideBackEffect::slotTabBoxAdded);
    connect(effects, &EffectsHandler::stackingOrderChanged, this, &SlideBackEffect::slotStackingOrderChanged);
    connect(effects, &EffectsHandler::tabBoxClosed, this, &SlideBackEffect::slotTabBoxClosed);

    const auto windows = effects->stackingOrder();
    for (EffectWindow *window : windows) {
        slotWindowAdded(window);
    }
}

void SlideBackEffect::slotStackingOrderChanged()
{
    if (effects->activeFullScreenEffect() || m_tabboxActive) {
        oldStackingOrder = effects->stackingOrder();
        usableOldStackingOrder = usableWindows(oldStackingOrder);
        return;
    }

    QList<EffectWindow *> newStackingOrder = effects->stackingOrder(),
                          usableNewStackingOrder = usableWindows(newStackingOrder);
    if (usableNewStackingOrder == usableOldStackingOrder || usableNewStackingOrder.isEmpty()) {
        oldStackingOrder = newStackingOrder;
        usableOldStackingOrder = usableNewStackingOrder;
        return;
    }

    m_upmostWindow = usableNewStackingOrder.last();

    if (m_upmostWindow == m_justMapped) { // a window was added, got on top, stacking changed. Nothing impressive
        m_justMapped = nullptr;
    } else if (!usableOldStackingOrder.isEmpty() && m_upmostWindow != usableOldStackingOrder.last()) {
        windowRaised(m_upmostWindow);
    }

    oldStackingOrder = newStackingOrder;
    usableOldStackingOrder = usableNewStackingOrder;
}

void SlideBackEffect::windowRaised(EffectWindow *w)
{
    const auto index = oldStackingOrder.indexOf(w);
    const auto above = index < 0 ? QList<EffectWindow *>() : oldStackingOrder.sliced(index + 1);
    const Rect group = getModalGroupGeometry(w);
    const bool here = w->isOnCurrentDesktop() && w->isOnCurrentActivity();
    QList<Facet::SlideWindow> windows;
    for (auto *other : std::as_const(elevatedList)) {
        windows.append({other->frameGeometry(), {}, false, false, false, Facet::SlideAction::Raise});
    }
    const auto first = windows.size();
    for (auto *other : above) {
        const bool eligible = here && isWindowUsable(other) && other->isOnCurrentDesktop() && other->isOnCurrentActivity();
        windows.append({other->frameGeometry(), other->frameGeometry().toRect(), eligible, other->isDock(), other->keepAbove()});
    }
    Facet::facet_slide_cover(group, w->frameGeometry(), windows.data(), windows.size(), first, false);
    for (qsizetype i = 0; i < above.size(); ++i) {
        auto *other = above[i];
        const auto &window = windows.at(first + i);
        if (window.action != Facet::SlideAction::Leave) {
            effects->setElevatedWindow(other, true);
            elevatedList.append(other);
        }
        if (window.action == Facet::SlideAction::Slide) {
            const auto target = getSlideDestination(group, window.at);
            motionManager.manage(other);
            motionManager.moveWindow(other, target);
            destinationList.insert(other, target);
            coveringWindows.append(other);
        }
        if (window.extra) {
            effects->setElevatedWindow(other, true);
            elevatedList.append(other);
        }
    }
    // If a window is minimized it could happen that the panels stay elevated without any windows sliding.
    // clear all elevation settings
    if (!motionManager.managingWindows()) {
        for (EffectWindow *tmp : std::as_const(elevatedList)) {
            effects->setElevatedWindow(tmp, false);
        }
    }
}

QRect SlideBackEffect::getSlideDestination(const QRect &windowUnderGeometry, const QRect &windowOverGeometry)
{
    return Facet::facet_slide_destination(windowUnderGeometry, windowOverGeometry);
}

void SlideBackEffect::prePaintScreen(ScreenPrePaintData &data)
{
    const int time = clock.tick(data.view).count();

    if (motionManager.managingWindows()) {
        motionManager.calculate(time);
        data.mask |= Effect::PAINT_SCREEN_WITH_TRANSFORMED_WINDOWS;
    }

    const QList<EffectWindow *> windows = effects->stackingOrder();
    for (auto *w : windows) {
        w->setData(WindowForceBlurRole, QVariant(true));
    }

    effects->prePaintScreen(data);
}

void SlideBackEffect::postPaintScreen()
{
    const auto managedWindows = motionManager.managedWindows();
    for (EffectWindow *w : managedWindows) {
        if (destinationList.contains(w)) {
            if (!motionManager.isWindowMoving(w)) { // has window reached its destination?
                // If we are still intersecting with the upmostWindow it is moving. slide to somewhere else
                // restore the stacking order of all windows not intersecting any more except panels
                if (coveringWindows.contains(w)) {
                    // Applying the decisions can remove entries from the original list.
                    const auto elevated = elevatedList;
                    const Rect group = m_upmostWindow ? getModalGroupGeometry(m_upmostWindow) : QRect();
                    const RectF active = m_upmostWindow ? m_upmostWindow->frameGeometry() : RectF();
                    QList<Facet::SlideWindow> windows;
                    for (auto *other : elevated) {
                        const Rect at = motionManager.isManaging(other) ? Rect(motionManager.transformedGeometry(other).toAlignedRect()) : other->frameGeometry().toRect();
                        windows.append({other->frameGeometry(), at, false, other->isDock(), other->keepAbove()});
                    }
                    Facet::facet_slide_cover(group, active, windows.data(), windows.size(), 0, true);
                    for (qsizetype i = 0; i < elevated.size(); ++i) {
                        auto *other = elevated[i];
                        if (windows[i].action == Facet::SlideAction::Slide) {
                            const auto target = getSlideDestination(group, windows[i].at);
                            motionManager.manage(other);
                            motionManager.moveWindow(other, target);
                            destinationList[other] = target;
                        } else if (windows[i].action == Facet::SlideAction::Lower) {
                            effects->setElevatedWindow(other, false);
                            elevatedList.removeAll(other);
                        }
                    }
                } else {
                    // Move the window back where it belongs
                    motionManager.moveWindow(w, w->frameGeometry().toRect());
                    destinationList.remove(w);
                }
            }
        } else {
            // is window back at its original position?
            if (!motionManager.isWindowMoving(w)) {
                motionManager.unmanage(w);
                effects->addRepaintFull();
            }
        }
        if (coveringWindows.contains(w)) {
            // It could happen that there is no aciveWindow() here if the user clicks the close-button on an inactive window.
            // Just skip... the window will be removed in windowDeleted() later
            if (m_upmostWindow && !intersects(m_upmostWindow, motionManager.transformedGeometry(w).toAlignedRect())) {
                coveringWindows.removeAll(w);
                if (coveringWindows.isEmpty()) {
                    // Restore correct stacking order
                    for (EffectWindow *tmp : std::as_const(elevatedList)) {
                        effects->setElevatedWindow(tmp, false);
                    }
                    elevatedList.clear();
                }
            }
        }
    }

    if (motionManager.areWindowsMoving()) {
        effects->addRepaintFull();
    }

    for (auto &w : effects->stackingOrder()) {
        w->setData(WindowForceBlurRole, QVariant());
    }

    if (!isActive()) {
        clock.reset();
    }

    effects->postPaintScreen();
}

void SlideBackEffect::prePaintWindow(RenderView *view, EffectWindow *w, WindowPrePaintData &data)
{
    if (motionManager.isManaging(w)) {
        data.setTransformed();
    }

    effects->prePaintWindow(view, w, data);
}

bool SlideBackEffect::paintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceGeometry, WindowPaintData &data)
{
    if (motionManager.isManaging(w)) {
        motionManager.apply(w, data);
    }
    Region effectiveRegion = deviceGeometry;
    for (const Region &r : std::as_const(clippedRegions)) {
        effectiveRegion = effectiveRegion.intersected(viewport.mapToDeviceCoordinatesAligned(r));
    }
    clippedRegions.clear();
    return effects->paintWindow(renderTarget, viewport, w, mask, effectiveRegion, data);
}

void SlideBackEffect::slotWindowDeleted(EffectWindow *w)
{
    if (w == m_upmostWindow) {
        m_upmostWindow = nullptr;
    }
    if (w == m_justMapped) {
        m_justMapped = nullptr;
    }
    usableOldStackingOrder.removeAll(w);
    oldStackingOrder.removeAll(w);
    coveringWindows.removeAll(w);
    destinationList.remove(w);
    elevatedList.removeAll(w);
    if (motionManager.isManaging(w)) {
        motionManager.unmanage(w);
    }
}

void SlideBackEffect::slotWindowAdded(EffectWindow *w)
{
    m_justMapped = w;

    connect(w, &EffectWindow::minimizedChanged, this, [this, w]() {
        if (!w->isMinimized()) {
            slotWindowUnminimized(w);
        }
    });
}

void SlideBackEffect::slotWindowUnminimized(EffectWindow *w)
{
    // SlideBack should not be triggered on an unminimized window. For this we need to store the last unminimized window.
    m_justMapped = w;
    // the stackingOrderChanged() signal came before the window turned an effect window
    // usually this is no problem as the change shall not be caught anyway, but
    // the window may have changed its stack position, bug #353745
    slotStackingOrderChanged();
}

void SlideBackEffect::slotTabBoxAdded()
{
    ++m_tabboxActive;
}

void SlideBackEffect::slotTabBoxClosed()
{
    m_tabboxActive = std::max(m_tabboxActive - 1, 0);
}

bool SlideBackEffect::isWindowUsable(EffectWindow *w)
{
    return w && Facet::facet_slide_usable(w->isNormalWindow(), w->isDialog(), w->keepAbove(), w->isDeleted(), w->isMinimized());
}

bool SlideBackEffect::intersects(EffectWindow *windowUnder, const QRect &windowOverGeometry)
{
    QRect windowUnderGeometry = getModalGroupGeometry(windowUnder);
    return windowUnderGeometry.intersects(windowOverGeometry);
}

QList<EffectWindow *> SlideBackEffect::usableWindows(const QList<EffectWindow *> &allWindows)
{
    QList<EffectWindow *> retList;
    auto isWindowVisible = [](const EffectWindow *window) {
        return window && effects->virtualScreenGeometry().intersects(window->frameGeometry().toAlignedRect());
    };
    for (EffectWindow *tmp : std::as_const(allWindows)) {
        if (isWindowUsable(tmp) && isWindowVisible(tmp)) {
            retList.append(tmp);
        }
    }
    return retList;
}

QRect SlideBackEffect::getModalGroupGeometry(EffectWindow *w)
{
    QRect group;
    QList<EffectWindow *> pending{w};
    QSet<EffectWindow *> seen;
    while (!pending.isEmpty()) {
        auto *window = pending.takeLast();
        if (!seen.contains(window)) {
            seen.insert(window);
            group = group.united(window->frameGeometry().toRect());
            if (window->isModal()) {
                pending.append(window->mainWindows());
            }
        }
    }
    return group;
}

bool SlideBackEffect::isActive() const
{
    return motionManager.managingWindows();
}

} // Namespace

#include "moc_slideback.cpp"
