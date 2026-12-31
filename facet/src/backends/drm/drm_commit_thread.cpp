/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "drm_commit_thread.h"
#include "drm_commit.h"
#include "drm_gpu.h"
#include "drm_logging.h"
#include "utils/envvar.h"
#include "utils/realtime.h"

#include <algorithm>
#include <ranges>
#include <span>
#include <thread>

using namespace std::chrono_literals;

namespace KWin
{

static int64_t nanoseconds(TimePoint time)
{
    return std::chrono::nanoseconds(time.time_since_epoch()).count();
}

static TimePoint timePoint(int64_t time)
{
    return TimePoint(std::chrono::nanoseconds(time));
}

DrmCommitThread::DrmCommitThread(DrmGpu *gpu, const QString &name)
    : m_gpu(gpu)
    , m_pace{.target = nanoseconds(std::chrono::steady_clock::now())}
{
    if (!gpu->atomicModeSetting()) {
        connect(&m_legacyTimer, &QTimer::timeout, this, &DrmCommitThread::checkLegacyPageflip);
        return;
    }

    m_thread.reset(QThread::create([this]() {
        const auto stopped = [thread = QThread::currentThread()] {
            return thread->isInterruptionRequested();
        };
        gainRealTime();
        TimePoint lastCheck;
        while (true) {
            // The destructor asks for the end with the lock held. Whoever looks without it can get its wake-up between looking
            // and waiting, and then waits forever.
            std::unique_lock lock(m_mutex);
            if (stopped()) {
                return;
            }
            bool timeout = false;
            if (m_committed) {
                // Every new commit wakes this up. A pointer that keeps moving must not put off the check, so the time decides.
                const auto nextCheck = std::max(timePoint(m_pace.underway), lastCheck) + DrmGpu::s_pageflipTimeout;
                m_commitPending.wait_until(lock, nextCheck);
                timeout = std::chrono::steady_clock::now() >= nextCheck;
            } else if (m_commits.empty()) {
                m_commitPending.wait(lock);
            }
            if (m_committed) {
                if (timeout && !stopped()) {
                    // if the main thread just hung for a while, the pageflip will be processed after the wait
                    // but not if it's a real pageflip timeout
                    m_ping = false;
                    QMetaObject::invokeMethod(this, &DrmCommitThread::handlePing, Qt::ConnectionType::QueuedConnection);
                    while (!m_ping) {
                        m_pong.wait(lock);
                    }
                    lastCheck = std::chrono::steady_clock::now();
                    if (m_committed) {
                        qCCritical(KWIN_DRM, "Pageflip timed out! This is a bug in the %s kernel driver", qPrintable(m_gpu->drmDevice()->driverName()));
                        if (m_gpu->drmDevice()->isAmdgpu()) {
                            qCCritical(KWIN_DRM, "Please report this at https://gitlab.freedesktop.org/drm/amd/-/issues");
                        } else if (m_gpu->drmDevice()->isNvidia()) {
                            qCCritical(KWIN_DRM, "Please report this at https://forums.developer.nvidia.com/c/gpu-graphics/linux");
                        } else if (m_gpu->drmDevice()->isI915()) {
                            qCCritical(KWIN_DRM, "Please report this at https://gitlab.freedesktop.org/drm/i915/kernel/-/issues");
                        } else if (m_gpu->drmDevice()->isIntelXE()) {
                            qCCritical(KWIN_DRM, "Please report this at https://gitlab.freedesktop.org/drm/xe/kernel/-/issues");
                        }
                        qCCritical(KWIN_DRM, "With the output of 'sudo dmesg' and 'journalctl --user-unit plasma-kwin_wayland --boot 0'");
                        m_pageflipTimeoutDetected = true;
                        if (Facet::facet_pace_is_lost(m_pace, nanoseconds(std::chrono::steady_clock::now()))) {
                            QMetaObject::invokeMethod(this, &DrmCommitThread::giveUp, Qt::ConnectionType::QueuedConnection);
                        }
                    } else {
                        qCWarning(KWIN_DRM, "The main thread was hanging temporarily!");
                    }
                } else {
                    // the commit would fail with EBUSY, wait until the pageflip is done
                }
                continue;
            }
            if (m_commits.empty()) {
                continue;
            }
            const auto now = std::chrono::steady_clock::now();
            const auto wakeupTime = timePoint(m_pace.target - m_pace.margin);
            if (wakeupTime > now) {
                // With a very slow mode this takes minutes, but the destructor doesn't wait for them.
                const bool stop = m_commitPending.wait_until(lock, wakeupTime, stopped);
                // the main thread might've modified the list
                if (stop || m_commits.empty()) {
                    continue;
                }
            }
            optimizeCommits(timePoint(m_pace.target));
            if (!m_commits.front()->isReadyFor(timePoint(m_pace.target))) {
                // no commit is ready yet, reschedule
                Facet::facet_pace_postpone(m_pace);
                continue;
            }
            if (m_commits.front()->allowedVrrDelay() && m_pace.vrr) {
                // wait for a higher priority commit to be in, or the timeout to be hit
                const bool allDelay = std::ranges::all_of(m_commits, [](const auto &commit) {
                    return commit->allowedVrrDelay().has_value();
                });
                auto delays = m_commits | std::views::filter([](const auto &commit) {
                    return commit->allowedVrrDelay().has_value();
                }) | std::views::transform([](const auto &commit) {
                    return *commit->allowedVrrDelay();
                });
                const std::chrono::nanoseconds lowestDelay = *std::ranges::min_element(delays);
                const auto delayedTarget = timePoint(m_pace.lastFlip) + lowestDelay;
                if (allDelay) {
                    // all commits should be delayed, just wait for the timeout
                    if (m_commitPending.wait_until(lock, delayedTarget) == std::cv_status::no_timeout) {
                        continue;
                    }
                } else {
                    // TODO replace this with polling for the buffers to be ready instead
                    bool timeout = true;
                    while (std::chrono::steady_clock::now() < delayedTarget && timeout && m_commits.front()->allowedVrrDelay().has_value()) {
                        timeout = m_commitPending.wait_for(lock, 50us) == std::cv_status::timeout;
                        if (stopped() || m_commits.empty()) {
                            break;
                        }
                        optimizeCommits(delayedTarget);
                    }
                    if (!timeout) {
                        // some new commit was added, process that
                        continue;
                    }
                }
                if (stopped() || m_commits.empty()) {
                    continue;
                }
            }
            submit();
        }
    }));
    m_thread->setObjectName(name);
    m_thread->start();
}

static std::unique_ptr<DrmAtomicCommit> mergeCommits(std::span<const std::unique_ptr<DrmAtomicCommit>> commits)
{
    auto ret = std::make_unique<DrmAtomicCommit>(*commits.front());
    for (const auto &onTop : commits.subspan(1)) {
        ret->merge(onTop.get());
    }
    return ret;
}

void DrmCommitThread::submit()
{
    DrmAtomicCommit *commit = m_commits.front().get();
    const auto vrr = commit->isVrr();
    const auto success = commit->commit();
    if (success) {
        const bool tearing = commit->isTearing();
        m_committed = std::move(m_commits.front());
        m_commits.erase(m_commits.begin());

        // the kernel might still take some time to actually apply the commit
        // after we return from the commit ioctl, but we don't have any better
        // way to know when it's done
        Facet::facet_pace_sent(m_pace, nanoseconds(std::chrono::steady_clock::now()), vrr ? *vrr : -1, tearing);
    } else {
        if (m_commits.size() > 1) {
            // the failure may have been because of the reordering of commits
            // -> collapse all commits into one and try again with an already tested state
            auto newCommit = mergeCommits(m_commits);
            std::ranges::move(m_commits, std::back_inserter(m_commitsToDelete));
            m_commits.clear();
            m_commits.push_back(std::move(newCommit));
            if (m_commits.front()->test()) {
                // presentation didn't fail after all, try again
                submit();
                return;
            }
        }
        for (auto &commit : m_commits) {
            m_refused.insert(commit->modifiedPlanes().begin(), commit->modifiedPlanes().end());
            m_commitsToDelete.push_back(std::move(commit));
        }
        m_commits.clear();
        qCWarning(KWIN_DRM, "Atomic commit failed: %s", qPrintable(success.error().message));
    }
    if (!m_commitsToDelete.empty()) {
        QMetaObject::invokeMethod(this, &DrmCommitThread::clearDroppedCommits, Qt::ConnectionType::QueuedConnection);
    }
}

static std::vector<Facet::Waiting> describe(std::span<const std::unique_ptr<DrmAtomicCommit>> commits, TimePoint pageflipTarget)
{
    std::vector<DrmPlane *> planes; // a driver has 32 at most
    std::vector<Facet::Waiting> waiting;
    for (const auto &commit : commits) {
        uint64_t modified = 0;
        for (DrmPlane *plane : commit->modifiedPlanes()) {
            const auto it = std::ranges::find(planes, plane);
            modified |= uint64_t(1) << std::distance(planes.begin(), it);
            if (it == planes.end()) {
                planes.push_back(plane);
            }
        }
        const bool ready = commit->isReadyFor(pageflipTarget);
        waiting.push_back({ready || commit->areBuffersReadable(), ready, modified});
    }
    return waiting;
}

void DrmCommitThread::optimizeCommits(TimePoint pageflipTarget)
{
    if (m_commits.size() <= 1) {
        return;
    }
    // Merging replaces a commit by a new one. The old one may have the last reference to an OutputFrame,
    // which should only be dropped in the main thread
    const auto mergeInto = [this](std::unique_ptr<DrmAtomicCommit> &commit, std::unique_ptr<DrmAtomicCommit> &onTop, bool first) {
        if (first) {
            m_commitsToDelete.push_back(std::exchange(commit, std::make_unique<DrmAtomicCommit>(*commit)));
        }
        commit->merge(onTop.get());
        m_commitsToDelete.push_back(std::move(onTop));
    };
    const auto joining = describe(m_commits, pageflipTarget);
    const auto joined = std::make_unique<bool[]>(joining.size());
    Facet::facet_queue_join(joining.data(), joining.size(), joined.get());
    std::vector<std::unique_ptr<DrmAtomicCommit>> commits;
    for (size_t i = 0; i < m_commits.size(); i++) {
        if (joined[i]) {
            mergeInto(commits.back(), m_commits[i], !joined[i - 1]);
        } else {
            commits.push_back(std::move(m_commits[i]));
        }
    }
    m_commits = std::exchange(commits, {});
    if (m_commits.size() == 1) {
        // already done
        return;
    }

    // try to move commits that are ready to the front
    struct Trial
    {
        DrmCommitThread *thread;
        std::unique_ptr<DrmAtomicCommit> commit;
    } trial{this, nullptr};
    const auto test = [](void *context, const size_t *numbers, size_t count, bool more) {
        auto &[thread, trial] = *static_cast<Trial *>(context);
        if (!more) {
            if (trial) {
                thread->m_commitsToDelete.push_back(std::move(trial));
            }
            trial = std::make_unique<DrmAtomicCommit>(*thread->m_commits[numbers[0]]);
        }
        for (size_t i = more ? count - 1 : 1; i < count; i++) {
            trial->merge(thread->m_commits[numbers[i]].get());
        }
        return trial->test().has_value();
    };
    const auto waiting = describe(m_commits, pageflipTarget);
    std::vector<size_t> order(waiting.size());
    const size_t front = Facet::facet_queue_reorder(waiting.data(), waiting.size(), order.data(), &trial, test);
    if (trial.commit) {
        m_commitsToDelete.push_back(std::move(trial.commit));
    }
    for (size_t i = 0; i < order.size(); i++) {
        if (i > 0 && i < front) {
            mergeInto(commits.front(), m_commits[order[i]], i == 1);
        } else {
            commits.push_back(std::move(m_commits[order[i]]));
        }
    }
    m_commits = std::move(commits);
}

DrmCommitThread::~DrmCommitThread()
{
    if (m_thread) {
        {
            std::unique_lock lock(m_mutex);
            m_thread->requestInterruption();
            m_commitPending.notify_all();
            m_ping = true;
            m_pong.notify_all();
        }
        m_thread->wait();
    }
    if (m_committed) {
        m_committed->setDefunct();
        m_gpu->addDefunctCommit(std::move(m_committed));
    }
}

void DrmCommitThread::addCommit(std::unique_ptr<DrmAtomicCommit> &&commit)
{
    std::unique_lock lock(m_mutex);
    m_commits.push_back(std::move(commit));
    const int64_t deadline = Facet::facet_pace_added(m_pace, nanoseconds(std::chrono::steady_clock::now()));
    m_commits.back()->setDeadline(timePoint(deadline));
    m_commitPending.notify_all();
}

void DrmCommitThread::setPendingCommit(std::unique_ptr<DrmLegacyCommit> &&commit)
{
    m_committed = std::move(commit);
    m_pace.underway = nanoseconds(std::chrono::steady_clock::now());
    m_legacyTimer.start(DrmGpu::s_pageflipTimeout);
}

void DrmCommitThread::clearDroppedCommits()
{
    std::unique_lock lock(m_mutex);
    const auto dropped = std::exchange(m_commitsToDelete, {});
    const auto refused = std::exchange(m_refused, {});
    lock.unlock(); // whoever hears of it wants to know what still waits here
    if (!refused.empty()) {
        // all of them are for the same output
        dropped.front()->failed(refused);
    }
}

// TODO reduce the default for this, once we have a more accurate way to know when an atomic commit
// is actually applied. Waiting for the commit returning seems to work on Intel and AMD, but not with NVidia
static const std::chrono::microseconds s_safetyMarginMinimum{environmentVariableIntValue("KWIN_DRM_OVERRIDE_SAFETY_MARGIN").value_or(1000)};

std::chrono::nanoseconds DrmCommitThread::setModeInfo(uint32_t maximum, std::chrono::nanoseconds vblankTime)
{
    std::unique_lock lock(m_mutex);
    Facet::facet_pace_set_mode(m_pace, maximum, vblankTime.count(), std::chrono::nanoseconds(s_safetyMarginMinimum).count());
    return std::chrono::nanoseconds(m_pace.margin);
}

std::chrono::nanoseconds DrmCommitThread::pageFlipped(std::chrono::nanoseconds timestamp)
{
    m_legacyTimer.stop();
    m_replaced.clear(); // now something newer is on the screen for sure
    std::unique_lock lock(m_mutex);
    if (m_pageflipTimeoutDetected) {
        qCCritical(KWIN_DRM, "Pageflip arrived after all, %lums after the commit", std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - timePoint(m_pace.underway)).count());
        m_pageflipTimeoutDetected = false;
    }
    m_committed.reset();
    Facet::facet_pace_flipped(m_pace, timestamp.count(), !m_commits.empty(), nanoseconds(std::chrono::steady_clock::now()));
    if (!m_commits.empty()) {
        m_commitPending.notify_all();
    }
    return std::chrono::nanoseconds(m_pace.margin);
}

