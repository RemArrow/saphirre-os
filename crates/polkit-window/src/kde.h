// SPDX-FileCopyrightText: 2009 Jaroslav Reznik <jreznik@redhat.com>
// SPDX-FileCopyrightText: 2023 Kai Uwe Broulik <kde@broulik.de>
// SPDX-License-Identifier: GPL-2.0-or-later
// The things that only KDE's C++ libraries can do so far.
#pragma once
#include <KNotification>
#include <KWindowSystem>
#include <QWindow>

/// The window belongs to that of another program, and stays above it.
inline void belongTo(QObject *window, const QString &handle)
{
    if (auto w = qobject_cast<QWindow *>(window)) {
        KWindowSystem::setMainWindow(w, handle);
    }
}

inline void comeForward(QObject *window, const QString &token)
{
    qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
    if (auto w = qobject_cast<QWindow *>(window)) {
        w->requestActivate();
    }
}

/// The sound that people chose for this, if any.
inline void ring(const QString &text)
{
    auto notification = new KNotification(QStringLiteral("authenticate"));
    notification->setText(text);
    notification->sendEvent();
}
