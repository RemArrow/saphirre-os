// SPDX-FileCopyrightText: 2011 Lionel Chauvin <megabigbug@yahoo.fr>
// SPDX-FileCopyrightText: 2011, 2012 Cédric Bellegarde <gnumdk@gmail.com>
// SPDX-FileCopyrightText: 2016 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-License-Identifier: MIT
// What Qt only offers to C++.
#pragma once
#include <QGuiApplication>
#include <QWindow>
#include <QtWaylandClient/private/qwaylanddisplay_p.h>
#include <QtWaylandClient/private/qwaylandwindow_p.h>

/// The next menu may come soon.
inline void stay()
{
    QGuiApplication::setQuitOnLastWindowClosed(false);
}

/// Qt only lets a menu have the keyboard after a click on one of its windows. Here the click was on a title bar.
inline void pretendClick(QObject *object)
{
    auto window = qobject_cast<QWindow *>(object);
    auto app = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
    if (!window || !app || app->lastInputSerial()) {
        return;
    }
    if (auto wayland = dynamic_cast<QtWaylandClient::QWaylandWindow *>(window->handle())) {
        auto display = wayland->display();
        display->setLastInputDevice(display->currentInputDevice(), 1, wayland->waylandSurface());
    }
}
