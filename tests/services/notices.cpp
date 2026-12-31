// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// The part of plasmashell that shows notifications, without windows: KDE's servers and the lists behind the popups and
// the history, set up as Globals.qml and main.qml do. A test reads the lists and does what a person would do.
#include <QBuffer>
#include <QCryptographicHash>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusVirtualObject>
#include <QGuiApplication>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlParserStatus>
#include <QUrl>
#include <notificationmanager/job.h>
#include <notificationmanager/notification.h>
#include <notificationmanager/notifications.h>
#include <notificationmanager/server.h>
#include <notificationmanager/settings.h>

using namespace NotificationManager;

static QJsonValue plain(const QVariant &value)
{
    if (value.metaType() == QMetaType::fromType<QImage>()) {
        const auto image = value.value<QImage>().convertToFormat(QImage::Format_ARGB32);
        const QByteArrayView bytes(image.constBits(), image.sizeInBytes());
        return QStringLiteral("%1x%2 %3").arg(image.width()).arg(image.height()).arg(QString::fromLatin1(QCryptographicHash::hash(bytes, QCryptographicHash::Md5).toHex()));
    }
    if (value.metaType() == QMetaType::fromType<QList<QUrl>>()) {
        QJsonArray all;
        for (const auto &url : value.value<QList<QUrl>>()) {
            all.append(url.toString(QUrl::FullyEncoded));
        }
        return all;
    }
    if (value.metaType() == QMetaType::fromType<QDateTime>()) {
        return value.toDateTime().toMSecsSinceEpoch();
    }
    return QJsonValue::fromVariant(value);
}

class Panel : public QDBusVirtualObject
{
public:
    Panel()
    {
        for (auto *model : {&m_all, &m_popups, &m_history}) {
            static_cast<QQmlParserStatus *>(model)->classBegin();
            model->setGroupMode(Notifications::GroupDisabled);
        }
        const auto urgencies = Notifications::LowUrgency | Notifications::NormalUrgency | Notifications::CriticalUrgency;
        for (auto *model : {&m_all, &m_history}) {
            model->setShowExpired(true);
            model->setShowDismissed(true);
            model->setUrgencies(urgencies);
        }
        m_all.setShowAddedDuringInhibition(true);
        m_all.setShowJobs(true);
        m_popups.setShowExpired(false);
        m_popups.setShowDismissed(false);
        m_popups.setShowAddedDuringInhibition(false);
        m_popups.setSortMode(Notifications::SortByTypeAndUrgency);
        m_popups.setSortOrder(Qt::AscendingOrder);
        m_history.setIgnoreBlacklistDuringInhibition(true);
        connect(&m_settings, &Settings::settingsChanged, this, [this] { look(); });
        connect(&m_settings, &Settings::notificationsInhibitedByApplicationChanged, this, [this] { look(); });
        look();
        for (auto *model : {&m_all, &m_popups, &m_history}) {
            static_cast<QQmlParserStatus *>(model)->componentComplete();
        }
    }

    QString introspect(const QString &) const override { return {}; }

    bool handleMessage(const QDBusMessage &message, const QDBusConnection &bus) override
    {
        const auto what = message.member();
        const auto arguments = message.arguments();
        if (what == QLatin1String("Rows")) {
            look();
            bus.send(message.createReply(QVariantList{rows(m_all), rows(m_popups), rows(m_history)}));
        } else if (what == QLatin1String("Clean")) {
            Notification one;
            one.setBody(arguments.value(0).toString());
            bus.send(message.createReply(one.body()));
        } else if (what == QLatin1String("Do")) {
            act(arguments.value(0).toString(), arguments.value(1).toUInt(), arguments.value(2).toString());
            bus.send(message.createReply());
        } else {
            return false;
        }
        return true;
    }

private:
    // What Globals.qml and main.qml say whenever something changes
    void look()
    {
        const auto until = m_settings.notificationsInhibitedUntil();
        const bool inhibited = Server::self().isValid() && ((until.isValid() && QDateTime::currentDateTimeUtc() < until) || m_settings.notificationsInhibitedByApplication());
        Server::self().setInhibited(inhibited);
        m_popups.setBlacklistedDesktopEntries(m_settings.popupBlacklistedApplications());
        m_popups.setBlacklistedNotifyRcNames(m_settings.popupBlacklistedServices());
        m_popups.setWhitelistedDesktopEntries(inhibited ? m_settings.doNotDisturbPopupWhitelistedApplications() : QStringList());
        m_popups.setWhitelistedNotifyRcNames(inhibited ? m_settings.doNotDisturbPopupWhitelistedServices() : QStringList());
        m_popups.setShowJobs(m_settings.jobsInNotifications());
        Notifications::Urgencies urgencies;
        urgencies.setFlag(Notifications::CriticalUrgency, !inhibited || m_settings.criticalPopupsInDoNotDisturbMode());
        urgencies.setFlag(Notifications::NormalUrgency, !inhibited);
        urgencies.setFlag(Notifications::LowUrgency, !inhibited && m_settings.lowPriorityPopups());
        m_popups.setUrgencies(urgencies);
        m_history.setBlacklistedDesktopEntries(m_settings.historyBlacklistedApplications());
        m_history.setBlacklistedNotifyRcNames(m_settings.historyBlacklistedServices());
        m_history.setShowJobs(m_settings.jobsInNotifications());
        urgencies = Notifications::CriticalUrgency | Notifications::NormalUrgency;
        urgencies.setFlag(Notifications::LowUrgency, m_settings.lowPriorityHistory());
        m_history.setUrgencies(urgencies);
    }

