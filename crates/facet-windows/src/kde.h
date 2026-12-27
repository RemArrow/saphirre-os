// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT AND GPL-3.0-or-later
// What only KDE's C++ libraries can do so far.
#pragma once
#include <KAuth/Action>
#include <KAuth/ExecuteJob>
#include <KGlobalAccel>
#include <KUserTimestamp>
#include <KWindowSystem>
#include <QGuiApplication>
#include <QIcon>
#include <QKeySequence>
#include <QPointer>
#include <QWindow>
#include <csignal>
#include "rust/cxx.h"

/// The picture in the corner of the frame
inline void setIcon(const QString &name)
{
    QGuiApplication::setWindowIcon(QIcon::fromTheme(name));
}

/// The window belongs to that of another program, and stays above it. X only lets it come forward if it knows since when
/// somebody wants that.
inline void belongTo(QObject *object, const QString &handle, quint32 time)
{
    if (time != 0) {
        KUserTimestamp::updateUserTimestamp(time);
    }
    if (const auto window = qobject_cast<QWindow *>(object)) {
        KWindowSystem::setMainWindow(window, handle);
        // Only X tells us about the other one, and expects windows to find their place themselves. Otherwise it's the corner.
        if (const auto parent = window->transientParent()) {
            QRect place(QPoint(), window->size());
            place.moveCenter(parent->geometry().center());
            window->setPosition(place.topLeft());
        }
    }
}

/// Ends somebody else's program, if the user knows the password for that. The question for it is a window above this one.
inline void endAsRoot(QObject *object, qint32 pid, rust::Fn<void(bool)> done)
{
    KAuth::Action action(QStringLiteral("org.kde.ksysguard.processlisthelper.sendsignal"));
    action.setHelperId(QStringLiteral("org.kde.ksysguard.processlisthelper"));
    action.addArgument(QStringLiteral("pid0"), pid);
    action.addArgument(QStringLiteral("pidcount"), 1);
    action.addArgument(QStringLiteral("signal"), SIGKILL);
    action.setParentWindow(qobject_cast<QWindow *>(object));
    // Ten minutes for finding and typing a password. KDE's usual 25 seconds are too short for that.
    action.setTimeout(600'000);
    const auto job = action.execute();
    QObject::connect(job, &KJob::result, job, [done](const KJob *job) {
        if (job->error()) {
            qWarning().noquote() << job->errorString();
        }
        done(!job->error());
    });
    job->start();
}

/// Ends the program once everything that happens right now is done.
inline void quit(qint32 code)
{
    QCoreApplication::exit(code);
}

/// The first of the keys that do this in the compositor, the way they are called on the keyboard
inline QString keysFor(const QString &action)
{
    return KGlobalAccel::self()->globalShortcut(QStringLiteral("kwin"), action).value(0).toString(QKeySequence::NativeText);
}
