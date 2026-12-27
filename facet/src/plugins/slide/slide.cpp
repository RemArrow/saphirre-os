/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2007 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2008 Lucas Murray <lmurray@undefinedfire.com>
    SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

// own
#include "slide.h"
#include "core/output.h"
#include "core/renderviewport.h"
#include "effect/effecthandler.h"

// KConfigSkeleton
#include "slideconfig.h"

namespace KWin
{

SlideEffectScreen::SlideEffectScreen(SlideEffect *parent, LogicalOutput *screen)
    : m_parent(parent)
    , m_screen(screen)
    , m_slide(Facet::facet_desktop_slide_new(effects->animationTimeFactor()))
{
}

static Facet::SlideDesktops allDesktops()
{
    return {QPoint(effects->desktopGridWidth(), effects->desktopGridHeight()), effects->virtualScreenSize(), effects->optionRollOverDesktops()};
}

SlideEffect::SlideEffect()
{
    SlideConfig::instance(effects->config());
    reconfigure(ReconfigureAll);

    connect(effects, &EffectsHandler::desktopChanged,
            this, &SlideEffect::desktopChanged);
    connect(effects, &EffectsHandler::desktopChanging,
            this, &SlideEffect::desktopChanging);
    connect(effects, QOverload<>::of(&EffectsHandler::desktopChangingCancelled),
            this, &SlideEffect::desktopChangingCancelled);
    connect(effects, &EffectsHandler::windowAdded,
            this, &SlideEffect::windowAdded);
    connect(effects, &EffectsHandler::windowDeleted,
            this, &SlideEffect::windowDeleted);
    connect(effects, &EffectsHandler::desktopAdded,
            this, &SlideEffect::finishedSwitching);
    connect(effects, &EffectsHandler::desktopRemoved,
            this, &SlideEffect::finishedSwitching);
    connect(effects, &EffectsHandler::screenAdded,
            this, &SlideEffect::finishedSwitching);
    connect(effects, &EffectsHandler::screenRemoved, this, [this](LogicalOutput *screen) {
        m_slideEffectScreens.remove(screen);
        finishedSwitching();
    });
    connect(effects, &EffectsHandler::currentActivityAboutToChange, this, [this]() {
        m_switchingActivity = true;
    });
    connect(effects, &EffectsHandler::currentActivityChanged, this, [this]() {
        m_switchingActivity = false;
    });
}

SlideEffect::~SlideEffect()
{
    finishedSwitching();
}

SlideEffectScreen::~SlideEffectScreen()
{
    finishedSwitching();
}

bool SlideEffect::supported()
{
    return effects->animationsSupported();
}

void SlideEffect::reconfigure(ReconfigureFlags)
{
    SlideConfig::self()->read();

    for (SlideEffectScreen &slideScreen : m_slideEffectScreens) {
        slideScreen.reconfigure();
    }

    m_hGap = SlideConfig::horizontalGap();
    m_vGap = SlideConfig::verticalGap();
    m_slideBackground = SlideConfig::slideBackground();
}

void SlideEffectScreen::reconfigure()
{
    Facet::facet_desktop_slide_configure(m_slide, effects->animationTimeFactor());
}

void SlideEffect::prePaintScreen(ScreenPrePaintData &data)
{
    if (data.screen) {
        if (SlideEffectScreen *slideScreen = getSlideEffectScreen(data.screen)) {
            slideScreen->prePaintScreen(data);
        }
    }

    effects->prePaintScreen(data);
}

void SlideEffectScreen::prePaintScreen(ScreenPrePaintData &data)
{
    const auto all = allDesktops();
    const bool springs = Facet::facet_desktop_slide_way(m_slide) == Facet::SlideWay::Springs;
    Facet::facet_desktop_slide_frame(m_slide, springs ? m_clock.tick(data.view).count() : 0, all);
    if (!isActive()) {
        return;
    }

    const QList<VirtualDesktop *> desktops = effects->desktops();
    QVarLengthArray<QPoint, 20> places;
    for (VirtualDesktop *desktop : desktops) {
        places.append(effects->desktopGridCoords(desktop));
    }
    QVarLengthArray<bool, 20> inView(places.size(), false);
    Facet::facet_desktop_slide_in_view(m_slide, places.data(), inView.data(), places.size(), all.grid);
    m_visibleDesktops.clear();
    for (int i = 0; i < desktops.size(); ++i) {
        if (inView[i]) {
            m_visibleDesktops << desktops[i];
        }
    }

    data.mask |= Effect::PAINT_SCREEN_TRANSFORMED;
}

void SlideEffect::prePaintWindow(RenderView *view, EffectWindow *w, WindowPrePaintData &data)
{
    data.setTransformed();
    effects->prePaintWindow(view, w, data);
}

bool SlideEffect::paintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceGeometry, WindowPaintData &data)
{
    if (SlideEffectScreen *slideScreen = getSlideEffectScreen(w->screen())) {
        return slideScreen->paintWindow(renderTarget, viewport, w, mask, deviceGeometry, data);
    } else {
        return effects->paintWindow(renderTarget, viewport, w, mask, deviceGeometry, data);
    }
}

