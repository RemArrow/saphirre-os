/*
    SPDX-FileCopyrightText: 1999 Martin R. Jones <mjones@kde.org>
    SPDX-FileCopyrightText: 2003 Oswald Buddenhagen <ossi@kde.org>
    SPDX-FileCopyrightText: 2008 Chani Armitage <chanika@gmail.com>
    SPDX-FileCopyrightText: 2011 Martin Gräßlin <mgraesslin@kde.org>

    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "kwin_export.h"
#include <QElapsedTimer>
#include <QProcess>
#include <QTimer>
#include <memory>

class GlobalAccel;
class LogindIntegration;

namespace ScreenLocker
{
struct Policy;
struct Plan;
enum class Event;
enum class EstablishLock { Immediate, Delayed };
class EmergencyWindow;

class KWIN_EXPORT Locker : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.kde.ksld.App")
public:
    enum LockState { Unlocked, Locked };
    Q_ENUM(LockState)

    static Locker *self();
    ~Locker() override;
    void initialize();
    void configure();
    LockState lockState() const;
    uint activeTime() const;
    void lock(EstablishLock mode);
    void userActivity();
    bool event(QEvent *event) override;
    void setGreeterEnvironment(const QProcessEnvironment &env);
    void setWaylandFd(int fd);
    void windowShown();
    uint64_t acquiring() const;
    void outputs(const QList<uintptr_t> &on);
    void presented(uint64_t generation, uintptr_t output);

Q_SIGNALS:
    void aboutToLock();
    void aboutToStartGreeter();
    void locked();
    void unlocked();
    void lockStateChanged();

private Q_SLOTS:
    void solidSuspend();

private:
    friend class Interface;
    Locker();
    void dispatch(Event event);
    void launch(const Plan &plan);
    void updateIdleTimeout();
    void updateSleep();

    Policy *m_policy;
    QElapsedTimer m_clock;
    QTimer m_timer;
    LogindIntegration *m_logind = nullptr;
    GlobalAccel *m_globalAccel = nullptr;
    int m_idleId = 0;
    int m_waylandFd = -1;
    QProcessEnvironment m_environment;
    QProcess *m_process = nullptr;
    std::unique_ptr<EmergencyWindow> m_emergency;
};
}
