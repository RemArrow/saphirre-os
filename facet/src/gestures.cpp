/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2017 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

// What fingers mean is decided in Rust, in rust/input. What is left here is QObjects and signals.

#include "gestures.h"

#include "facet/gestures.h"

#include <QVarLengthArray>

namespace KWin
{

void Facet::RecognizerDeleter::operator()(Recognizer *recognizer) const
{
    facet_gestures_free(recognizer);
}

Gesture::Gesture()
{
}

Gesture::~Gesture() = default;

SwipeGesture::SwipeGesture(uint32_t fingerCount)
    : m_fingerCount(fingerCount)
{
}

SwipeGesture::~SwipeGesture() = default;

qreal SwipeGesture::deltaToProgress(const QPointF &delta) const
{
    return Facet::facet_swipe_progress(m_direction, delta.x(), delta.y());
}

bool SwipeGesture::minimumDeltaReached(const QPointF &delta) const
{
    return deltaToProgress(delta) >= 1.0;
}

PinchGesture::PinchGesture(uint32_t fingerCount)
    : m_fingerCount(fingerCount)
{
}

PinchGesture::~PinchGesture() = default;

qreal PinchGesture::scaleDeltaToProgress(const qreal &scaleDelta) const
{
    return Facet::facet_pinch_progress(scaleDelta);
}

bool PinchGesture::minimumScaleDeltaReached(const qreal &scaleDelta) const
{
    return scaleDeltaToProgress(scaleDelta) >= 1.0;
}

GestureRecognizer::GestureRecognizer(QObject *parent)
    : QObject(parent)
    , m_recognizer(Facet::facet_gestures_new())
{
}

GestureRecognizer::~GestureRecognizer() = default;

void GestureRecognizer::add(Gesture *gesture)
{
    Q_ASSERT(!m_destroyConnections.contains(gesture));
    m_destroyConnections.insert(gesture, connect(gesture, &QObject::destroyed, this, [this, gesture]() {
        remove(gesture);
    }));
}

void GestureRecognizer::remove(Gesture *gesture)
{
    disconnect(m_destroyConnections.take(gesture));
    if (Facet::facet_gestures_unregister(m_recognizer.get(), reinterpret_cast<uintptr_t>(gesture))) {
        Q_EMIT gesture->cancelled();
    }
}

int GestureRecognizer::notify(const Facet::GestureEvents &events)
{
    // Whoever gets a signal may delete gestures, or call the recognizer again.
    const QVarLengthArray<Facet::GestureEvent, 8> copy(events.events, events.events + events.len);
    for (const Facet::GestureEvent &event : copy) {
        Gesture *gesture = reinterpret_cast<Gesture *>(event.gesture);
        if (!m_destroyConnections.contains(gesture)) {
            continue;
        }
        switch (event.kind) {
        case Facet::GestureEventKind::Started:
            Q_EMIT gesture->started();
            break;
        case Facet::GestureEventKind::Triggered:
            Q_EMIT gesture->triggered();
            break;
        case Facet::GestureEventKind::Cancelled:
            Q_EMIT gesture->cancelled();
            break;
        case Facet::GestureEventKind::Progress:
            if (auto swipe = qobject_cast<SwipeGesture *>(gesture)) {
                Q_EMIT swipe->progress(event.progress);
                if (m_destroyConnections.contains(gesture)) {
                    Q_EMIT swipe->deltaProgress(QPointF(event.x, event.y));
                }
            } else if (auto pinch = qobject_cast<PinchGesture *>(gesture)) {
                Q_EMIT pinch->progress(event.progress);
            }
            break;
        }
    }
    return copy.size();
}

void GestureRecognizer::registerSwipeGesture(KWin::SwipeGesture *gesture)
{
    add(gesture);
    Facet::facet_gestures_register_swipe(m_recognizer.get(), reinterpret_cast<uintptr_t>(static_cast<Gesture *>(gesture)), gesture->fingerCount(), gesture->direction());
}

void GestureRecognizer::unregisterSwipeGesture(KWin::SwipeGesture *gesture)
{
    remove(gesture);
}

void GestureRecognizer::registerPinchGesture(KWin::PinchGesture *gesture)
{
    add(gesture);
    Facet::facet_gestures_register_pinch(m_recognizer.get(), reinterpret_cast<uintptr_t>(static_cast<Gesture *>(gesture)), gesture->fingerCount(), gesture->direction());
}

void GestureRecognizer::unregisterPinchGesture(KWin::PinchGesture *gesture)
{
    remove(gesture);
}

int GestureRecognizer::startSwipeGesture(uint fingerCount)
{
    return notify(Facet::facet_gestures_start_swipe(m_recognizer.get(), fingerCount));
}

void GestureRecognizer::updateSwipeGesture(const QPointF &delta)
{
    notify(Facet::facet_gestures_update_swipe(m_recognizer.get(), delta.x(), delta.y()));
}

void GestureRecognizer::cancelSwipeGesture()
{
    notify(Facet::facet_gestures_cancel(m_recognizer.get()));
}

void GestureRecognizer::endSwipeGesture()
{
    notify(Facet::facet_gestures_end_swipe(m_recognizer.get()));
}

int GestureRecognizer::startPinchGesture(uint fingerCount)
{
    return notify(Facet::facet_gestures_start_pinch(m_recognizer.get(), fingerCount));
}

void GestureRecognizer::updatePinchGesture(qreal scale, qreal angleDelta, const QPointF &posDelta)
{
    notify(Facet::facet_gestures_update_pinch(m_recognizer.get(), scale));
}

void GestureRecognizer::cancelPinchGesture()
{
    notify(Facet::facet_gestures_cancel(m_recognizer.get()));
}

void GestureRecognizer::endPinchGesture()
{
    notify(Facet::facet_gestures_end_pinch(m_recognizer.get()));
}

uint32_t SwipeGesture::fingerCount() const
{
    return m_fingerCount;
}

SwipeDirection SwipeGesture::direction() const
{
    return m_direction;
}

void SwipeGesture::setDirection(SwipeDirection direction)
{
    m_direction = direction;
}

uint32_t PinchGesture::fingerCount() const
{
    return m_fingerCount;
}

PinchDirection PinchGesture::direction() const
{
    return m_direction;
}

void PinchGesture::setDirection(PinchDirection direction)
{
    m_direction = direction;
}

}

#include "moc_gestures.cpp"
