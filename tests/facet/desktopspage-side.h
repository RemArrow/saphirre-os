// The model of virtual desktops in one of the two namespaces, somebody who uses it, and a window manager. See desktopspage.sh.
#include "desktopspage.h"

namespace KWin
{

struct Page
{
    // The window manager's
    QList<DBusDesktopDataStruct> desktops;
    int rows, ids = 0;

    DesktopsModel model;
    QStringList log;

    Page(uint a, uint b)
        : rows(a % 4)
    {
        for (uint i = 0; i < b % 5; ++i) {
            desktops.append({i, QStringLiteral("id%1").arg(++ids), QStringLiteral("Desktop %1").arg(b % 7 + i)});
        }
        const auto tell = [this](const char *what) { return [this, what] { log << what; }; };
        QObject::connect(&model, &DesktopsModel::readyChanged, &model, tell("ready"));
        QObject::connect(&model, &DesktopsModel::errorChanged, &model, tell("error"));
        QObject::connect(&model, &DesktopsModel::userModifiedChanged, &model, tell("user modified"));
        QObject::connect(&model, &DesktopsModel::serverModifiedChanged, &model, tell("server modified"));
        QObject::connect(&model, &DesktopsModel::rowsChanged, &model, tell("rows"));
        QObject::connect(&model, &DesktopsModel::desktopCountChanged, &model, tell("count"));
        QObject::connect(&model, &QAbstractItemModel::modelAboutToBeReset, &model, tell("reset begins"));
        QObject::connect(&model, &QAbstractItemModel::modelReset, &model, tell("reset ends"));
        QObject::connect(&model, &QAbstractItemModel::rowsInserted, &model, [this](const QModelIndex &, int from, int to) { log << QStringLiteral("added %1 %2 of %3").arg(from).arg(to).arg(model.rowCount()); });
        QObject::connect(&model, &QAbstractItemModel::rowsRemoved, &model, [this](const QModelIndex &, int from, int to) { log << QStringLiteral("removed %1 %2 of %3").arg(from).arg(to).arg(model.rowCount()); });
        QObject::connect(&model, &QAbstractItemModel::dataChanged, &model, [this](const QModelIndex &from, const QModelIndex &to, const QList<int> &roles) { log << QStringLiteral("changed %1 %2 %3").arg(from.row()).arg(to.row()).arg(roles.value(0)); });
    }

    void state()
    {
        log << QDBusConnection::slots_;
        QDBusConnection::slots_.clear();
        log << QStringLiteral("%1 %2 %3 %4 %5 %6 %7 %8").arg(model.ready()).arg(model.userModified()).arg(model.serverModified()).arg(model.rows()).arg(model.desktopCount()).arg(model.needsSave()).arg(model.isDefaults()).arg(model.error());
        for (int i = 0; i < model.rowCount(); ++i) {
            const auto get = [&](int role) { return model.data(model.index(i, 0), role); };
            log << QStringLiteral("  %1 %2 %3 %4").arg(get(Qt::DisplayRole).toString(), get(DesktopsModel::Id).toString()).arg(get(DesktopsModel::DesktopRow).toInt()).arg(get(DesktopsModel::IsDefault).toBool());
        }
        log << model.createDesktopName();
        for (const QDBusMessage &call : std::as_const(QDBusConnection::calls)) {
            QString text = "  waits: " + call.method;
            for (const QVariant &value : call.list) {
                text += ' ' + (value.canConvert<QDBusVariant>() ? value.value<QDBusVariant>().value : value).toString();
            }
            log << text;
        }
    }

    void count()
    {
        for (int i = 0; i < desktops.size(); ++i) {
            desktops[i].position = i;
        }
    }
    static bool hears(const char *signal) { return QDBusConnection::heard.contains(signal); }
    void create(uint at, const QString &name)
    {
        const DBusDesktopDataStruct data{uint(std::min<qsizetype>(at, desktops.size())), QStringLiteral("id%1").arg(++ids), name};
        desktops.insert(data.position, data), count();
        if (hears("desktopCreated")) {
            model.desktopCreated(data.id, data);
        }
    }
    void remove(const QString &id)
    {
        if (desktops.size() > 1 && desktops.removeIf([&](const auto &desktop) { return desktop.id == id; })) {
            count();
            if (hears("desktopRemoved")) {
                model.desktopRemoved(id);
            }
        }
    }
    void rename(const QString &id, const QString &name)
    {
        for (DBusDesktopDataStruct &desktop : desktops) {
            if (desktop.id == id && desktop.name != name) {
                desktop.name = name;
                if (hears("desktopDataChanged")) {
                    model.desktopDataChanged(id, desktop);
                }
            }
        }
    }
    void setRows(int to)
    {
        rows = to;
        if (hears("rowsChanged")) {
            model.desktopRowsChanged(rows);
        }
    }

