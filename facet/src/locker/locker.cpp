/*
    SPDX-FileCopyrightText: 1999 Martin R. Jones <mjones@kde.org>
    SPDX-FileCopyrightText: 2003 Oswald Buddenhagen <ossi@kde.org>
    SPDX-FileCopyrightText: 2008 Chani Armitage <chanika@gmail.com>
    SPDX-FileCopyrightText: 2011 Martin Gräßlin <mgraesslin@kde.org>

    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "locker.h"
#include "emergencywindow.h"
#include "facet/locker.h"
#include "globalaccel.h"
#include "interface.h"
#include "kscreenlocker_logging.h"
#include "kscreensaversettingsbase.h"
#include "logind.h"
#include "powermanagement_inhibition.h"

#include <KAuthorized>
#include <KGlobalAccel>
#include <KIdleTime>
#include <KLocalizedString>
#include <KNotification>
#include <QAction>
#include <QFile>
#include <QKeyEvent>
#include <QRandomGenerator>
#include <fcntl.h>
#include <signal.h>
#include <unistd.h>

namespace ScreenLocker
{
static const QString s_window = QStringLiteral("/usr/lib/saphirre/lock-window");

Locker *Locker::self()
{
    static auto instance = new Locker;
    return instance;
}

Locker::Locker()
    : m_policy(facet_locker_new(QRandomGenerator::global()->bounded(19999)))
{
    m_clock.start();
    m_timer.setSingleShot(true);
    m_timer.setTimerType(Qt::PreciseTimer);
    connect(&m_timer, &QTimer::timeout, this, [this] { dispatch(Event::Timer); });
}

Locker::~Locker()
{
    facet_locker_free(m_policy);
}

void Locker::initialize()
{
    if (KAuthorized::authorizeAction(QStringLiteral("lock_screen"))) {
        auto action = new QAction(this);
        action->setObjectName(QStringLiteral("Lock Session"));
        action->setProperty("componentDisplayName", i18nc("Name of a category in System Settings' Shortcuts KCM; match it exactly", "Session Management"));
        action->setProperty("componentName", QStringLiteral("ksmserver"));
        action->setText(i18n("Lock Session"));
        KGlobalAccel::self()->setGlobalShortcut(action, QList<QKeySequence>{Qt::META | Qt::Key_L, Qt::Key_ScreenSaver});
        connect(action, &QAction::triggered, this, [this] { dispatch(Event::Shortcut); });
    }
    connect(new PowerManagementInhibition(this), &PowerManagementInhibition::inhibitedChanged, this, [this](bool inhibited) {
        facet_locker_power(m_policy, inhibited);
        updateIdleTimeout();
    });
    connect(KIdleTime::instance(), qOverload<int, int>(&KIdleTime::timeoutReached), this, [this](int id) {
        if (id == m_idleId) {
            dispatch(Event::Idle);
        }
    });
    m_globalAccel = new GlobalAccel(this);
    m_logind = new LogindIntegration(this);
    connect(m_logind, &LogindIntegration::requestLock, this, [this] { dispatch(Event::Immediate); });
    connect(m_logind, &LogindIntegration::requestUnlock, this, [this] { dispatch(Event::Unlock); });
    connect(m_logind, &LogindIntegration::prepareForSleep, this, [this](bool sleep) { dispatch(sleep ? Event::Sleep : Event::Wake); });
    connect(m_logind, &LogindIntegration::connectedChanged, this, [this] {
        dispatch(m_logind->isConnected() ? Event::Connected : Event::Disconnected);
        if (m_logind->isLocked()) {
            dispatch(Event::Immediate);
        } else if (lockState() == Locked) {
            m_logind->setLocked(true);
        }
    });
    QDBusConnection::sessionBus().connect(QStringLiteral("org.kde.Solid.PowerManagement"),
                                          QStringLiteral("/org/kde/Solid/PowerManagement/Actions/SuspendSession"),
                                          QStringLiteral("org.kde.Solid.PowerManagement.Actions.SuspendSession"),
                                          QStringLiteral("aboutToSuspend"), this, SLOT(solidSuspend()));
    new Interface(this);
    configure();
    dispatch(Event::Startup);
}

void Locker::configure()
{
    using Config = KScreenSaverSettingsBase;
    Config::self()->load();
    facet_locker_configure(m_policy, {Config::timeout(), Config::lockGrace(), Config::autolock(), Config::lock(),
                                    Config::requirePassword(), Config::lockOnResume(), Config::lockOnStart()});
    if (m_idleId) {
        KIdleTime::instance()->removeIdleTimeout(m_idleId);
        m_idleId = 0;
    }
    updateIdleTimeout();
    updateSleep();
}

void Locker::updateIdleTimeout()
{
    const int duration = facet_locker_idle(m_policy);
    if (duration > 0 && !m_idleId) {
        m_idleId = KIdleTime::instance()->addIdleTimeout(std::chrono::milliseconds(duration));
    } else if (duration <= 0 && m_idleId) {
        KIdleTime::instance()->removeIdleTimeout(m_idleId);
        m_idleId = 0;
    }
}

void Locker::updateSleep()
{
    if (facet_locker_delay(m_policy)) {
        m_logind->inhibit();
    } else {
        m_logind->uninhibit();
    }
    const int ms = facet_locker_timer(m_policy, m_clock.elapsed());
    if (ms < 0) {
        m_timer.stop();
    } else {
        m_timer.start(ms);
    }
}

void Locker::dispatch(Event event)
{
    const Plan plan = facet_locker_event(m_policy, event, m_clock.elapsed(), event != Event::Activity && QFile::exists(s_window));
    if (event == Event::Activity && !plan.unlock) {
        return;
    }
    if (plan.lock) {
        Q_EMIT aboutToLock();
        KNotification::event(QStringLiteral("locked"), i18n("Screen locked"), QPixmap(), KNotification::CloseOnTimeout, QStringLiteral("ksmserver"));
    }
    if (plan.signal && m_process && m_process->processId() > 0) {
        kill(m_process->processId(), SIGUSR1);
    }
    if (m_process && (plan.kill || plan.unlock)) {
        // A late finish belongs only to this child, even across immediate relocks.
        auto old = std::exchange(m_process, nullptr);
        old->disconnect(this);
        if (old->state() == QProcess::NotRunning) {
            old->deleteLater();
        } else {
            connect(old, &QProcess::finished, old, &QObject::deleteLater);
            if (plan.kill) {
                old->kill();
            } else {
                old->terminate();
                QTimer::singleShot(2000, old, &QProcess::kill);
            }
        }
    } else if (m_process && plan.terminate) {
        m_process->terminate();
    }
    if (plan.launch) {
        launch(plan);
    }
    if (plan.lock) {
        Q_EMIT lockStateChanged();
        Q_EMIT locked();
        m_globalAccel->prepare();
        m_logind->setLocked(true);
    }
    if (plan.emergency) {
        m_emergency = std::make_unique<EmergencyWindow>();
    }
    if (plan.launch) {
        // One more try after the text: a program that comes up must not stand behind it.
        m_emergency.reset();
    }
    if (plan.unlock) {
        m_emergency.reset();
        KNotification::event(QStringLiteral("unlocked"), i18n("Screen unlocked"), QPixmap(), KNotification::CloseOnTimeout, QStringLiteral("ksmserver"));
        Q_EMIT unlocked();
        m_logind->setLocked(false);
        m_globalAccel->release();
        Q_EMIT lockStateChanged();
    }
    updateSleep();
}

void Locker::launch(const Plan &plan)
{
    Q_EMIT aboutToStartGreeter();
    const int fd = std::exchange(m_waylandFd, -1);
    auto child = m_process = new QProcess(this);
    child->setProcessChannelMode(QProcess::ForwardedErrorChannel);
    // Nobody needs "Locked at ...". KDE's library also unlocks at a line "Unlocked", but its program never
    // writes one, and whatever a PAM module prints comes out here as well. Only the exit code counts.
    connect(child, &QProcess::readyReadStandardOutput, child, [child] { child->readAllStandardOutput(); });
    connect(child, &QProcess::finished, this, [this, child](int code, QProcess::ExitStatus status) {
        child->deleteLater();
        m_process = nullptr;
        dispatch(facet_locker_exit(code, status == QProcess::NormalExit));
    });
    auto failed = [this, child] {
        if (child == m_process) {
            qCWarning(KSCREENLOCKER) << "Cannot start lock window" << child->errorString();
            child->deleteLater();
            m_process = nullptr;
            dispatch(Event::Failure);
        }
    };
    if (fd < 0) {
        QTimer::singleShot(0, child, failed);
        return;
    }
    connect(child, &QProcess::errorOccurred, child, [failed](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) {
            failed();
        }
    }, Qt::QueuedConnection);

    auto env = m_environment;
    env.insert(QStringLiteral("WAYLAND_SOCKET"), QString::number(fd));
    child->setChildProcessModifier([fd] {
        if (fcntl(fd, F_SETFD, 0) < 0) {
            _exit(1);
        }
    });
    QStringList args;
    if (plan.immediate) {
        args << QStringLiteral("--immediateLock");
    }
    if (plan.grace) {
        args << QStringLiteral("--graceTime") << QString::number(plan.grace);
    }
    if (plan.noLock) {
        args << QStringLiteral("--nolock");
    }
    if (plan.software) {
        env.insert(QStringLiteral("QT_QUICK_BACKEND"), QStringLiteral("software"));
    }
    child->setProcessEnvironment(env);
    child->start(plan.ours ? s_window : QStringLiteral("/usr/lib/kscreenlocker_greet"), args);
    close(fd);
}

void Locker::setWaylandFd(int fd)
{
    m_waylandFd = fd;
}

void Locker::setGreeterEnvironment(const QProcessEnvironment &env)
{
    m_environment = env;
    m_environment.insert(QStringLiteral("QT_QPA_PLATFORM"), QStringLiteral("wayland"));
}

Locker::LockState Locker::lockState() const
{
    return facet_locker_active(m_policy) ? Locked : Unlocked;
}

uint Locker::activeTime() const
{
    return facet_locker_time(m_policy, m_clock.elapsed());
}

void Locker::lock(EstablishLock mode)
{
    dispatch(mode == EstablishLock::Immediate ? Event::Immediate : Event::Delayed);
}

void Locker::userActivity()
{
    dispatch(Event::Activity);
}

void Locker::solidSuspend()
{
    dispatch(Event::SolidSuspend);
}

void Locker::windowShown()
{
    dispatch(Event::Window);
}

uint64_t Locker::acquiring() const
{
    return facet_locker_acquiring(m_policy);
}

void Locker::outputs(const QList<uintptr_t> &on)
{
    facet_locker_outputs(m_policy, m_clock.elapsed(), on.constData(), on.size());
    updateSleep();
}

void Locker::presented(uint64_t generation, uintptr_t output)
{
    facet_locker_presented(m_policy, generation, output);
    updateSleep();
}

bool Locker::event(QEvent *event)
{
    if (event->type() == QEvent::KeyPress && m_globalAccel && m_globalAccel->keyEvent(static_cast<QKeyEvent *>(event))) {
        event->setAccepted(true);
    }
    return false;
}
}

#include "moc_locker.cpp"
