/*
    SPDX-FileCopyrightText: 2018 Eike Hein <hein@kde.org>
    SPDX-FileCopyrightText: 2018 Marco Martin <mart@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "desktopsmodel.h"

#include <KLocalizedString>

#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusMetaType>
#include <QDBusPendingCall>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QDBusVariant>
#include <QMetaEnum>
#include <QUuid>

namespace KWin
{

using Facet::DesktopsNews;

static const QString s_serviceName(QStringLiteral("org.kde.KWin"));
static const QString s_virtualDesktopsInterface(QStringLiteral("org.kde.KWin.VirtualDesktopManager"));
static const QString s_virtDesktopsPath(QStringLiteral("/VirtualDesktopManager"));
static const QString s_fdoPropertiesInterface(QStringLiteral("org.freedesktop.DBus.Properties"));

// What the window manager tells, and who listens
static const std::pair<QString, const char *> s_signals[] = {
    {QStringLiteral("desktopCreated"), SLOT(desktopCreated(QString, KWin::DBusDesktopDataStruct))},
    {QStringLiteral("desktopRemoved"), SLOT(desktopRemoved(QString))},
    {QStringLiteral("desktopDataChanged"), SLOT(desktopDataChanged(QString, KWin::DBusDesktopDataStruct))},
    {QStringLiteral("rowsChanged"), SLOT(desktopRowsChanged(uint))},
};

DesktopsModel::DesktopsModel(QObject *parent)
    : QAbstractListModel(parent)
{
    qDBusRegisterMetaType<KWin::DBusDesktopDataStruct>();
    qDBusRegisterMetaType<KWin::DBusDesktopDataVector>();

    m_serviceWatcher = new QDBusServiceWatcher(s_serviceName, QDBusConnection::sessionBus(), QDBusServiceWatcher::WatchForOwnerChange);

    QObject::connect(m_serviceWatcher, &QDBusServiceWatcher::serviceRegistered, this, [this]() {
        reset();
    });

    QObject::connect(m_serviceWatcher, &QDBusServiceWatcher::serviceUnregistered, this, [this]() {
        for (const auto &[signal, slot] : s_signals) {
            QDBusConnection::sessionBus().disconnect(s_serviceName, s_virtDesktopsPath, s_virtualDesktopsInterface, signal, this, slot);
        }
    });

    reset();
}

DesktopsModel::~DesktopsModel()
{
}

QHash<int, QByteArray> DesktopsModel::roleNames() const
{
    QHash<int, QByteArray> roles = QAbstractItemModel::roleNames();

    QMetaEnum e = metaObject()->enumerator(metaObject()->indexOfEnumerator("AdditionalRoles"));

    for (int i = 0; i < e.keyCount(); ++i) {
        roles.insert(e.value(i), e.key(i));
    }

    return roles;
}

QVariant DesktopsModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() < 0 || index.row() >= m_shown.count()) {
        return QVariant();
    }
    switch (role) {
    case Qt::DisplayRole:
        return m_shown.at(index.row()).second;
    case Id:
        return m_shown.at(index.row()).first;
    case DesktopRow:
        return Facet::facet_desktopspage_row(m_desktops.get(), index.row());
    case IsDefault:
        // According to defaults(), first desktop is default
        return index.row() == 0;
    }
    return QVariant();
}

int DesktopsModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : m_shown.count();
}

bool DesktopsModel::ready() const
{
    return !m_shown.isEmpty();
}

QString DesktopsModel::error() const
{
    return m_error;
}

bool DesktopsModel::userModified() const
{
    return Facet::facet_desktopspage_user_modified(m_desktops.get());
}

bool DesktopsModel::serverModified() const
{
    return Facet::facet_desktopspage_server_modified(m_desktops.get());
}

int DesktopsModel::rows() const
{
    return Facet::facet_desktopspage_rows(m_desktops.get());
}

void DesktopsModel::setRows(int rows)
{
    Facet::facet_desktopspage_set_rows(m_desktops.get(), rows);
    tell();
}

int DesktopsModel::desktopCount() const
{
    return rowCount();
}

QString DesktopsModel::createDesktopName() const
{
    for (int index = 1;; ++index) {
        const QString desktopName = i18ncp("A numbered name for virtual desktops", "Desktop %1", "Desktop %1", index);
        if (!Facet::facet_desktopspage_has_name(m_desktops.get(), desktopName)) {
            return desktopName;
        }
    }
}

void DesktopsModel::createDesktop()
{
    if (!ready()) {
        return;
    }
    // The window manager has another id for it later.
    Facet::facet_desktopspage_create(m_desktops.get(), QUuid::createUuid().toString(QUuid::WithoutBraces), createDesktopName());
    tell();
}

void DesktopsModel::removeDesktop(const QString &id)
{
    Facet::facet_desktopspage_remove(m_desktops.get(), id);
    tell();
}

void DesktopsModel::setDesktopName(const QString &id, const QString &name)
{
    Facet::facet_desktopspage_rename(m_desktops.get(), id, name);
    tell();
}

void DesktopsModel::syncWithServer()
{
    Facet::facet_desktopspage_sync(m_desktops.get());
    tell();
}

bool DesktopsModel::needsSave() const
{
    return userModified();
}

bool DesktopsModel::isDefaults() const
{
    return Facet::facet_desktopspage_is_default(m_desktops.get());
}

void DesktopsModel::defaults()
{
    Facet::facet_desktopspage_defaults(m_desktops.get());
    tell();
}

void DesktopsModel::load()
{
    Facet::facet_desktopspage_load(m_desktops.get());
    tell();
}

// Tells everybody, and the window manager, what has happened in Rust.
void DesktopsModel::tell()
{
    const auto look = [this] {
        m_shown.resize(Facet::facet_desktopspage_len(m_desktops.get()));
        for (int place = 0; place < m_shown.count(); ++place) {
            const auto [id, name] = Facet::facet_desktopspage_get(m_desktops.get(), place);
            m_shown[place] = {id.string(), name.string()};
        }
    };
    for (DesktopsNews news; Facet::facet_desktopspage_next(m_desktops.get(), &news);) {
        switch (news.kind) {
        case DesktopsNews::ResetBegins:
            beginResetModel();
            look();
            break;
        case DesktopsNews::ResetEnds:
            endResetModel();
            break;
        case DesktopsNews::Added:
            beginInsertRows(QModelIndex(), news.place, news.place);
            look();
            endInsertRows();
            break;
        case DesktopsNews::Removed:
            beginRemoveRows(QModelIndex(), news.place, news.place);
            look();
            endRemoveRows();
            break;
        case DesktopsNews::Changed: {
            look();
            const QModelIndex first = index(std::max<int>(news.place, 0), 0), last = news.place < 0 ? index(rowCount() - 1, 0) : first;
            Q_EMIT dataChanged(first, last, {news.what == DesktopsNews::Name ? int(Qt::DisplayRole) : news.what == DesktopsNews::Id ? int(Id) : int(DesktopRow)});
            break;
        }
        case DesktopsNews::Rows:
            Q_EMIT rowsChanged();
            break;
        case DesktopsNews::Count:
            Q_EMIT desktopCountChanged();
            break;
        case DesktopsNews::Ready:
            Q_EMIT readyChanged();
            break;
        case DesktopsNews::UserModified:
            Q_EMIT userModifiedChanged();
            break;
        case DesktopsNews::ServerModified:
            Q_EMIT serverModifiedChanged();
            break;
        case DesktopsNews::Failed:
            m_error = news.what ? i18n("There was an error saving the settings to the compositor.") : i18n("There was an error requesting information from the compositor.");
            Q_EMIT errorChanged();
            break;
        case DesktopsNews::Call:
            call(news);
            break;
        }
    }
}

// The answer is a signal, and what comes after that is up to Rust.
void DesktopsModel::call(const DesktopsNews &news)
{
    const auto message = [](const QString &interface, const QString &method, const QVariantList &arguments) {
        auto call = QDBusMessage::createMethodCall(s_serviceName, s_virtDesktopsPath, interface, method);
        call.setArguments(arguments);
        return QDBusConnection::sessionBus().asyncCall(call);
    };
    QDBusPendingCall pending = [&] {
        switch (news.what) {
        case DesktopsNews::Create:
            return message(s_virtualDesktopsInterface, QStringLiteral("createDesktop"), {uint(news.place), Facet::facet_desktopspage_get(m_desktops.get(), news.place).name.string()});
        case DesktopsNews::Remove:
            return message(s_virtualDesktopsInterface, QStringLiteral("removeDesktop"), {Facet::facet_desktopspage_server(m_desktops.get(), news.place).string()});
        case DesktopsNews::Rename: {
            const auto [id, name] = Facet::facet_desktopspage_named(m_desktops.get(), news.place);
            return message(s_virtualDesktopsInterface, QStringLiteral("setDesktopName"), {id.string(), name.string()});
        }
        default:
            return message(s_fdoPropertiesInterface, QStringLiteral("Set"), {s_virtualDesktopsInterface, QStringLiteral("rows"), QVariant::fromValue(QDBusVariant(uint(rows())))});
        }
    }();
    const auto *watcher = new QDBusPendingCallWatcher(pending, this);
    QObject::connect(watcher, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *call) {
        Facet::facet_desktopspage_answered(m_desktops.get(), call->isError());
        tell();
        call->deleteLater();
    });
}

void DesktopsModel::reset()
{
    auto getAllAndConnectCall = QDBusMessage::createMethodCall(
        s_serviceName,
        s_virtDesktopsPath,
        s_fdoPropertiesInterface,
        QStringLiteral("GetAll"));

    getAllAndConnectCall.setArguments({s_virtualDesktopsInterface});

    QDBusConnection::sessionBus().callWithCallback(
        getAllAndConnectCall,
        this,
        SLOT(getAllAndConnect(QDBusMessage)),
        SLOT(handleCallError()));
}

void DesktopsModel::getAllAndConnect(const QDBusMessage &msg)
{
    const QVariantMap data = qdbus_cast<QVariantMap>(msg.arguments().value(0).value<QDBusArgument>());
    const auto desktops = qdbus_cast<KWin::DBusDesktopDataVector>(data.value(QStringLiteral("desktops")).value<QDBusArgument>());
    std::vector<Facet::NamedDesktop> all;
    for (const KWin::DBusDesktopDataStruct &desktop : desktops) {
        all.push_back({desktop.id, desktop.name});
    }
    Facet::facet_desktopspage_answer(m_desktops.get(), all.data(), all.size(), data.value(QStringLiteral("rows")).toUInt());
    tell();

    for (const auto &[signal, slot] : s_signals) {
        if (!QDBusConnection::sessionBus().connect(s_serviceName, s_virtDesktopsPath, s_virtualDesktopsInterface, signal, this, slot)) {
            m_error = i18n("There was an error connecting to the compositor.");
            Q_EMIT errorChanged();
            return;
        }
    }
}

void DesktopsModel::desktopCreated(const QString &id, const KWin::DBusDesktopDataStruct &data)
{
    Facet::facet_desktopspage_created(m_desktops.get(), id, data.id, data.name, data.position);
    tell();
}

void DesktopsModel::desktopRemoved(const QString &id)
{
    Facet::facet_desktopspage_removed(m_desktops.get(), id);
    tell();
}

void DesktopsModel::desktopDataChanged(const QString &id, const KWin::DBusDesktopDataStruct &data)
{
    Facet::facet_desktopspage_renamed(m_desktops.get(), id, data.name);
    tell();
}

void DesktopsModel::desktopRowsChanged(uint rows)
{
    Facet::facet_desktopspage_rows_changed(m_desktops.get(), rows);
    tell();
}

void DesktopsModel::handleCallError()
{
    Facet::facet_desktopspage_failed(m_desktops.get());
    tell();
}

}

#include "moc_desktopsmodel.cpp"
