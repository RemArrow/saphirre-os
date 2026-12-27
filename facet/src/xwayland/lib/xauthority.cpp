/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "xauthority.h"
#include "facet/bridge.h"

#include <QRandomGenerator>
#include <QStandardPaths>
#include <QSysInfo>
#include <QTemporaryFile>

#include <algorithm>

bool generateXauthorityFile(const QList<int> &displays, QTemporaryFile *authorityFile)
{
    const QString runtimeDirectory = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);

    authorityFile->setFileTemplate(runtimeDirectory + QStringLiteral("/xauth_XXXXXX"));
    if (!authorityFile->open()) {
        return false;
    }

    // Use the same cookie for every display Xwayland exposes during startup.
    uint8_t cookie[16];
    std::ranges::generate(cookie, [] {
        return uint8_t(QRandomGenerator::system()->bounded(256));
    });
    const QByteArray hostname = QSysInfo::machineHostName().toUtf8();
    const auto entries = [&](char *to, size_t space) {
        return KWin::Facet::facet_xwayland_authority(displays.constData(), displays.size(), hostname.constData(), hostname.size(), cookie, to, space);
    };
    QByteArray content(entries(nullptr, 0), Qt::Uninitialized);
    entries(content.data(), content.size());

    if (authorityFile->write(content) != content.size() || !authorityFile->flush()) {
        authorityFile->remove();
        return false;
    }

    return true;
}
