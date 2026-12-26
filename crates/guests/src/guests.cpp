// SPDX-FileCopyrightText: 1999-2000 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

// The part of KDE's kded6 that loads modules, for those that aren't ours. The arguments are the names of ours.
// With "--only FOLDER/NAME" it is just that module, under the name that it wants on the bus. The bus starts it like that.
#include "guests.h"
#include <KAboutData>
#include <KConfigGroup>
#include <KDEDModule>
#include <KPluginFactory>
#include <KPluginMetaData>
#include <KSharedConfig>
#include <QApplication>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusVirtualObject>
#include <QFile>
#include <QSocketNotifier>
#include <csignal>
#include <cstdio>
#include <map>
#include <memory>
#include <unistd.h>

namespace {

const QString FOLDER = QStringLiteral("kf6/kded");

// A name on the bus, for as long as its module is there
struct GiveBack {
    void operator()(QString *name) const
    {
        QDBusConnection::sessionBus().interface()->unregisterService(*name);
        delete name;
    }
};
using Name = std::unique_ptr<QString, GiveBack>;

Name named(const QString &name)
{
    if (name.isEmpty())
        return {};
    QDBusConnection::sessionBus().interface()->registerService(name, QDBusConnectionInterface::QueueService);
    return Name(new QString(name));
}

struct Loaded {
    Name name;
    std::unique_ptr<KDEDModule> module;
};

class Guests : public QDBusVirtualObject
{
public:
    explicit Guests(const QStringList &ours)
        : m_ours(ours)
    {
    }

    QString introspect(const QString &) const override { return {}; }

    bool handleMessage(const QDBusMessage &call, const QDBusConnection &bus) override
    {
        const QString method = call.member(), name = call.arguments().value(0).toString();
        QVariantList answer;
        if (method == QLatin1String("load"))
            answer << load(find(name), call.arguments().value(1).toBool());
        else if (method == QLatin1String("unloadModule"))
            answer << (m_loaded.erase(name) > 0);
        else if (method == QLatin1String("loadedModules"))
            answer << loaded();
        else if (method == QLatin1String("isModuleAutoloaded"))
            answer << starts(find(name));
        else if (method == QLatin1String("isModuleLoadedOnDemand"))
            answer << onDemand(find(name));
        else if (method == QLatin1String("reconfigure"))
            look();
        else
            return false;
        bus.send(call.createReply(answer));
        return true;
    }

private:
    KPluginMetaData find(const QString &name) const
    {
        if (name.isEmpty() || name.contains(u'/') || m_ours.contains(name))
            return {};
        return KPluginMetaData(FOLDER + u'/' + name);
    }

    static bool starts(const KPluginMetaData &module)
    {
        if (!module.isValid())
            return false;
        const KConfigGroup settings(KSharedConfig::openConfig(QStringLiteral("kded5rc")), QStringLiteral("Module-") + module.pluginId());
        return settings.readEntry("autoload", module.value(QStringLiteral("X-KDE-Kded-autoload"), false));
    }

    static bool onDemand(const KPluginMetaData &module) { return module.isValid() && module.value(QStringLiteral("X-KDE-Kded-load-on-demand"), true); }

    QStringList loaded() const
    {
        QStringList all;
        for (const auto &[name, module] : m_loaded)
            all << name;
        return all;
    }

    // `asked`: a program has called it, which isn't enough for some of them.
    bool load(const KPluginMetaData &module, bool asked)
    {
        if (!module.isValid() || module.fileName().isEmpty())
            return false;
        const QString name = module.pluginId();
        if (m_loaded.count(name))
            return true;
        return (!asked || onDemand(module)) && begin(module);
    }

public:
    bool begin(const KPluginMetaData &module)
    {
        const QString name = module.pluginId();
        auto factory = KPluginFactory::loadFactory(module);
        if (!factory) {
            std::fprintf(stderr, "%s doesn't work: %s\n", qPrintable(name), qPrintable(factory.errorText));
            return false;
        }
        Loaded one{named(module.value(QStringLiteral("X-KDE-DBus-ServiceName"))), std::unique_ptr<KDEDModule>(factory.plugin->create<KDEDModule>())};
        if (!one.module)
            return false;
        one.module->setModuleName(name);
        m_loaded.emplace(name, std::move(one));
        return true;
    }

private:
    // What the settings say
    void look()
    {
        KSharedConfig::openConfig(QStringLiteral("kded5rc"))->reparseConfiguration();
        for (const KPluginMetaData &module : KPluginMetaData::findPlugins(FOLDER)) {
            const QStringList screens = module.value(QStringLiteral("X-KDE-OnlyShowOnQtPlatforms"), QStringList());
            if (m_ours.contains(module.pluginId()) || (!screens.isEmpty() && !screens.contains(QGuiApplication::platformName())))
                continue;
            if (starts(module))
                load(module, false);
            else if (!onDemand(module))
                m_loaded.erase(module.pluginId());
        }
        // Their packages are gone.
        for (auto one = m_loaded.begin(); one != m_loaded.end();)
            one = find(one->first).isValid() ? std::next(one) : m_loaded.erase(one);
    }

    QStringList m_ours;
    std::map<QString, Loaded> m_loaded;
};

}

std::int32_t run()
{
    QStringList ours;
    QFile arguments(QStringLiteral("/proc/self/cmdline"));
    if (arguments.open(QIODevice::ReadOnly)) {
        for (const QByteArray &one : arguments.readAll().split('\0').mid(1))
            ours << QString::fromUtf8(one);
    }
    const bool isOnlyOne = ours.value(0) == QLatin1String("--only");
    // Whoever has started this ends it, too, and the modules may want to remember something. Unlike SIG_IGN, this isn't for
    // the programs that they start.
    for (int one : {SIGTERM, SIGINT, SIGHUP}) {
        if (!isOnlyOne)
            std::signal(one, [](int) {});
    }
    QCoreApplication::setAttribute(Qt::AA_DisableSessionManager);
    static char name[] = "kded6";
    static char *names[] = {name, nullptr};
    int count = 1;
    QApplication app(count, names);
    QApplication::setQuitOnLastWindowClosed(false);
    QCoreApplication::setQuitLockEnabled(false);
    KAboutData::setApplicationData(KAboutData(QStringLiteral("kded6"), QString(), QStringLiteral("6")));
    Guests guests(ours);
    QDBusConnection bus = QDBusConnection::sessionBus();
    if (isOnlyOne)
        return guests.begin(KPluginMetaData(ours.value(1))) ? QApplication::exec() : 1;
    if (!bus.registerVirtualObject(QStringLiteral("/guests"), &guests, QDBusConnection::SingleNode))
        return 1;
    std::printf("%s\n", qPrintable(bus.baseService()));
    std::fflush(stdout);
    // Nobody reads anything else here.
    dup2(STDERR_FILENO, STDOUT_FILENO);
    QSocketNotifier over(STDIN_FILENO, QSocketNotifier::Read);
    QObject::connect(&over, &QSocketNotifier::activated, &app, &QCoreApplication::quit);
    return QApplication::exec();
}