bool SlideEffectScreen::paintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceGeometry, WindowPaintData &data)
{
    const bool inView = std::ranges::any_of(std::as_const(m_visibleDesktops), [w](VirtualDesktop *desktop) {
        return w->isOnDesktop(desktop);
    });
    switch (Facet::facet_desktop_slide_window(m_slide, {w->isOnAllDesktops(), w->isDesktop(), w == m_movingWindow, inView}, m_parent->slideBackground())) {
    case Facet::SlidePaint::Nothing:
        return true;
    case Facet::SlidePaint::AsAlways:
        return effects->paintWindow(renderTarget, viewport, w, mask, deviceGeometry, data);
    case Facet::SlidePaint::WithDesktops:
        break;
    }

    const QPoint grid(effects->desktopGridWidth(), effects->desktopGridHeight());
    const QSize gap(m_parent->horizontalGap(), m_parent->verticalGap());
    const auto screens = effects->screens();

    for (VirtualDesktop *desktop : std::as_const(m_visibleDesktops)) {
        if (!w->isOnDesktop(desktop)) {
            continue;
        }
        const QPoint place = effects->desktopGridCoords(desktop);
        for (LogicalOutput *screen : screens) {
            const QPoint drawTranslation = Facet::facet_desktop_slide_shift(m_slide, place, grid, screen->geometry().size() + gap);
            data += drawTranslation;

            const Rect screenArea = screen->geometry();
            const Rect logicalDamage = screenArea.translated(drawTranslation).intersected(screenArea);

            if (!effects->paintWindow(
                    renderTarget, viewport, w, mask,
                    // Only paint the region that intersects the current screen and desktop.
                    deviceGeometry.intersected(viewport.mapToDeviceCoordinatesAligned(logicalDamage)),
                    data)) {
                return false;
            }

            // Undo the translation for the next screen. I know, it hurts me too.
            data += QPoint(-drawTranslation.x(), -drawTranslation.y());
        }
    }
    return true;
}

void SlideEffect::postPaintScreen()
{
    bool allInactive = true;
    for (SlideEffectScreen &slideScreen : m_slideEffectScreens) {
        slideScreen.postPaintScreen();
        if (slideScreen.isActive()) {
            allInactive = false;
        }
    }
    if (allInactive) {
        finishedSwitching();
    }

    effects->addRepaintFull();
    effects->postPaintScreen();
}

void SlideEffectScreen::postPaintScreen()
{
    if (Facet::facet_desktop_slide_has_arrived(m_slide)) {
        finishedSwitching();
    }
}

bool SlideEffectScreen::shouldElevate(const EffectWindow *w) const
{
    // Static docks(i.e. this effect doesn't slide docks) should be elevated
    // so they can properly animate themselves when an user enters or leaves
    // a virtual desktop with a window in fullscreen mode.
    return w->isDock();
}

/*
 * This function is called when the desktop changes, and AFTER the gesture is released.
 * Sets up animation to round off to the new current desktop.
 */
void SlideEffectScreen::startAnimation(const QPoint &from, VirtualDesktop *current, EffectWindow *movingWindow)
{
    if (!isActive()) {
        prepareSwitching();
    }

    m_movingWindow = movingWindow;
    Facet::facet_desktop_slide_go(m_slide, from, effects->desktopGridCoords(current), allDesktops());
    m_clock.reset();

    effects->addRepaint(m_screen->geometry());
}

void SlideEffectScreen::prepareSwitching()
{
    const auto windows = effects->stackingOrder();
    m_windowData.reserve(windows.count());

    for (EffectWindow *w : windows) {
        if (w->screen() != m_screen) {
            continue;
        }
        m_windowData[w] = WindowData{
            .visibilityRef = EffectWindowVisibleRef(w, EffectWindow::PAINT_DISABLED_BY_DESKTOP),
        };

        if (shouldElevate(w)) {
            effects->setElevatedWindow(w, true);
            m_elevatedWindows << w;
        }
    }
}

void SlideEffect::finishedSwitching()
{
    for (SlideEffectScreen &slideScreen : m_slideEffectScreens) {
        slideScreen.finishedSwitching();
    }
    m_slideEffectScreens.clear();
    const QList<EffectWindow *> windows = effects->stackingOrder();
    for (EffectWindow *w : windows) {
        w->setData(WindowForceBackgroundContrastRole, QVariant());
        w->setData(WindowForceBlurRole, QVariant());
    }
    effects->setActiveFullScreenEffect(nullptr);
}

void SlideEffectScreen::finishedSwitching()
{
    if (!isActive()) {
        return;
    }

    for (EffectWindow *w : std::as_const(m_elevatedWindows)) {
        effects->setElevatedWindow(w, false);
    }
    m_elevatedWindows.clear();

    m_windowData.clear();
    m_movingWindow = nullptr;
    Facet::facet_desktop_slide_stop(m_slide);
}

