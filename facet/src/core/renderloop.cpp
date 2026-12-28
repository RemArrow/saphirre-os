/*
    SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "renderloop.h"
#include "backendoutput.h"
#include "options.h"
#include "renderloop_p.h"
#include "scene/surfaceitem.h"
#include "scene/windowitem.h"
#include "window.h"
#include "workspace.h"

using namespace std::chrono_literals;

namespace KWin
{

RenderLoopPrivate *RenderLoopPrivate::get(RenderLoop *loop)
{
    return loop->d.get();
}

static const bool s_printDebugInfo = qEnvironmentVariableIntValue("KWIN_LOG_PERFORMANCE_DATA") != 0;

RenderLoopPrivate::RenderLoopPrivate(RenderLoop *q, BackendOutput *output)
    : q(q)
    , output(output)
{
    QObject::connect(&compositeTimer, &PreciseTimer::timeout, q, [this] {
        dispatch();
    });
}

static int64_t currentTime()
{
    return std::chrono::nanoseconds(std::chrono::steady_clock::now().time_since_epoch()).count();
}

/**
 * Lets Rust decide about the next frame, and starts the timer if it wants that.
 */
static void plan(RenderLoopPrivate *d, auto decide, auto... args)
{
    const Facet::Moment moment{
        .now = currentTime(),
        .planned = d->compositeTimer.isActive(),
        .ending = kwinApp()->isTerminating(),
    };
    int64_t start;
    if (decide(d->loop, args..., moment, start)) {
        d->compositeTimer.start(std::chrono::nanoseconds(start));
    }
}

void RenderLoopPrivate::notifyFrameDropped()
{
    Q_ASSERT(loop.pending > 0);
    plan(this, Facet::facet_loop_dropped);
}

void RenderLoopPrivate::notifyFrameCompleted(std::chrono::nanoseconds timestamp, std::optional<RenderTimeSpan> renderTime, PresentationMode mode, OutputFrame *frame)
{
    if (output && s_printDebugInfo && !m_debugOutput) {
        m_debugOutput = std::fstream(qPrintable("kwin perf statistics " + output->name() + ".csv"), std::ios::out);
        *m_debugOutput << "target pageflip timestamp,pageflip timestamp,render start,render end,safety margin,refresh duration,vrr,tearing,predicted render time\n";
    }
    if (m_debugOutput) {
        auto times = renderTime.value_or(RenderTimeSpan{});
        const bool vrr = mode == PresentationMode::AdaptiveSync || mode == PresentationMode::AdaptiveAsync;
        const bool tearing = mode == PresentationMode::Async || mode == PresentationMode::AdaptiveAsync;
        *m_debugOutput << frame->targetPageflipTime().time_since_epoch().count() << "," << timestamp.count() << "," << times.start.time_since_epoch().count() << "," << times.end.time_since_epoch().count()
                       << "," << loop.display.safetyMargin.count() << "," << frame->refreshDuration().count() << "," << (vrr ? 1 : 0) << "," << (tearing ? 1 : 0) << "," << frame->predictedRenderTime().count() << "\n";
    }

    Q_ASSERT(loop.pending > 0);
    notifyVblank(timestamp);
    if (renderTime) {
        Facet::facet_schedule_rendered(loop.schedule, std::chrono::nanoseconds(renderTime->end - renderTime->start).count(), timestamp.count());
    }
    plan(this, Facet::facet_loop_completed);

    Q_EMIT q->framePresented(q, timestamp, mode);
}

void RenderLoopPrivate::notifyVblank(std::chrono::nanoseconds timestamp)
{
    const auto previous = loop.schedule.lastPresentation;
    if (!Facet::facet_schedule_presented(loop.schedule, timestamp.count(), currentTime())) {
        qCDebug(KWIN_CORE,
                "Got invalid presentation timestamp: %lld (current %lld)",
                static_cast<long long>(timestamp.count()),
                static_cast<long long>(previous.count()));
    }
}

void RenderLoop::timerEvent(QTimerEvent *event)
{
    if (event->timerId() == d->delayedVrrTimer.timerId()) {
        d->delayedVrrTimer.stop();
        scheduleRepaint(nullptr, nullptr);
    } else {
        QObject::timerEvent(event);
    }
}

