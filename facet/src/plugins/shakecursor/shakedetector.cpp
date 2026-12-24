/*
    SPDX-FileCopyrightText: 2023 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "shakedetector.h"
#include "facet/motion.h"
#include "input_event.h"

namespace KWin
{

ShakeDetector::ShakeDetector()
    : m_shake(Facet::facet_shake_new(), Facet::facet_shake_free)
{
}

quint64 ShakeDetector::interval() const
{
    return m_interval.count();
}

void ShakeDetector::setInterval(quint64 interval)
{
    m_interval = std::chrono::milliseconds(interval);
}

qreal ShakeDetector::sensitivity() const
{
    return m_sensitivity;
}

void ShakeDetector::setSensitivity(qreal sensitivity)
{
    m_sensitivity = sensitivity;
}

void ShakeDetector::reset()
{
    Facet::facet_shake_reset(m_shake.get());
}

bool ShakeDetector::update(PointerMotionEvent *event)
{
    const std::chrono::microseconds interval = m_interval;
    return Facet::facet_shake_update(m_shake.get(), event->position, event->timestamp.count(), interval.count(), m_sensitivity);
}

} // namespace KWin
