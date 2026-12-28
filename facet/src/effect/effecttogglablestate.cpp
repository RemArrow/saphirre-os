/*
    SPDX-FileCopyrightText: 2023 Aleix Pol Gonzalez <aleixpol@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "effect/effecttogglablestate.h"
#include "effect/effecthandler.h"
#include "facet/effectview.h"
#include "facet/screen.h"

namespace KWin
{

EffectTogglableState::EffectTogglableState(Effect *effect)
    : QObject(effect)
    , m_deactivateAction(std::make_unique<QAction>())
    , m_activateAction(std::make_unique<QAction>())
    , m_toggleAction(std::make_unique<QAction>())
{
    connect(m_activateAction.get(), &QAction::triggered, this, [this]() {
        turn(Facet::facet_toggle_let_go(m_status, true, m_partialActivationFactor, m_threshold));
    });
    connect(m_deactivateAction.get(), &QAction::triggered, this, [this]() {
        turn(Facet::facet_toggle_let_go(m_status, false, m_partialActivationFactor, m_threshold));
    });
    connect(m_toggleAction.get(), &QAction::triggered, this, &EffectTogglableState::toggle);
}

void EffectTogglableState::turn(Facet::Toggled to)
{
    if (to == Facet::Toggled::On) {
        activate();
        Q_EMIT activated();
    } else if (to == Facet::Toggled::Off) {
        deactivate();
        Q_EMIT deactivated();
    }
}

void EffectTogglableState::activate()
{
    setInProgress(false);
    setPartialActivationFactor(1.0);
    setStatus(Status::Active);
}

void EffectTogglableState::setPartialActivationFactor(qreal factor)
{
    if (m_partialActivationFactor != factor) {
        m_partialActivationFactor = factor;
        Q_EMIT partialActivationFactorChanged();
    }
}

void EffectTogglableState::deactivate()
{
    setInProgress(false);
    setPartialActivationFactor(0.0);
    setStatus(Status::Inactive);
}

void EffectTogglableState::stop()
{
    setInProgress(false);
    setPartialActivationFactor(0.0);
    setStatus(Status::Stopped);
}

bool EffectTogglableState::inProgress() const
{
    return m_inProgress;
}

void EffectTogglableState::setInProgress(bool gesture)
{
    if (m_inProgress != gesture) {
        m_inProgress = gesture;
        Q_EMIT inProgressChanged();
    }
}

void EffectTogglableState::setStatus(Status status)
{
    if (m_status != status) {
        m_status = status;
        Q_EMIT statusChanged(status);
    }
}

void EffectTogglableState::setThreshold(qreal threshold)
{
    m_threshold = std::clamp(threshold, 0.01, 0.99);
}

void EffectTogglableState::partialActivate(qreal factor)
{
    if (effects->isScreenLocked()) {
        return;
    }

    setStatus(Status::Activating);
    setInProgress(true);
    setPartialActivationFactor(factor);
}

void EffectTogglableState::partialDeactivate(qreal factor)
{
    setStatus(Status::Deactivating);
    setInProgress(true);
    setPartialActivationFactor(1.0 - factor);
}

void EffectTogglableState::toggle()
{
    turn(m_status == Status::Active ? Facet::Toggled::Off : Facet::Toggled::On);
}

static bool hasScreen(const QObject *effect)
{
    return !effects->hasActiveFullScreenEffect() || effects->activeFullScreenEffect() == effect;
}

void EffectTogglableState::setProgress(qreal progress)
{
    if (Facet::facet_toggle_follows(m_status, true) && hasScreen(parent())) {
        partialActivate(progress);
    }
}

void EffectTogglableState::setRegress(qreal regress)
{
    if (Facet::facet_toggle_follows(m_status, false) && hasScreen(parent())) {
        partialDeactivate(regress);
    }
}

EffectTogglableGesture::EffectTogglableGesture(EffectTogglableState *state)
    : QObject(state)
    , m_state(state)
{
}

static PinchDirection opposite(PinchDirection direction)
{
    return PinchDirection(Facet::facet_pinch_back(uint32_t(direction)));
}

static SwipeDirection opposite(SwipeDirection direction)
{
    return SwipeDirection(Facet::facet_swipe_back(uint32_t(direction)));
}

std::function<void(qreal progress)> EffectTogglableState::progressCallback()
{
    return [this](qreal progress) {
        setProgress(progress);
    };
}

std::function<void(qreal progress)> EffectTogglableState::regressCallback()
{
    return [this](qreal progress) {
        setRegress(progress);
    };
}

void EffectTogglableGesture::addTouchpadPinchGesture(PinchDirection direction, uint fingerCount)
{
    effects->registerTouchpadPinchShortcut(direction, fingerCount, m_state->activateAction(), m_state->progressCallback());
    effects->registerTouchpadPinchShortcut(opposite(direction), fingerCount, m_state->deactivateAction(), m_state->regressCallback());
}

void EffectTogglableGesture::addTouchpadSwipeGesture(SwipeDirection direction, uint fingerCount)
{
    effects->registerTouchpadSwipeShortcut(direction, fingerCount, m_state->activateAction(), m_state->progressCallback());
    effects->registerTouchpadSwipeShortcut(opposite(direction), fingerCount, m_state->deactivateAction(), m_state->regressCallback());
}

void EffectTogglableGesture::addTouchscreenSwipeGesture(SwipeDirection direction, uint fingerCount)
{
    effects->registerTouchscreenSwipeShortcut(direction, fingerCount, m_state->activateAction(), m_state->progressCallback());
    effects->registerTouchscreenSwipeShortcut(opposite(direction), fingerCount, m_state->deactivateAction(), m_state->regressCallback());
}

EffectTogglableTouchBorder::EffectTogglableTouchBorder(EffectTogglableState *state)
    : QObject(state)
    , m_state(state)
{
}

EffectTogglableTouchBorder::~EffectTogglableTouchBorder()
{
    for (const ElectricBorder &border : std::as_const(m_touchBorderActivate)) {
        effects->unregisterTouchBorder(border, m_state->activateAction());
    }
}

void EffectTogglableTouchBorder::setBorders(const QList<int> &touchActivateBorders)
{
    for (const ElectricBorder &border : std::as_const(m_touchBorderActivate)) {
        effects->unregisterTouchBorder(border, m_state->activateAction());
    }
    m_touchBorderActivate.clear();

    for (const int &border : touchActivateBorders) {
        m_touchBorderActivate.append(ElectricBorder(border));
        effects->registerRealtimeTouchBorder(ElectricBorder(border), m_state->activateAction(), [this](ElectricBorder border, const QPointF &deltaProgress, const LogicalOutput *screen) {
            if (m_state->status() == EffectTogglableState::Status::Active) {
                return;
            }
            m_state->setProgress(Facet::facet_view_progress(border, deltaProgress));
        });
    }
}

}

#include "moc_effecttogglablestate.cpp"
