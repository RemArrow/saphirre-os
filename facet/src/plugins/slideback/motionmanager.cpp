/*
    SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
    SPDX-FileCopyrightText: 2010, 2011 Martin Gräßlin <mgraesslin@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "facet/slideback.h"
#include "plugins/slideback/motionmanager.h"

namespace KWin
{

static_assert(std::is_standard_layout_v<Motion<QPointF>> && sizeof(Motion<QPointF>) == 10 * sizeof(double));
static_assert(std::is_standard_layout_v<Motion<double>> && sizeof(Motion<double>) == 6 * sizeof(double));

template<>
void Motion<double>::calculate(int time)
{
    Facet::facet_slide_scalar(*this, time);
}

template<>
void Motion<QPointF>::calculate(int time)
{
    Facet::facet_slide_advance(*this, time);
}

/***************************************************************
 Motion1D
***************************************************************/

Motion1D::Motion1D(double initial, double strength, double smoothness)
    : Motion<double>(initial, strength, smoothness)
{
}

Motion1D::Motion1D(const Motion1D &other)
    : Motion<double>(other)
{
}

Motion1D::~Motion1D()
{
}

/***************************************************************
 Motion2D
***************************************************************/

Motion2D::Motion2D(QPointF initial, double strength, double smoothness)
    : Motion<QPointF>(initial, strength, smoothness)
{
}

Motion2D::Motion2D(const Motion2D &other)
    : Motion<QPointF>(other)
{
}

Motion2D::~Motion2D()
{
}

/***************************************************************
 WindowMotionManager
***************************************************************/

WindowMotionManager::WindowMotionManager(bool useGlobalAnimationModifier)
    : m_useGlobalAnimationModifier(useGlobalAnimationModifier)

{
    // TODO: Allow developer to modify motion attributes
} // TODO: What happens when the window moves by an external force?

WindowMotionManager::~WindowMotionManager()
{
}

void WindowMotionManager::manage(EffectWindow *w)
{
    if (m_managedWindows.contains(w)) {
        return;
    }

    const double factor = m_useGlobalAnimationModifier ? effects->animationTimeFactor() : 1.0;
    auto &motion = m_managedWindows[w];
    Facet::facet_slide_motion(motion.translation, w->pos(), factor, false);
    Facet::facet_slide_motion(motion.scale, w->pos(), factor, true);
}

void WindowMotionManager::unmanage(EffectWindow *w)
{
    m_movingWindowsSet.remove(w);
    m_managedWindows.remove(w);
}

void WindowMotionManager::unmanageAll()
{
    m_managedWindows.clear();
    m_movingWindowsSet.clear();
}

void WindowMotionManager::calculate(int time)
{
    const bool animate = effects->animationTimeFactor() != 0;
    for (auto it = m_managedWindows.begin(); it != m_managedWindows.end(); ++it) {
        const bool atTarget = Facet::facet_slide_step(it->translation, time, false, animate);
        const bool atSize = Facet::facet_slide_step(it->scale, time, true, animate);
        if (atTarget && atSize) {
            m_movingWindowsSet.remove(it.key());
        }
    }
}

void WindowMotionManager::reset()
{
    QHash<EffectWindow *, WindowMotion>::iterator it = m_managedWindows.begin();
    for (; it != m_managedWindows.end(); ++it) {
        WindowMotion *motion = &it.value();
        EffectWindow *window = it.key();
        motion->translation.setTarget(window->pos());
        motion->translation.finish();
        motion->scale.setTarget(QPointF(1.0, 1.0));
        motion->scale.finish();
    }
}

void WindowMotionManager::reset(EffectWindow *w)
{
    QHash<EffectWindow *, WindowMotion>::iterator it = m_managedWindows.find(w);
    if (it == m_managedWindows.end()) {
        return;
    }

    WindowMotion *motion = &it.value();
    motion->translation.setTarget(w->pos());
    motion->translation.finish();
    motion->scale.setTarget(QPointF(1.0, 1.0));
    motion->scale.finish();
}

void WindowMotionManager::apply(EffectWindow *w, WindowPaintData &data)
{
    QHash<EffectWindow *, WindowMotion>::iterator it = m_managedWindows.find(w);
    if (it == m_managedWindows.end()) {
        return;
    }

    // TODO: Take into account existing scale so that we can work with multiple managers (E.g. Present windows + grid)
    WindowMotion *motion = &it.value();
    data += (motion->translation.value() - QPointF(w->x(), w->y()));
    data *= QVector2D(motion->scale.value());
}

void WindowMotionManager::moveWindow(EffectWindow *w, QPoint target, double scale, double yScale)
{
    QHash<EffectWindow *, WindowMotion>::iterator it = m_managedWindows.find(w);
    Q_ASSERT(it != m_managedWindows.end()); // Notify the effect author that they did something wrong

    WindowMotion *motion = &it.value();

    if (Facet::facet_slide_move(motion->translation, motion->scale, target, QPointF(scale, yScale))) {
        m_movingWindowsSet << w;
    }
}

void WindowMotionManager::moveWindow(EffectWindow *w, QRect target)
{
    const auto scale = Facet::facet_slide_scale(w->frameGeometry(), QPointF(target.width(), target.height()));
    moveWindow(w, target.topLeft(), scale.x(), scale.y());
}

QRectF WindowMotionManager::transformedGeometry(EffectWindow *w) const
{
    QHash<EffectWindow *, WindowMotion>::const_iterator it = m_managedWindows.constFind(w);
    if (it == m_managedWindows.end()) {
        return w->frameGeometry();
    }

    const WindowMotion *motion = &it.value();
    const auto geometry = Facet::facet_slide_geometry(w->frameGeometry(), motion->translation.value(), motion->scale.value());
    return QRectF(geometry.pos, QSizeF(geometry.size.x(), geometry.size.y()));
}

void WindowMotionManager::setTransformedGeometry(EffectWindow *w, const QRectF &geometry)
{
    QHash<EffectWindow *, WindowMotion>::iterator it = m_managedWindows.find(w);
    if (it == m_managedWindows.end()) {
        return;
    }
    WindowMotion *motion = &it.value();
    motion->translation.setValue(geometry.topLeft());
    motion->scale.setValue(Facet::facet_slide_scale(w->frameGeometry(), QPointF(geometry.width(), geometry.height())));
}

QRectF WindowMotionManager::targetGeometry(EffectWindow *w) const
{
    QHash<EffectWindow *, WindowMotion>::const_iterator it = m_managedWindows.constFind(w);
    if (it == m_managedWindows.end()) {
        return w->frameGeometry();
    }

    const WindowMotion *motion = &it.value();
    const auto geometry = Facet::facet_slide_geometry(w->frameGeometry(), motion->translation.target(), motion->scale.target());
    return QRectF(geometry.pos, QSizeF(geometry.size.x(), geometry.size.y()));
}

EffectWindow *WindowMotionManager::windowAtPoint(QPoint point, bool useStackingOrder) const
{
    // TODO: Stacking order uses EffectsHandler::stackingOrder() then filters by m_managedWindows
    QHash<EffectWindow *, WindowMotion>::ConstIterator it = m_managedWindows.constBegin();
    while (it != m_managedWindows.constEnd()) {
        if (RectF(transformedGeometry(it.key())).contains(point)) {
            return it.key();
        }
        ++it;
    }

    return nullptr;
}

} // namespace KWin
