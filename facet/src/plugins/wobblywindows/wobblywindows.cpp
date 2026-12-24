/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2008 Cédric Borgese <cedric.borgese@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "wobblywindows.h"
#include "effect/effecthandler.h"
#include "wobblywindowsconfig.h"

Q_LOGGING_CATEGORY(KWIN_WOBBLYWINDOWS, "kwin_effect_wobblywindows", QtWarningMsg)

namespace KWin
{

struct ParameterSet
{
    qreal stiffness;
    qreal drag;
    qreal move_factor;

    qreal xTessellation;
    qreal yTessellation;

    qreal minVelocity;
    qreal maxVelocity;
    qreal stopVelocity;
    qreal minAcceleration;
    qreal maxAcceleration;
    qreal stopAcceleration;
};

static const ParameterSet set_0 = {
    0.15,
    0.80,
    0.10,
    20.0,
    20.0,
    0.0,
    1000.0,
    0.5,
    0.0,
    1000.0,
    0.5,
};

static const ParameterSet set_1 = {
    0.10,
    0.85,
    0.10,
    20.0,
    20.0,
    0.0,
    1000.0,
    0.5,
    0.0,
    1000.0,
    0.5,
};

static const ParameterSet set_2 = {
    0.06,
    0.90,
    0.10,
    20.0,
    20.0,
    0.0,
    1000.0,
    0.5,
    0.0,
    1000.0,
    0.5,
};

static const ParameterSet set_3 = {
    0.03,
    0.92,
    0.20,
    20.0,
    20.0,
    0.0,
    1000.0,
    0.5,
    0.0,
    1000.0,
    0.5,
};

static const ParameterSet set_4 = {
    0.01,
    0.97,
    0.25,
    20.0,
    20.0,
    0.0,
    1000.0,
    0.5,
    0.0,
    1000.0,
    0.5,
};

static const ParameterSet pset[5] = {set_0, set_1, set_2, set_3, set_4};

WobblyWindowsEffect::WobblyWindowsEffect()
{
    WobblyWindowsConfig::instance(effects->config());
    reconfigure(ReconfigureAll);
    connect(effects, &EffectsHandler::windowAdded, this, &WobblyWindowsEffect::slotWindowAdded);

    const auto windows = effects->stackingOrder();
    for (EffectWindow *window : windows) {
        slotWindowAdded(window);
    }
}

WobblyWindowsEffect::~WobblyWindowsEffect()
{
    if (!windows.empty()) {
        // we should be empty at this point...
        qCDebug(KWIN_WOBBLYWINDOWS) << "Windows list not empty. Left items : " << windows.count();
    }
}

void WobblyWindowsEffect::reconfigure(ReconfigureFlags)
{
    WobblyWindowsConfig::self()->read();

    QString settingsMode = WobblyWindowsConfig::settings();
    if (settingsMode != QStringLiteral("Custom")) {
        unsigned int wobblynessLevel = WobblyWindowsConfig::wobblynessLevel();
        if (wobblynessLevel > 4) {
            qCDebug(KWIN_WOBBLYWINDOWS) << "Wrong value for \"WobblynessLevel\" : " << wobblynessLevel;
            wobblynessLevel = 4;
        }
        setParameterSet(pset[wobblynessLevel]);

        if (WobblyWindowsConfig::advancedMode()) {
            m_stiffness = WobblyWindowsConfig::stiffness() / 100.0;
            m_drag = WobblyWindowsConfig::drag() / 100.0;
            m_move_factor = WobblyWindowsConfig::moveFactor() / 100.0;
        }
    } else { // Custom method, read all values from config file.
        m_stiffness = WobblyWindowsConfig::stiffness() / 100.0;
        m_drag = WobblyWindowsConfig::drag() / 100.0;
        m_move_factor = WobblyWindowsConfig::moveFactor() / 100.0;

        m_xTessellation = WobblyWindowsConfig::xTessellation();
        m_yTessellation = WobblyWindowsConfig::yTessellation();

        m_minVelocity = WobblyWindowsConfig::minVelocity();
        m_maxVelocity = WobblyWindowsConfig::maxVelocity();
        m_stopVelocity = WobblyWindowsConfig::stopVelocity();
        m_minAcceleration = WobblyWindowsConfig::minAcceleration();
        m_maxAcceleration = WobblyWindowsConfig::maxAcceleration();
        m_stopAcceleration = WobblyWindowsConfig::stopAcceleration();
    }

    m_moveWobble = WobblyWindowsConfig::moveWobble();
    m_resizeWobble = WobblyWindowsConfig::resizeWobble();
}

bool WobblyWindowsEffect::supported()
{
    return OffscreenEffect::supported() && effects->animationsSupported();
}

void WobblyWindowsEffect::setParameterSet(const ParameterSet &pset)
{
    m_stiffness = pset.stiffness;
    m_drag = pset.drag;
    m_move_factor = pset.move_factor;

    m_xTessellation = pset.xTessellation;
    m_yTessellation = pset.yTessellation;

    m_minVelocity = pset.minVelocity;
    m_maxVelocity = pset.maxVelocity;
    m_stopVelocity = pset.stopVelocity;
    m_minAcceleration = pset.minAcceleration;
    m_maxAcceleration = pset.maxAcceleration;
    m_stopAcceleration = pset.stopAcceleration;
}

void WobblyWindowsEffect::setVelocityThreshold(qreal m_minVelocity)
{
    this->m_minVelocity = m_minVelocity;
}

void WobblyWindowsEffect::setMoveFactor(qreal factor)
{
    m_move_factor = factor;
}

void WobblyWindowsEffect::setStiffness(qreal stiffness)
{
    m_stiffness = stiffness;
}

void WobblyWindowsEffect::setDrag(qreal drag)
{
    m_drag = drag;
}

static const std::chrono::milliseconds integrationStep(10);

void WobblyWindowsEffect::prePaintWindow(RenderView *view, EffectWindow *w, WindowPrePaintData &data)
{
    auto infoIt = windows.find(w);
    if (infoIt != windows.end()) {
        infoIt->accumulatedTime += infoIt->clock.tick(view);
        while (infoIt->accumulatedTime >= integrationStep) {
            infoIt->accumulatedTime -= integrationStep;

            if (!updateWindowWobblyDatas(w, integrationStep.count())) {
                break;
            }
        }

        if (windows.contains(w)) {
            data.setTransformed();
        }
    }

    effects->prePaintWindow(view, w, data);
}

void WobblyWindowsEffect::apply(EffectWindow *w, int mask, WindowPaintData &data, WindowQuadList &quads)
{
    if (windows.contains(w)) {
        WindowWobblyInfos &wwi = windows[w];
        if (!wwi.wobblying) {
            return;
        }

        quads = quads.makeRegularGrid(m_xTessellation, m_yTessellation);
        const RectF area = Facet::facet_sheet_bend(wwi.sheet, w->frameGeometry(), quads.data(), quads.size());
        RectF dirtyRect(
            area.left() * data.xScale() + w->x() + data.xTranslation(),
            area.top() * data.yScale() + w->y() + data.yTranslation(),
            (area.width() + 1.0) * data.xScale(),
            (area.height() + 1.0) * data.yScale());
        // Expand the dirty region by 1px to fix potential round/floor issues.
        dirtyRect.adjust(-1.0, -1.0, 1.0, 1.0);
        m_updateRegion = m_updateRegion.united(dirtyRect.toAlignedRect());
    }
}

void WobblyWindowsEffect::postPaintScreen()
{
    if (!m_updateRegion.isEmpty()) {
        effects->addRepaint(m_updateRegion);
        m_updateRegion = Region();
    }

    // Call the next effect.
    effects->postPaintScreen();
}

void WobblyWindowsEffect::slotWindowAdded(EffectWindow *w)
{
    connect(w, &EffectWindow::windowStartUserMovedResized, this, &WobblyWindowsEffect::slotWindowStartUserMovedResized);
    connect(w, &EffectWindow::windowStepUserMovedResized, this, &WobblyWindowsEffect::slotWindowStepUserMovedResized);
    connect(w, &EffectWindow::windowFinishUserMovedResized, this, &WobblyWindowsEffect::slotWindowFinishUserMovedResized);
}

void WobblyWindowsEffect::slotWindowStartUserMovedResized(EffectWindow *w)
{
    if (w->isSpecialWindow()) {
        return;
    }

    if ((w->isUserMove() && m_moveWobble) || (w->isUserResize() && m_resizeWobble)) {
        startMovedResized(w);
    }
}

void WobblyWindowsEffect::slotWindowStepUserMovedResized(EffectWindow *w, const RectF &geometry)
{
    if (windows.contains(w)) {
        WindowWobblyInfos &wwi = windows[w];
        Facet::facet_sheet_follow(wwi.sheet, w->frameGeometry());
        setVertexSnappingMode(RenderGeometry::VertexSnappingMode::None);
    }
}

void WobblyWindowsEffect::slotWindowFinishUserMovedResized(EffectWindow *w)
{
    if (windows.contains(w)) {
        WindowWobblyInfos &wwi = windows[w];
        wwi.status = Free;
        Facet::facet_sheet_follow(wwi.sheet, w->frameGeometry());
    }
}

void WobblyWindowsEffect::startMovedResized(EffectWindow *w)
{
    const RectF geometry = w->frameGeometry();
    if (!windows.contains(w)) {
        windows[w] = WindowWobblyInfos{.sheet = Facet::facet_sheet_new(geometry), .clock = {}};
        redirect(w);
    }

    WindowWobblyInfos &wwi = windows[w];
    wwi.status = Moving;
    Facet::facet_sheet_grab(wwi.sheet, cursorPos().x(), cursorPos().y(), geometry, w->isUserResize());
}

bool WobblyWindowsEffect::updateWindowWobblyDatas(EffectWindow *w, qreal time)
{
    WindowWobblyInfos &wwi = windows[w];
    const Facet::SheetSettings settings{
        .stiffness = m_stiffness,
        .drag = m_drag,
        .moveFactor = m_move_factor,
        .minVelocity = m_minVelocity,
        .maxVelocity = m_maxVelocity,
        .stopVelocity = m_stopVelocity,
        .minAcceleration = m_minAcceleration,
        .maxAcceleration = m_maxAcceleration,
        .stopAcceleration = m_stopAcceleration,
    };
    wwi.wobblying = Facet::facet_sheet_step(wwi.sheet, w->frameGeometry(), time, settings);
    if (wwi.status != Moving && !wwi.wobblying) {
        windows.remove(w);
        unredirect(w);
        if (windows.isEmpty()) {
            effects->addRepaintFull();
        }
        return false;
    } else if (!wwi.wobblying) {
        setVertexSnappingMode(RenderGeometry::VertexSnappingMode::Round);
    }

    return true;
}

bool WobblyWindowsEffect::isActive() const
{
    return !windows.isEmpty();
}

qreal WobblyWindowsEffect::stiffness() const
{
    return m_stiffness;
}

qreal WobblyWindowsEffect::drag() const
{
    return m_drag;
}

qreal WobblyWindowsEffect::moveFactor() const
{
    return m_move_factor;
}

qreal WobblyWindowsEffect::xTessellation() const
{
    return m_xTessellation;
}

qreal WobblyWindowsEffect::yTessellation() const
{
    return m_yTessellation;
}

qreal WobblyWindowsEffect::minVelocity() const
{
    return m_minVelocity;
}

qreal WobblyWindowsEffect::maxVelocity() const
{
    return m_maxVelocity;
}

qreal WobblyWindowsEffect::stopVelocity() const
{
    return m_stopVelocity;
}

qreal WobblyWindowsEffect::minAcceleration() const
{
    return m_minAcceleration;
}

qreal WobblyWindowsEffect::maxAcceleration() const
{
    return m_maxAcceleration;
}

qreal WobblyWindowsEffect::stopAcceleration() const
{
    return m_stopAcceleration;
}

bool WobblyWindowsEffect::isMoveWobble() const
{
    return m_moveWobble;
}

bool WobblyWindowsEffect::isResizeWobble() const
{
    return m_resizeWobble;
}

} // namespace KWin

#include "moc_wobblywindows.cpp"