void RenderLoopPrivate::dispatch()
{
    Q_EMIT q->frameRequested(q);
}

RenderLoop::RenderLoop(BackendOutput *output)
    : d(std::make_unique<RenderLoopPrivate>(this, output))
{
}

RenderLoop::~RenderLoop()
{
}

void RenderLoop::inhibit()
{
    if (Facet::facet_loop_inhibit(d->loop)) {
        d->compositeTimer.stop();
    }
}

void RenderLoop::uninhibit()
{
    Q_ASSERT(d->loop.inhibited > 0);
    plan(d.get(), Facet::facet_loop_uninhibit);
}

void RenderLoop::prepareNewFrame()
{
    d->loop.pending++;
    d->loop.preparing = true;
}

void RenderLoop::newFramePrepared()
{
    d->loop.preparing = false;
}

int RenderLoop::refreshRate() const
{
    return d->loop.display.refreshRate;
}

void RenderLoop::setRefreshRate(int refreshRate)
{
    if (Facet::facet_loop_set_refresh_rate(d->loop, refreshRate)) {
        Q_EMIT refreshRateChanged();
        plan(d.get(), Facet::facet_loop_again);
    }
}

void RenderLoop::setPresentationSafetyMargin(std::chrono::nanoseconds safetyMargin)
{
    d->loop.display.safetyMargin = safetyMargin;
}

void RenderLoop::scheduleRepaint(Item *item, OutputLayer *outputLayer, std::optional<std::chrono::steady_clock::time_point> presentNotBefore)
{
    if (d->loop.preparing) {
        return;
    }
    const auto surfaceItem = repaintDriver();
    if ((item || outputLayer) && d->output && surfaceItem && item != surfaceItem && (!item || !surfaceItem->isAncestorOf(item))) {
        constexpr std::chrono::milliseconds s_delayVrrTimer = 1'000ms / 30;
        d->delayedVrrTimer.start(s_delayVrrTimer, Qt::PreciseTimer, this);
        return;
    }
    d->delayedVrrTimer.stop();

    const std::chrono::nanoseconds notBefore = presentNotBefore.value_or(std::chrono::steady_clock::now()).time_since_epoch();
    plan(d.get(), Facet::facet_loop_ask, notBefore.count());
}

Item *RenderLoop::repaintDriver() const
{
    if (Q_UNLIKELY(!workspace()) || d->loop.display.mode == PresentationMode::VSync) {
        return nullptr;
    }

    Window *const activeWindow = workspace()->activeWindow();
    LogicalOutput *logical = workspace()->findOutput(d->output);
    if (!logical) {
        return nullptr;
    }

    const bool control = activeWindow
        && activeWindow->frameGeometry().intersects(logical->geometryF())
        && activeWindow->surfaceItem()
        && activeWindow->surfaceItem()->recursiveFrameTimeEstimation().transform([](const auto t) {
        return t <= std::chrono::nanoseconds(1'000'000'000) / 30;
    }).value_or(false);
    if (control) {
        return activeWindow->windowItem();
    } else {
        return nullptr;
    }
}

std::chrono::nanoseconds RenderLoop::lastPresentationTimestamp() const
{
    return d->loop.schedule.lastPresentation;
}

std::chrono::nanoseconds RenderLoop::nextPresentationTimestamp() const
{
    return d->loop.schedule.nextPresentation;
}

void RenderLoop::setPresentationMode(PresentationMode mode)
{
    if (mode != d->loop.display.mode) {
        qCDebug(KWIN_CORE) << "Changed presentation mode to" << mode;
    }
    d->loop.display.mode = mode;
}

void RenderLoop::setMaxPendingFrameCount(uint32_t maxCount)
{
    d->loop.display.maxPendingFrames = maxCount;
}

std::chrono::nanoseconds RenderLoop::predictedRenderTime() const
{
    return std::chrono::nanoseconds(Facet::facet_schedule_predicted_render_time(d->loop.schedule));
}

} // namespace KWin

#include "moc_renderloop.cpp"