    void serve(const Step &step)
    {
        if (QDBusConnection::calls.isEmpty()) {
            return;
        }
        const QDBusMessage call = QDBusConnection::calls.takeFirst();
        const bool fails = step.a % 16 == 0, late = step.a % 5 == 0;
        const auto answer = [&] {
            for (const auto &watcher : QList(QDBusPendingCallWatcher::waiting)) {
                if (watcher) {
                    watcher->failed = fails;
                    Q_EMIT watcher->finished(watcher);
                    delete watcher;
                    break;
                }
            }
        };
        // Usually the change comes before the answer.
        if (late) {
            answer();
        }
        if (!fails && call.method.endsWith("createDesktop")) {
            create(call.list[0].toUInt(), call.list[1].toString());
        } else if (!fails && call.method.endsWith("removeDesktop")) {
            remove(call.list[0].toString());
        } else if (!fails && call.method.endsWith("setDesktopName")) {
            rename(call.list[0].toString(), call.list[1].toString());
        } else if (!fails) {
            setRows(call.list[2].value<QDBusVariant>().value.toUInt());
        }
        if (!late) {
            answer();
        }
    }

    // The desktop that somebody clicks on
    QString clicked(const Step &step) const { return step.a % 9 == 0 ? QStringLiteral("nobody") : model.data(model.index(step.a % std::max(1, model.rowCount()), 0), DesktopsModel::Id).toString(); }

