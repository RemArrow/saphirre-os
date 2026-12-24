/*
    SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "effect/timeline.h"
#include "core/renderdevice.h"
#include "facet/motion.h"
#include "scene/scene.h"

using namespace std::chrono_literals;

namespace KWin
{

AnimationClock::AnimationClock()
{
}

void AnimationClock::reset()
{
    m_lastTimestamp.reset();
}

std::chrono::milliseconds AnimationClock::tick(std::chrono::nanoseconds timestamp, uint refreshRate)
{
    Facet::Clock clock{m_lastTimestamp.value_or(0ns).count(), m_lastTimestamp.has_value()};
    const auto delta = Facet::facet_clock_tick(clock, timestamp.count(), refreshRate);
    m_lastTimestamp = std::chrono::nanoseconds(clock.last);
    return std::chrono::milliseconds(delta);
}

std::chrono::milliseconds AnimationClock::tick(const RenderView *view)
{
    return tick(view->nextPresentationTimestamp(), view->repaintDriver() || view->renderDevice()->isSoftwareDevice() ? 0 : view->refreshRate());
}

class Q_DECL_HIDDEN TimeLine::Data : public QSharedData
{
public:
    Facet::Timeline time;
    QEasingCurve easingCurve;
};

TimeLine::TimeLine(std::chrono::milliseconds duration, Direction direction)
    : d(new Data)
{
    Q_ASSERT(duration > std::chrono::milliseconds::zero());
    d->time = {.duration = duration.count(), .backward = direction == Backward};
}

TimeLine::TimeLine(const TimeLine &other)
    : d(other.d)
{
}

TimeLine::~TimeLine() = default;

qreal TimeLine::progress() const
{
    return qreal(d->time.elapsed) / d->time.duration;
}

qreal TimeLine::value() const
{
    return d->easingCurve.valueForProgress(Facet::facet_timeline_position(d->time));
}

void TimeLine::advance(std::chrono::nanoseconds timestamp, uint refreshRate)
{
    Facet::facet_timeline_advance(d->time, timestamp.count(), refreshRate);
}

void TimeLine::advance(const RenderView *view)
{
    advance(view->nextPresentationTimestamp(), view->repaintDriver() || view->renderDevice()->isSoftwareDevice() ? 0 : view->refreshRate());
}

std::chrono::milliseconds TimeLine::elapsed() const
{
    return std::chrono::milliseconds(d->time.elapsed);
}

void TimeLine::setElapsed(std::chrono::milliseconds elapsed)
{
    Q_ASSERT(elapsed >= std::chrono::milliseconds::zero());
    Facet::facet_timeline_set_elapsed(d->time, elapsed.count());
}

std::chrono::milliseconds TimeLine::duration() const
{
    return std::chrono::milliseconds(d->time.duration);
}

void TimeLine::setDuration(std::chrono::milliseconds duration)
{
    Q_ASSERT(duration > std::chrono::milliseconds::zero());
    Facet::facet_timeline_set_duration(d->time, duration.count());
}

TimeLine::Direction TimeLine::direction() const
{
    return d->time.backward ? Backward : Forward;
}

void TimeLine::setDirection(TimeLine::Direction direction)
{
    Facet::facet_timeline_set_direction(d->time, direction == Backward);
}

void TimeLine::toggleDirection()
{
    setDirection(d->time.backward ? Forward : Backward);
}

QEasingCurve TimeLine::easingCurve() const
{
    return d->easingCurve;
}

void TimeLine::setEasingCurve(const QEasingCurve &easingCurve)
{
    d->easingCurve = easingCurve;
}

void TimeLine::setEasingCurve(QEasingCurve::Type type)
{
    d->easingCurve.setType(type);
}

bool TimeLine::running() const
{
    return d->time.elapsed != 0 && d->time.elapsed != d->time.duration;
}

bool TimeLine::done() const
{
    return d->time.done;
}

void TimeLine::reset()
{
    Facet::facet_timeline_reset(d->time);
}

TimeLine::RedirectMode TimeLine::sourceRedirectMode() const
{
    return d->time.strictSource ? RedirectMode::Strict : RedirectMode::Relaxed;
}

void TimeLine::setSourceRedirectMode(RedirectMode mode)
{
    d->time.strictSource = mode == RedirectMode::Strict;
}

TimeLine::RedirectMode TimeLine::targetRedirectMode() const
{
    return d->time.strictTarget ? RedirectMode::Strict : RedirectMode::Relaxed;
}

void TimeLine::setTargetRedirectMode(RedirectMode mode)
{
    d->time.strictTarget = mode == RedirectMode::Strict;
}

TimeLine &TimeLine::operator=(const TimeLine &other)
{
    d = other.d;
    return *this;
}

} // namespace KWin
