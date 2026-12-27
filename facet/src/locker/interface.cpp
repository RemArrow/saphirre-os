/*
SPDX-FileCopyrightText: 1999 Martin R. Jones <mjones@kde.org>
SPDX-FileCopyrightText: 2011 Martin Gräßlin <mgraesslin@kde.org>

SPDX-FileCopyrightText: 2026 The Saphirre OS authors
SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "interface.h"
#include "facet/locker.h"
#include "kscreenlocker_logging.h"
#include "kscreensaveradaptor.h"
#include "locker.h"
#include "powerdevilpolicyagent.h"
#include "screensaveradaptor.h"
// KDE
#include <KAuthorized>
#include <KIdleTime>
#include <KWindowSystem>
// Qt
#include <QDBusConnection>
#include <QDBusContext>
#include <QDBusPendingCallWatcher>
#include <QDBusReply>
#include <QDBusServiceWatcher>

namespace ScreenLocker
{
const uint ChangeScreenSettings = 4;

static OrgKdeSolidPowerManagementPolicyAgentInterface agent()
{
    return OrgKdeSolidPowerManagementPolicyAgentInterface(QStringLiteral("org.kde.Solid.PowerManagement.PolicyAgent"),
                                                         QStringLiteral("/org/kde/Solid/PowerManagement/PolicyAgent"), QDBusConnection::sessionBus());
}

void Interface::releasePower(uint cookie)
{
    const auto power = facet_locker_take_power(m_daemon->m_policy, cookie);
    if (power >= 0) {
        agent().ReleaseInhibition(power);
    }
}

Interface::Interface(Locker *parent)
    : QObject(parent)
    , m_daemon(parent)
    , m_serviceWatcher(new QDBusServiceWatcher(this))
{
    (void)new ScreenSaverAdaptor(this);
    QDBusConnection::sessionBus().registerService(QStringLiteral("org.freedesktop.ScreenSaver"));
    (void)new KScreenSaverAdaptor(this);
    QDBusConnection::sessionBus().registerService(QStringLiteral("org.kde.screensaver"));
    QDBusConnection::sessionBus().registerObject(QStringLiteral("/ScreenSaver"), this);
    QDBusConnection::sessionBus().registerObject(QStringLiteral("/org/freedesktop/ScreenSaver"), this);
    connect(m_daemon, &Locker::locked, this, &Interface::slotLocked);
    connect(m_daemon, &Locker::unlocked, this, &Interface::slotUnlocked);
    connect(m_daemon, &Locker::aboutToLock, this, &Interface::AboutToLock);

    m_serviceWatcher->setConnection(QDBusConnection::sessionBus());
    m_serviceWatcher->setWatchMode(QDBusServiceWatcher::WatchForUnregistration);
    connect(m_serviceWatcher, &QDBusServiceWatcher::serviceUnregistered, this, &Interface::serviceUnregistered);
}

Interface::~Interface()
{
}

bool Interface::GetActive()
{
    return m_daemon->lockState() == Locker::Locked;
}

uint Interface::GetActiveTime()
{
    return m_daemon->activeTime();
}

uint Interface::GetSessionIdleTime()
{
    if (KWindowSystem::isPlatformWayland()) {
        QDBusContext::sendErrorReply(QDBusError::NotSupported, QStringLiteral("GetSessionIdleTime is not supported on this platform"));
        return 0;
    }
    return KIdleTime::instance()->idleTime();
}

void Interface::Lock()
{
    if (!KAuthorized::authorizeAction(QStringLiteral("lock_screen"))) {
        return;
    }

    m_daemon->lock(calledFromDBus() ? EstablishLock::Immediate : EstablishLock::Delayed);
}

bool Interface::SetActive(bool state)
{
    // TODO: what should the return value be?
    if (state) {
        Lock();
        return true;
    }
    // set inactive is ignored
    return false;
}

uint Interface::Inhibit(const QString &application_name, const QString &reason_for_inhibit)
{
    const auto owner = message().service();
    m_serviceWatcher->addWatchedService(owner);
    const uint cookie = facet_locker_inhibit(m_daemon->m_policy, owner.toUtf8().constData());
    auto reply = agent().AddInhibition(ChangeScreenSettings, application_name, reason_for_inhibit);
    auto watcher = new QDBusPendingCallWatcher(reply, this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, watcher, cookie] {
        QDBusPendingReply<uint> reply = *watcher;
        watcher->deleteLater();
        if (!reply.isValid()) {
            qCWarning(KSCREENLOCKER) << "AddInhibition failed:" << reply.error();
        } else if (!facet_locker_power_reply(m_daemon->m_policy, cookie, reply.value())) {
            agent().ReleaseInhibition(reply.value());
        }
    });
    m_daemon->updateIdleTimeout();
    return cookie;
}

void Interface::UnInhibit(uint cookie)
{
    if (facet_locker_release(m_daemon->m_policy, cookie)) {
        releasePower(cookie);
        m_daemon->updateIdleTimeout();
    }
}

void Interface::serviceUnregistered(const QString &name)
{
    m_serviceWatcher->removeWatchedService(name);
    QList<uint> cookies(facet_locker_count(m_daemon->m_policy));
    cookies.resize(facet_locker_vanished(m_daemon->m_policy, name.toUtf8().constData(), cookies.data(), cookies.size()));
    for (const uint cookie : std::as_const(cookies)) {
        releasePower(cookie);
    }
    m_daemon->updateIdleTimeout();
}

void Interface::SimulateUserActivity()
{
    KIdleTime::instance()->simulateUserActivity();
}

uint Interface::Throttle(const QString &application_name, const QString &reason_for_inhibit)
{
    Q_UNUSED(application_name)
    Q_UNUSED(reason_for_inhibit)
    // TODO: implement me
    return 0;
}

void Interface::UnThrottle(uint cookie)
{
    Q_UNUSED(cookie)
    // TODO: implement me
}

void Interface::slotLocked()
{
    Q_EMIT ActiveChanged(true);
}

void Interface::slotUnlocked()
{
    Q_EMIT ActiveChanged(false);
}

void Interface::configure()
{
    m_daemon->configure();
}

} // namespace

#include "moc_interface.cpp"