    void step(const Step &step, int number)
    {
        log << QStringLiteral("# %1: %2 %3 %4 %5").arg(number).arg(int(step.deed)).arg(step.a).arg(step.b).arg(step.text);
        const QString id = clicked(step);
        switch (step.deed) {
        case Deed::SetRows:
            model.setRows(step.a % 6);
            break;
        case Deed::Create:
            model.createDesktop();
            break;
        case Deed::Remove:
            model.removeDesktop(id);
            break;
        case Deed::Rename:
            model.setDesktopName(id, step.text);
            break;
        case Deed::Sync:
            model.syncWithServer();
            break;
        case Deed::Load:
            model.load();
            break;
        case Deed::Defaults:
            model.defaults();
            break;
        case Deed::Serve:
            serve(step);
            break;
        case Deed::Other: {
            const QString its = desktops.isEmpty() ? QString() : desktops[step.b % desktops.size()].id;
            switch (step.a % 4) {
            case 0:
                create(step.b % 8, step.text);
                break;
            case 1:
                remove(its);
                break;
            case 2:
                rename(its, step.text);
                break;
            case 3:
                setRows(step.b % 5);
                break;
            }
            break;
        }
        case Deed::Back: {
            QDBusMessage message;
            message.list << QVariant::fromValue(QDBusArgument{QVariantMap{{"desktops", QVariant::fromValue(QDBusArgument{QVariant::fromValue(DBusDesktopDataVector(desktops))})}, {"rows", uint(rows)}, {"count", 1}}});
            QDBusConnection::refused = step.a % 4 ? -1 : step.b % 7;
            model.getAllAndConnect(message);
            break;
        }
        case Deed::Gone:
            if (step.a % 2) {
                Q_EMIT model.m_serviceWatcher->serviceUnregistered({});
                desktops = desktops.mid(step.b % 3);
                if (desktops.isEmpty()) {
                    desktops.append({0, "id0", step.text});
                }
                count();
                Q_EMIT model.m_serviceWatcher->serviceRegistered({});
            } else {
                model.handleCallError();
            }
            break;
        case Deed::Count:
            break;
        }
        state();
    }
};

static void clear() { QDBusConnection::calls.clear(), QDBusConnection::slots_.clear(), QDBusConnection::heard.clear(), QDBusConnection::refused = -1, QDBusPendingCallWatcher::waiting.clear(); }

QStringList use(uint a, uint b, const Script &script)
{
    clear();
    Page page(a, b);
    for (int i = 0; i < script.size(); ++i) {
        page.step(script[i], i);
    }
    return page.log;
}

// How often a page that is alone with the window manager has not what it wanted when everything is answered.
int judge(const Script &script)
{
    clear();
    Page page(2, 3);
    page.step({Deed::Back, 1, 1, {}}, 0);
    for (const Step &step : script) {
        // The last one can't go.
        if (step.deed <= Deed::Rename && (step.deed != Deed::Remove || page.model.rowCount() > 1)) {
            page.step(step, 0);
        }
    }
    page.model.syncWithServer();
    const auto names = [&] {
        QStringList names{QString::number(page.model.rows())};
        for (int i = 0; i < page.model.rowCount(); ++i) {
            names << page.model.data(page.model.index(i, 0), Qt::DisplayRole).toString();
        }
        return names;
    };
    const QStringList wanted = names();
    for (int i = 0; i < 200 && !QDBusConnection::calls.isEmpty(); ++i) {
        page.serve({Deed::Serve, 1, 1, {}});
    }
    QStringList has{QString::number(page.rows)};
    for (const DBusDesktopDataStruct &desktop : std::as_const(page.desktops)) {
        has << desktop.name;
    }
    return names() != wanted || (has != wanted && page.model.rowCount() > 0) || page.model.userModified();
}

// How many desktops are gone although nobody has removed them, on the page or in another program.
int lost(uint a, uint b, const Script &script)
{
    clear();
    Page page(a, b);
    page.step({Deed::Back, 1, 1, {}}, 0);
    const auto there = [&] {
        QSet<QString> ids;
        for (const DBusDesktopDataStruct &desktop : std::as_const(page.desktops)) {
            ids << desktop.id;
        }
        return ids;
    };
    const auto shown = [&] {
        QSet<QString> ids;
        for (int i = 0; i < page.model.rowCount(); ++i) {
            ids << page.model.data(page.model.index(i, 0), DesktopsModel::Id).toString();
        }
        return ids;
    };
    QSet<QString> stay = there();
    for (const Step &step : script) {
        const QSet<QString> thereBefore = there(), shownBefore = shown();
        if (step.deed == Deed::Remove) {
            // A new one may take its place at once, and has its id then.
            stay.remove(page.clicked(step));
            page.step(step, 0);
        } else if (step.deed == Deed::Defaults) {
            page.step(step, 0);
            stay -= shownBefore - shown();
        } else if (step.deed == Deed::Load) {
            page.step(step, 0);
            stay = there();
            // What the window manager was already asked for comes too late to take back.
            for (const QDBusMessage &call : std::as_const(QDBusConnection::calls)) {
                stay.remove(call.method.endsWith("removeDesktop") ? call.list[0].toString() : QString());
            }
        } else if (step.deed == Deed::Other) {
            // Two new ones with the same name at the same moment can't be told apart. One of them stays.
            const bool alike = std::ranges::any_of(QDBusConnection::calls, [&](const QDBusMessage &call) { return call.method.endsWith("createDesktop") && (call.list[1] == step.text || call.list[1].toString().isEmpty()); });
            page.step(step, 0);
            stay += alike ? QSet<QString>() : there() - thereBefore;
            stay -= thereBefore - there();
        } else if (step.deed < Deed::Other) {
            page.step(step, 0);
        }
    }
    for (int i = 0; i < 200 && (page.model.userModified() || !QDBusConnection::calls.isEmpty()); ++i) {
        if (QDBusConnection::calls.isEmpty()) {
            page.model.syncWithServer();
        }
        page.serve({Deed::Serve, 1, 1, {}});
    }
    return (stay - there()).size();
}

void quick(int count)
{
    static Page page(1, 1);
    if (!page.model.ready()) {
        page.step({Deed::Back, 1, 1, {}}, 0);
    }
    for (int i = 0; i < count; ++i) {
        page.model.createDesktop();
    }
    for (int i = 0; i < count; ++i) {
        page.model.removeDesktop(page.model.data(page.model.index(1, 0), DesktopsModel::Id).toString());
    }
    page.log.clear();
}

}
