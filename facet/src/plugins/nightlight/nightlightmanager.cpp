/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2017 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2024 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "nightlightmanager.h"
#include "core/backendoutput.h"
#include "core/colorspace.h"
#include "core/outputbackend.h"
#include "core/session.h"
#include "main.h"
#include "nightlightdbusinterface.h"
#include "nightlightlogging.h"
#include "nightlightsettings.h"
#include "nightlightstate.h"

#include <KDarkLightScheduleProvider>
#include <KGlobalAccel>
#include <KLocalizedString>
#include <KSystemClockSkewNotifier>

#include <QAction>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingReply>
#include <QDBusReply>

#include <span>

namespace KWin
{

static void showText(const QString &iconName, const QString &text)
{
    QDBusMessage message = QDBusMessage::createMethodCall(
        QStringLiteral("org.kde.plasmashell"),
        QStringLiteral("/org/kde/osdService"),
        QStringLiteral("org.kde.osdService"),
        QStringLiteral("showText"));
    message.setArguments({iconName, text});
    QDBusConnection::sessionBus().asyncCall(message);
}

NightLightManager::NightLightManager()
{
    NightLightSettings::instance(kwinApp()->config());

    m_iface = new NightLightDBusInterface(this);
    m_skewNotifier = new KSystemClockSkewNotifier(this);
    connect(m_skewNotifier, &KSystemClockSkewNotifier::skewed, this, &NightLightManager::resetAllTimers);

    // Display a message when Night Light is (un)inhibited.
    connect(this, &NightLightManager::inhibitedChanged, this, [this] {
        const QString iconName = isInhibited()
            ? QStringLiteral("redshift-status-off")
            : daylight() && targetTemperature() != DEFAULT_DAY_TEMPERATURE ? QStringLiteral("redshift-status-day")
                                                                           : QStringLiteral("redshift-status-on");
        showText(iconName, isInhibited() ? i18nc("Night Light was temporarily disabled", "Night Light Suspended")
                                         : i18nc("Night Light was reenabled from temporary suspension", "Night Light Resumed"));
    });

    using enum Facet::NightEvent;
    const Facet::NightEvent due[] = {NextDue, SlowDue, QuickDue, EndPreview};
    for (int i = 0; i < 4; ++i) {
        // The ones between two steps go on.
        m_timers[i].setSingleShot(due[i] == NextDue || due[i] == EndPreview);
        connect(&m_timers[i], &QTimer::timeout, this, [this, event = due[i]] {
            handle(event);
        });
    }

    m_configWatcher = KConfigWatcher::create(kwinApp()->config());
    connect(m_configWatcher.data(), &KConfigWatcher::configChanged, this, &NightLightManager::reconfigure);

    // we may always read in the current config
    readConfig();

    QAction *toggleAction = new QAction(this);
    toggleAction->setProperty("componentName", QStringLiteral("kwin"));
    toggleAction->setObjectName(QStringLiteral("Toggle Night Color"));
    toggleAction->setText(i18nc("Temporarily disable/reenable Night Light", "Suspend/Resume Night Light"));
    KGlobalAccel::setGlobalShortcut(toggleAction, QList<QKeySequence>());
    connect(toggleAction, &QAction::triggered, this, &NightLightManager::toggle);

    connect(kwinApp()->outputBackend(), &OutputBackend::outputAdded, this, &NightLightManager::hardReset);

    connect(kwinApp()->session(), &Session::activeChanged, this, [this](bool active) {
        if (active) {
            hardReset();
        } else {
            handle(Facet::NightEvent::Leave);
        }
    });
    connect(kwinApp()->session(), &Session::awoke, this, &NightLightManager::hardReset);

    hardReset();
}

NightLightManager::~NightLightManager()
{
}

Facet::NightSky NightLightManager::sky() const
{
    const QDateTime now = QDateTime::currentDateTime();
    Facet::NightSky sky{.now = now.toMSecsSinceEpoch()};
    if (m_darkLightScheduler) {
        const KDarkLightSchedule schedule = m_darkLightScheduler->schedule();
        const auto change = [&now](const std::optional<KDarkLightTransition> &transition) {
            if (!transition) {
                return Facet::NightChange{};
            }
            return Facet::NightChange{
                .span = {transition->startDateTime().toMSecsSinceEpoch(), transition->endDateTime().toMSecsSinceEpoch(), true},
                .morning = transition->type() == KDarkLightTransition::Morning,
                .started = transition->test(now) != KDarkLightTransition::Upcoming,
            };
        };
        sky.previous = change(schedule.previousTransition(now));
        sky.next = change(schedule.nextTransition(now));
    }
    return sky;
}

void NightLightManager::handle(Facet::NightEvent event)
{
    follow(Facet::facet_night_event(m_night.get(), event, sky()));
}

void NightLightManager::follow(const Facet::NightSteps &steps)
{
    for (int i = 0; i < 4; ++i) {
        if (steps.timers[i] == -1) {
            m_timers[i].stop();
        } else if (steps.timers[i] >= 0) {
            m_timers[i].start(steps.timers[i]);
        }
    }

    for (const auto &[deed, facts] : std::span(steps.data, steps.len)) {
        m_facts = facts;
        switch (deed) {
        case Facet::NightDeed::Apply: {
            // TODO this list should ideally be filtered by workspace
            const QList<BackendOutput *> outputs = kwinApp()->outputBackend()->outputs();
            const QVector3D rgbFactors = nightLightFactors(facts.current);
            for (BackendOutput *output : outputs) {
                output->setChannelFactors(rgbFactors);
            }
            break;
        }
        case Facet::NightDeed::Wrong:
            qCCritical(KWIN_NIGHTLIGHT) << "Error in time calculation. Deactivating Night Light.";
            break;
        case Facet::NightDeed::Enabled:
            m_skewNotifier->setActive(facts.enabled);
            Q_EMIT enabledChanged();
            break;
        case Facet::NightDeed::Running:
            Q_EMIT runningChanged();
            break;
        case Facet::NightDeed::Inhibited:
            Q_EMIT inhibitedChanged();
            break;
        case Facet::NightDeed::Mode:
            Q_EMIT modeChanged();
            break;
        case Facet::NightDeed::Daylight:
            Q_EMIT daylightChanged();
            break;
        case Facet::NightDeed::Current:
            Q_EMIT currentTemperatureChanged();
            break;
        case Facet::NightDeed::Target:
            Q_EMIT targetTemperatureChanged();
            break;
        case Facet::NightDeed::Previous:
            Q_EMIT previousTransitionTimingsChanged();
            break;
        case Facet::NightDeed::Next:
            Q_EMIT scheduledTransitionTimingsChanged();
            break;
        }
    }
    // Two people who want a pause change something without a step.
    m_facts = Facet::facet_night_facts(m_night.get());
}

void NightLightManager::hardReset()
{
    handle(Facet::NightEvent::Begin);
}

void NightLightManager::reconfigure()
{
    readConfig();
    resetAllTimers();
}

void NightLightManager::toggle()
{
    handle(Facet::NightEvent::Toggle);
}

bool NightLightManager::isInhibited() const
{
    return m_facts.inhibited;
}

void NightLightManager::inhibit()
{
    handle(Facet::NightEvent::Inhibit);
}

void NightLightManager::uninhibit()
{
    handle(Facet::NightEvent::Release);
}

bool NightLightManager::isEnabled() const
{
    return m_facts.enabled;
}

bool NightLightManager::isRunning() const
{
    return m_facts.running;
}

int NightLightManager::currentTemperature() const
{
    return m_facts.current;
}

int NightLightManager::targetTemperature() const
{
    return m_facts.target;
}

NightLightMode NightLightManager::mode() const
{
    return m_facts.constant ? NightLightMode::Constant : NightLightMode::DarkLight;
}

bool NightLightManager::daylight() const
{
    return m_facts.daylight;
}

static QDateTime startOf(const Facet::NightSpan &span)
{
    return span.valid ? QDateTime::fromMSecsSinceEpoch(span.start) : QDateTime();
}

QDateTime NightLightManager::previousTransitionDateTime() const
{
    return startOf(m_facts.previous);
}

qint64 NightLightManager::previousTransitionDuration() const
{
    return m_facts.previous.end - m_facts.previous.start;
}

QDateTime NightLightManager::scheduledTransitionDateTime() const
{
    return startOf(m_facts.next);
}

qint64 NightLightManager::scheduledTransitionDuration() const
{
    return m_facts.next.end - m_facts.next.start;
}

void NightLightManager::readConfig()
{
    NightLightSettings *settings = NightLightSettings::self();
    settings->load();
    follow(Facet::facet_night_settings(m_night.get(), {
                                                          .enabled = settings->active(),
                                                          .mode = settings->mode(),
                                                          .day = settings->dayTemperature(),
                                                          .night = settings->nightTemperature(),
                                                      }));

    if (isEnabled() && mode() == NightLightMode::DarkLight) {
        if (!m_stateConfig) {
            m_stateConfig = std::make_unique<NightLightState>();
        }
        if (!m_darkLightScheduler) {
            m_darkLightScheduler = std::make_unique<KDarkLightScheduleProvider>(m_stateConfig->state());
            connect(m_darkLightScheduler.get(), &KDarkLightScheduleProvider::scheduleChanged, this, [this]() {
                m_stateConfig->setState(m_darkLightScheduler->state());
                m_stateConfig->save();
                resetAllTimers();
            });
        }
    } else {
        m_stateConfig.reset();
        m_darkLightScheduler.reset();
    }
}

void NightLightManager::resetAllTimers()
{
    handle(Facet::NightEvent::Refresh);
}

void NightLightManager::preview(uint previewTemp)
{
    follow(Facet::facet_night_preview(m_night.get(), previewTemp, sky()));
    showText(QStringLiteral("redshift-status-on"), i18n("Color Temperature Preview"));
}

void NightLightManager::stopPreview()
{
    handle(Facet::NightEvent::EndPreview);
}

} // namespace KWin

#include "moc_nightlightmanager.cpp"
