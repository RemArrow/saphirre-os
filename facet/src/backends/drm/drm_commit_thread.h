/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "facet/queue.h"

#include <QObject>
#include <QThread>
#include <QTimer>
#include <condition_variable>
#include <mutex>
#include <unordered_set>
#include <vector>

namespace KWin
{

class DrmGpu;
class DrmCommit;
class DrmAtomicCommit;
class DrmLegacyCommit;
class DrmFramebuffer;
class DrmPlane;

using TimePoint = std::chrono::steady_clock::time_point;

class DrmCommitThread : public QObject
{
    Q_OBJECT

public:
    explicit DrmCommitThread(DrmGpu *gpu, const QString &name);
    ~DrmCommitThread();

    void addCommit(std::unique_ptr<DrmAtomicCommit> &&commit);
    void setPendingCommit(std::unique_ptr<DrmLegacyCommit> &&commit);

    /**
     * @return the updated presentation safety margin
     */
    std::chrono::nanoseconds setModeInfo(uint32_t maximum, std::chrono::nanoseconds vblankTime);
    /**
     * @return the current presentation safety margin
     */
    std::chrono::nanoseconds pageFlipped(std::chrono::nanoseconds timestamp);
    bool pageflipsPending();

private:
    void clearDroppedCommits();
    void optimizeCommits(TimePoint pageflipTarget);
    void submit();
    void handlePing();
    void checkLegacyPageflip();
    void giveUp();

    DrmGpu *const m_gpu;
    std::unique_ptr<DrmCommit> m_committed;
    std::vector<std::unique_ptr<DrmAtomicCommit>> m_commits;
    std::unique_ptr<QThread> m_thread;
    std::mutex m_mutex;
    std::condition_variable m_commitPending;
    std::condition_variable m_pong;
    Facet::Pace m_pace;
    std::vector<std::unique_ptr<DrmAtomicCommit>> m_commitsToDelete;
    std::unordered_set<DrmPlane *> m_refused; // what was in refused commits that the main thread hasn't heard of yet
    std::vector<std::shared_ptr<DrmFramebuffer>> m_replaced; // by a lost commit, so they may still be on the screen
    QTimer m_legacyTimer; // runs while a legacy page flip is underway, as there's no thread to wait for it
    bool m_ping = false;
    bool m_pageflipTimeoutDetected = false;
};

}
