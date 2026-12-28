// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// The login screen's page of KDE's system settings without a window: login-page [NAME=VALUE...] save|sync|reset|defaults
// Names of the wallpaper's settings begin with a dot. Says "fine", or what the page tells the user.
#include <KConfigPropertyMap>
#include <KPluginMetaData>
#include <KQuickConfigModule>
#include <KQuickConfigModuleLoader>
#include <QColor>
#include <QGuiApplication>
#include <QQmlEngine>
#include <QSignalSpy>
#include <QTest>
#include <cstdio>
#include <memory>
#include <unistd.h>

int main(int count, char **words)
{
    QGuiApplication app(count, words);
    auto engine = std::make_shared<QQmlEngine>();
    const auto page = KQuickConfigModuleLoader::loadModule(KPluginMetaData(QStringLiteral("plasma/kcms/systemsettings/kcm_plasmalogin")), nullptr, {}, engine);
    if (!page) {
        puts("no page");
        return 1;
    }
    auto *module = page.plugin;
    module->load();
    const auto all = app.arguments().mid(1);
    for (const auto &one : all.first(all.size() - 1)) {
        const auto name = one.section(QLatin1Char('='), 0, 0), value = one.section(QLatin1Char('='), 1);
        bool worked;
        if (name.startsWith(QLatin1Char('.'))) {
            auto *map = module->property("wallpaperConfiguration").value<KConfigPropertyMap *>();
            const auto old = map->value(name.mid(1));
            worked = old.isValid();
            // As QML does it. The map only passes on what comes this way.
            map->setProperty(name.mid(1).toUtf8().constData(), old.typeId() == QMetaType::QColor ? QVariant(QColor(value)) : QVariant(value));
        } else {
            worked = module->property("settings").value<QObject *>()->setProperty(name.toUtf8().constData(), value);
        }
        if (!worked) {
            printf("no setting %s\n", qPrintable(name));
            return 1;
        }
    }
    QSignalSpy errors(module, SIGNAL(errorOccurred(QString))), saved(module, SIGNAL(isDefaultsWallpaperChanged())), copied(module, SIGNAL(syncAttempted()));
    const auto what = all.last();
    if (what == QLatin1String("sync")) {
        QMetaObject::invokeMethod(module, "synchronizeSettings");
    } else if (what == QLatin1String("reset")) {
        QMetaObject::invokeMethod(module, "resetSynchronizedSettings");
    } else {
        if (what == QLatin1String("defaults")) {
            module->defaults();
            saved.clear();
        }
        module->save();
    }
    for (int i = 0; i < 200 && errors.isEmpty() && saved.isEmpty() && copied.isEmpty(); ++i) {
        QTest::qWait(50);
    }
    puts(!errors.isEmpty() ? qPrintable(errors[0][0].toString()) : saved.isEmpty() && copied.isEmpty() ? "nothing happens" : "fine");
    fflush(stdout);
    // The rest of the page has no window to say goodbye to.
    _exit(0);
}
