/*
    SPDX-FileCopyrightText: 2022 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "effect/springmotion.h"
#include "facet/motion.h"

#include <cmath>

namespace KWin
{

static qreal lerp(qreal a, qreal b, qreal t)
{
    return a * (1 - t) + b * t;
}

SpringMotion::SpringMotion()
    : SpringMotion(200.0, 1.1)
{
}

SpringMotion::SpringMotion(qreal springConstant, qreal dampingRatio)
    : m_prev({0, 0})
    , m_next({0, 0})
    , m_t(1.0)
    , m_timestep(1.0 / 100.0)
    , m_anchor(0)
    , m_springConstant(springConstant)
    , m_dampingRatio(dampingRatio)
    , m_dampingCoefficient(2 * std::sqrt(m_springConstant) * m_dampingRatio)
    , m_epsilon(1.0)
{
}

bool SpringMotion::isMoving() const
{
    return std::fabs(position() - anchor()) > m_epsilon || std::fabs(velocity()) > m_epsilon;
}

qreal SpringMotion::springConstant() const
{
    return m_springConstant;
}

qreal SpringMotion::dampingRatio() const
{
    return m_dampingRatio;
}

qreal SpringMotion::velocity() const
{
    return lerp(m_prev.velocity, m_next.velocity, m_t);
}

void SpringMotion::setVelocity(qreal velocity)
{
    m_next = State{
        .position = position(),
        .velocity = velocity,
    };
    m_t = 1.0;
}

qreal SpringMotion::position() const
{
    return lerp(m_prev.position, m_next.position, m_t);
}

void SpringMotion::setPosition(qreal position)
{
    m_next = State{
        .position = position,
        .velocity = velocity(),
    };
    m_t = 1.0;
}

qreal SpringMotion::epsilon() const
{
    return m_epsilon;
}

void SpringMotion::setEpsilon(qreal epsilon)
{
    m_epsilon = epsilon;
}

qreal SpringMotion::anchor() const
{
    return m_anchor;
}

void SpringMotion::setAnchor(qreal anchor)
{
    m_anchor = anchor;
}

void SpringMotion::advance(std::chrono::milliseconds delta)
{
    if (!isMoving()) {
        return;
    }

    // If m_springConstant is infinite, we have an animation time factor of zero.
    // As such, we should advance to the target immediately.
    if (std::isinf(m_springConstant)) {
        m_next = State{
            .position = m_anchor,
            .velocity = 0.0,
        };
        return;
    }

    const Facet::Spring spring{m_timestep, m_anchor, m_springConstant, m_dampingCoefficient};
    Facet::SpringState last[]{{m_prev.position, m_prev.velocity}, {m_next.position, m_next.velocity}};
    Facet::facet_spring_advance(spring, last, m_t, delta.count());
    m_prev = {last[0].position, last[0].velocity};
    m_next = {last[1].position, last[1].velocity};
}

} // namespace KWin
