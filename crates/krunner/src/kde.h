// SPDX-FileCopyrightText: 2012, 2014 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later
// What only C++ can do so far.
#pragma once
#include <KLocalizedQmlContext>
#include <KLocalizedString>
#include <KPluginMetaData>
#include <KRunner/RunnerManager>
#include <KWindowEffects>
#include <PlasmaQuick/PlasmaQuick>
#include <QClipboard>
#include <QGuiApplication>
#include <QQmlComponent>
#include <QScreen>
#include <QSurfaceFormat>
#include <QWindow>

/// Before Qt starts
inline void setUp()
{
    // Some graphics drivers forget everything while the computer sleeps. This way, Qt hears about it.
    auto format = QSurfaceFormat::defaultFormat();
    format.setOption(QSurfaceFormat::ResetNotification);
    QSurfaceFormat::setDefaultFormat(format);
    QCoreApplication::setAttribute(Qt::AA_DisableSessionManager);
    // It stays when the window is closed, and when something that a runner has started is done.
    QGuiApplication::setQuitOnLastWindowClosed(false);
    QCoreApplication::setQuitLockEnabled(false);
}

/// Plasma has an engine for the frames of its windows. Ours is the same one, because a second one needs memory. It has to go
/// after the window.
struct Stage {
    std::shared_ptr<QQmlEngine> engine = PlasmaQuick::globalEngine();
    std::unique_ptr<QObject> window;
};

/// The window, which nobody sees yet. Nothing if that doesn't work.
inline std::unique_ptr<Stage> build()
{
    auto stage = std::make_unique<Stage>();
    // Some runners count on this, too.
    KLocalizedString::setApplicationDomain(QByteArrayLiteral("krunner"));
    KLocalization::setupLocalizedContext(stage->engine.get());
    QQmlComponent component(stage->engine.get(), QStringLiteral("Saphirre.Runner"), QStringLiteral("Main"));
    stage->window.reset(component.create());
    if (!stage->window) {
        qCritical() << component.errors();
        return nullptr;
    }
    // Whoever takes away the screen doesn't need the window on another one.
    if (const auto window = qobject_cast<QWindow *>(stage->window.get())) {
        QObject::connect(qGuiApp, &QGuiApplication::screenRemoved, window, [window](const QScreen *screen) {
            if (window->screen() == screen) {
                window->setScreen(QGuiApplication::primaryScreen());
                window->hide();
            }
        });
    }
    return stage;
}

inline void quit()
{
    QCoreApplication::quit();
}

/// Names and ids of all runners
inline QStringList runners()
{
    QStringList lines;
    for (const auto &runner : KRunner::RunnerManager::runnerMetaDataList()) {
        lines << runner.name() + QStringLiteral(": ") + runner.pluginId();
    }
    return lines;
}

/// The text that is selected somewhere on the screen
inline QString selection()
{
    return QGuiApplication::clipboard()->text(QClipboard::Selection);
}

/// Puts the window on the screen with this name.
inline void place(QObject *object, const QString &name)
{
    const auto window = qobject_cast<QWindow *>(object);
    for (const auto screen : QGuiApplication::screens()) {
        if (window && screen->name() == name) {
            window->setScreen(screen);
        }
    }
}

/// Whether the window comes out of the upper edge of the screen
inline void slide(QObject *object, bool isAtEdge)
{
    if (const auto window = qobject_cast<QWindow *>(object)) {
        KWindowEffects::slideWindow(window, isAtEdge ? KWindowEffects::TopEdge : KWindowEffects::NoEdge);
    }
}