void SlideEffect::desktopChanged(VirtualDesktop *old, VirtualDesktop *current, EffectWindow *with, LogicalOutput *screen)
{
    if (m_switchingActivity || (effects->hasActiveFullScreenEffect() && effects->activeFullScreenEffect() != this)) {
        return;
    }
    if (!isActive()) {
        const QList<EffectWindow *> windows = effects->stackingOrder();
        for (EffectWindow *w : windows) {
            w->setData(WindowForceBackgroundContrastRole, QVariant(true));
            w->setData(WindowForceBlurRole, QVariant(true));
        }
    }

    auto slideScreenResult = m_slideEffectScreens.tryEmplace(screen, this, screen);
    slideScreenResult.iterator->desktopChanged(old, current, with);
    effects->setActiveFullScreenEffect(this);
}

void SlideEffectScreen::desktopChanged(VirtualDesktop *old, VirtualDesktop *current, EffectWindow *with)
{
    // The old one only matters if nothing slides yet.
    startAnimation(isActive() ? QPoint() : effects->desktopGridCoords(old), current, with);
}

void SlideEffect::desktopChanging(VirtualDesktop *old, QPointF desktopOffset, EffectWindow *with, LogicalOutput *output)
{
    if (effects->hasActiveFullScreenEffect() && effects->activeFullScreenEffect() != this) {
        return;
    }
    if (!isActive()) {
        const QList<EffectWindow *> windows = effects->stackingOrder();
        for (EffectWindow *w : windows) {
            w->setData(WindowForceBackgroundContrastRole, QVariant(true));
            w->setData(WindowForceBlurRole, QVariant(true));
        }
    }

    auto slideScreenResult = m_slideEffectScreens.tryEmplace(output, this, output);
    slideScreenResult.iterator->desktopChanging(old, desktopOffset, with);
    effects->setActiveFullScreenEffect(this);
}

void SlideEffectScreen::desktopChanging(VirtualDesktop *old, QPointF desktopOffset, EffectWindow *with)
{
    if (!isActive()) {
        prepareSwitching();
    }

    m_movingWindow = with;
    Facet::facet_desktop_slide_hold(m_slide, effects->desktopGridCoords(old), desktopOffset, allDesktops());

    effects->addRepaint(m_screen->geometry());
}

void SlideEffect::desktopChangingCancelled()
{
    // If the fingers have been lifted and the current desktop didn't change, start animation
    // to move back to the original virtual desktop.
    if (effects->activeFullScreenEffect() == this) {
        for (SlideEffectScreen &slideScreen : m_slideEffectScreens) {
            slideScreen.desktopChangingCancelled();
        }
    }
}

void SlideEffectScreen::desktopChangingCancelled()
{
    if (Facet::facet_desktop_slide_way(m_slide) == Facet::SlideWay::Held) {
        startAnimation(QPoint(), effects->currentDesktop(m_screen), nullptr);
    }
}

void SlideEffect::windowAdded(EffectWindow *w)
{
    if (SlideEffectScreen *slideScreen = getSlideEffectScreen(w->screen())) {
        slideScreen->windowAdded(w);
    }
    if (isActive()) {
        w->setData(WindowForceBackgroundContrastRole, QVariant(true));
        w->setData(WindowForceBlurRole, QVariant(true));
    }
}

void SlideEffectScreen::windowAdded(EffectWindow *w)
{
    if (!isActive()) {
        return;
    }
    if (shouldElevate(w)) {
        effects->setElevatedWindow(w, true);
        m_elevatedWindows << w;
    }

    m_windowData[w] = WindowData{
        .visibilityRef = EffectWindowVisibleRef(w, EffectWindow::PAINT_DISABLED_BY_DESKTOP),
    };
}

void SlideEffect::windowDeleted(EffectWindow *w)
{
    // It's necessary to delete it in all screens, because the window may have changed screens since it was added. This happens e.g. with the desktop change OSD
    // window if the slide effect is triggered on both screens consecutively: the window is added on the first screen and deleted on the second screen.
    for (SlideEffectScreen &slideScreen : m_slideEffectScreens) {
        slideScreen.windowDeleted(w);
    }
}

void SlideEffectScreen::windowDeleted(EffectWindow *w)
{
    if (!isActive()) {
        return;
    }
    if (w == m_movingWindow) {
        m_movingWindow = nullptr;
    }
    m_elevatedWindows.removeAll(w);
    m_windowData.remove(w);
}

SlideEffectScreen *SlideEffect::getSlideEffectScreen(LogicalOutput *screen)
{
    auto it = m_slideEffectScreens.find(screen);
    if (it == m_slideEffectScreens.end()) {
        return nullptr;
    }
    return &(*it);
}

} // namespace KWin

#include "moc_slide.cpp"