    static QStringList rows(const Notifications &model)
    {
        QStringList all;
        const auto names = model.roleNames();
        for (int row = 0; row < model.rowCount(); ++row) {
            QJsonObject one;
            for (auto it = names.begin(); it != names.end(); ++it) {
                // The object of a job, and texts for people who can't see
                if (it.key() == Notifications::JobDetailsRole || it.key() == Qt::AccessibleDescriptionRole || it.key() == Notifications::HintsRole) {
                    continue;
                }
                const auto value = model.data(model.index(row, 0), it.key());
                if (value.isValid()) {
                    one.insert(QString::fromLatin1(it.value()), plain(value));
                }
            }
            if (auto *job = model.data(model.index(row, 0), Notifications::JobDetailsRole).value<QObject *>()) {
                QJsonObject details;
                for (const char *name : {"destUrl", "speed", "elapsedTime", "processedBytes", "processedFiles", "processedDirectories", "processedItems", "totalBytes", "totalFiles",
                                         "totalDirectories", "totalItems", "descriptionLabel1", "descriptionValue1", "descriptionLabel2", "descriptionValue2", "hasDetails"}) {
                    const auto value = job->property(name);
                    details.insert(QString::fromLatin1(name), value.metaType() == QMetaType::fromType<QUrl>() ? QJsonValue(value.toUrl().toString()) : plain(value));
                }
                details.insert(QStringLiteral("errorText"), static_cast<Job *>(job)->errorText());
                one.insert(QStringLiteral("details"), details);
            }
            all.append(QString::fromUtf8(QJsonDocument(one).toJson(QJsonDocument::Compact)));
        }
        return all;
    }

    void act(const QString &what, uint id, const QString &text)
    {
        // Jobs and notifications can have the same number.
        const bool isJob = QStringList{QStringLiteral("suspend"), QStringLiteral("resume"), QStringLiteral("cancel")}.contains(what);
        QModelIndex at;
        for (int row = 0; row < m_all.rowCount(); ++row) {
            const auto index = m_all.index(row, 0);
            if (m_all.data(index, Notifications::IdRole).toUInt() == id && (m_all.data(index, Notifications::TypeRole).toInt() == Notifications::JobType) == isJob) {
                at = index;
            }
        }
        if (!at.isValid()) {
            return;
        }
        // As the popups do
        const auto after = m_all.data(at, Notifications::ResidentRole).toBool() ? Notifications::None : Notifications::Close;
        if (what == QLatin1String("expire")) {
            m_all.expire(at);
        } else if (what == QLatin1String("close")) {
            m_all.close(at);
        } else if (what == QLatin1String("invoke")) {
            text.isEmpty() ? m_all.invokeDefaultAction(at, after) : m_all.invokeAction(at, text, after);
        } else if (what == QLatin1String("reply")) {
            m_all.reply(at, text, after);
        } else if (what == QLatin1String("suspend")) {
            m_all.suspendJob(at);
        } else if (what == QLatin1String("resume")) {
            m_all.resumeJob(at);
        } else if (what == QLatin1String("cancel")) {
            m_all.killJob(at);
        }
    }

    Settings m_settings;
    Notifications m_all, m_popups, m_history;
};

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("plasmashell"));
    // KDE's library has jobs of its own, and the program would end with the last one of them.
    QCoreApplication::setQuitLockEnabled(false);
    // Only plasmashell takes the names from everybody else.
    app.setProperty("_plasma_dbus_master", true);
    Panel panel;
    auto bus = QDBusConnection::sessionBus();
    bus.registerVirtualObject(QStringLiteral("/Panel"), &panel);
    return bus.registerService(QStringLiteral("test.Panel")) ? app.exec() : 1;
}
