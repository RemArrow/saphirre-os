/*
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "idledetector.h"
#include "facet/method.h"
#include "input.h"

using namespace std::chrono_literals;

namespace KWin
{

IdleDetector::IdleDetector(std::chrono::milliseconds timeout, OperatingMode mode, QObject *parent)
    : QObject(parent)
    , m_timeout(timeout)
    , m_mode(mode)
{
    Q_ASSERT(timeout >= 0ms);
    m_timer.start(timeout, this);

    input()->addIdleDetector(this);
}

IdleDetector::~IdleDetector()
{
    if (input()) {
        input()->removeIdleDetector(this);
    }
}

void IdleDetector::timerEvent(QTimerEvent *event)
{
    if (event->timerId() == m_timer.timerId()) {
        m_timer.stop();
        markAsIdle();
    }
}

IdleDetector::OperatingMode IdleDetector::mode() const
{
    return m_mode;
}

bool IdleDetector::isInhibited() const
{
    return m_isInhibited;
}

void IdleDetector::setInhibited(bool inhibited)
{
    const auto event = inhibited ? Facet::IdleEvent::Inhibit : Facet::IdleEvent::Release;
    const auto step = Facet::facet_idle_step(event, m_mode == OperatingMode::IgnoresInhibitors, m_isInhibited, m_isIdle);
    if (step.timer == Facet::IdleTimer::Stop) {
        m_timer.stop();
    } else if (step.timer == Facet::IdleTimer::Restart) {
        m_timer.start(m_timeout, this);
    }
}

void IdleDetector::activity()
{
    markAsResumed();
}

void IdleDetector::markAsIdle()
{
    if (Facet::facet_idle_step(Facet::IdleEvent::Timeout, false, m_isInhibited, m_isIdle).notify) {
        Q_EMIT idle();
    }
}

void IdleDetector::markAsResumed()
{
    const auto step = Facet::facet_idle_step(Facet::IdleEvent::Activity, false, m_isInhibited, m_isIdle);
    if (step.timer == Facet::IdleTimer::Restart) {
        m_timer.start(m_timeout, this);
    }
    if (step.notify) {
        Q_EMIT resumed();
    }
}

} // namespace KWin

#include "moc_idledetector.cpp"
