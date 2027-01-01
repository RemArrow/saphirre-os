// SPDX-FileCopyrightText: 2025 Oliver Beard <olib141@outlook.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
// What only C++ can do so far.
#pragma once
#include <KConfigGroup>
#include <KConfigLoader>
#include <KConfigPropertyMap>
#include <KLocalizedQmlContext>
#include <KPackage/PackageLoader>
#include <KSharedConfig>
#include <QFile>
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickItem>
#include <kscreendpms/dpms.h>

inline KScreen::Dpms &screens()
{
    static auto *all = new KScreen::Dpms(qGuiApp);
    return *all;
}

/// Turns all of them off. The compositor turns them on again when somebody touches something, and a letter counts at once.
inline void darken()
{
    if (screens().isSupported()) {
        screens().switchMode(KScreen::Dpms::Off);
    }
}

inline void prepare(QQmlApplicationEngine &engine)
{
    // It has to ask the compositor first.
    screens();
    KLocalization::setupLocalizedContext(&engine);
    // It stays when somebody pulls out the only screen.
    QGuiApplication::setQuitOnLastWindowClosed(false);
}

/// Puts the wallpaper of the settings into this place, with the plugin that draws it. The last of the files has the last word.
inline void paper(QObject *into, const QString &files)
{
    auto *place = qobject_cast<QQuickItem *>(into);
    if (!place) {
        return;
    }
    static const auto settings = [&] {
        auto all = files.split(u'\n');
        auto config = KSharedConfig::openConfig(all.takeLast(), KConfig::NoGlobals);
        config->addConfigSources(all);
        return config->group(QStringLiteral("Greeter"));
    }();
    const auto plugin = settings.readEntry("WallpaperPluginId", QStringLiteral("org.kde.image"));
    const auto package = KPackage::PackageLoader::self()->loadPackage(QStringLiteral("Plasma/Wallpaper"), plugin);
    QFile schema(package.filePath("config", QStringLiteral("main.xml")));
    auto *loader = new KConfigLoader(settings.group(QStringLiteral("Wallpaper")).group(plugin), &schema, place);
    auto *map = new KConfigPropertyMap(loader, place);
    // The picture of the day belongs to somebody else, who has to know that we show it.
    map->setNotify(true);
    QQmlComponent component(qmlEngine(place), QUrl::fromLocalFile(package.filePath("mainscript")));
    auto *made = component.createWithInitialProperties({{QStringLiteral("configuration"), QVariant::fromValue(map)}, {QStringLiteral("pluginName"), plugin}}, qmlContext(place));
    auto *item = qobject_cast<QQuickItem *>(made);
    if (!item) {
        qWarning() << "no wallpaper:" << component.errors();
        return;
    }
    item->setParent(place);
    item->setParentItem(place);
    const auto fill = [place, item] { item->setSize(place->size()); };
    QObject::connect(place, &QQuickItem::widthChanged, item, fill);
    QObject::connect(place, &QQuickItem::heightChanged, item, fill);
    fill();
}
