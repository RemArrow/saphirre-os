/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2014 Hugo Pereira Da Costa <hugo.pereira@free.fr>
    SPDX-FileCopyrightText: 2015 Mika Allan Rauhala <mika.allan.rauhala@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#pragma once

#include <KColorScheme>
#include <KConfigWatcher>
#include <KDecoration3/DecorationSettings>
#include <KSharedConfig>
#include <QFileSystemWatcher>
#include <QMap>
#include <QPalette>

#include <utility>

namespace KWin
{
namespace Decoration
{

class DecorationPalette : public QObject
{
    Q_OBJECT

public:
    DecorationPalette(const QString &colorScheme);

    bool isValid() const;

    QColor color(KDecoration3::ColorGroup group, KDecoration3::ColorRole role) const;
    QPalette palette() const;

Q_SIGNALS:
    void changed();

private:
    void update();

    QString m_colorScheme;
    KConfigWatcher::Ptr m_watcher;

    KSharedConfig::Ptr m_colorSchemeConfig;
    QPalette m_palette;
    QMap<std::pair<KDecoration3::ColorGroup, KDecoration3::ColorRole>, QColor> m_colors;
};

}
}