bool DrmCommitThread::pageflipsPending()
{
    std::unique_lock lock(m_mutex);
    return !m_commits.empty() || m_committed;
}

void DrmCommitThread::handlePing()
{
    // this will process the pageflip and call pageFlipped if there is one
    m_gpu->dispatchEvents();
    std::unique_lock lock(m_mutex);
    m_ping = true;
    m_pong.notify_one();
}

void DrmCommitThread::checkLegacyPageflip()
{
    if (Facet::facet_pace_is_lost(m_pace, nanoseconds(std::chrono::steady_clock::now()))) {
        // if the main thread just hung for a while, the event is already there
        m_gpu->dispatchEvents();
        giveUp();
    }
}

void DrmCommitThread::giveUp()
{
    const bool isModesetWaiting = m_gpu->needsModeset();
    std::unique_ptr<DrmCommit> lost;
    Facet::Loss loss;
    {
        std::unique_lock lock(m_mutex);
        loss = Facet::facet_pace_give_up(m_pace, nanoseconds(std::chrono::steady_clock::now()));
        if (loss == Facet::Loss::None) {
            return; // it came after all
        }
        lost = std::move(m_committed);
        m_pageflipTimeoutDetected = false;
        if (loss == Facet::Loss::Modeset || isModesetWaiting) {
            // the modeset shows what is in these, too
            std::ranges::move(m_commits, std::back_inserter(m_commitsToDelete));
            m_commits.clear();
        }
        m_commitPending.notify_all();
    }
    m_legacyTimer.stop();
    // The page flip may still come, but it doesn't belong to anything then.
    m_replaced = lost->lost();
    lost.reset();
    clearDroppedCommits();
    if (loss == Facet::Loss::Modeset) {
        qCWarning(KWIN_DRM, "Giving up on the pageflip, trying a modeset");
        m_gpu->startOver();
        return;
    }
    qCWarning(KWIN_DRM, "Giving up on the pageflip");
    if (loss == Facet::Loss::LookAgain) {
        m_gpu->lookAgain();
    }
    if (isModesetWaiting) {
        // maybe only for this commit
        m_gpu->maybeModeset(nullptr, nullptr);
    }
}

}
