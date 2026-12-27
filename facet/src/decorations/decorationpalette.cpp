/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2014 Hugo Pereira Da Costa <hugo.pereira@free.fr>
    SPDX-FileCopyrightText: 2015 Mika Allan Rauhala <mika.allan.rauhala@gmail.com>
    SPDX-FileCopyrightText: 2020 Carson Black <uhhadd@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "decorationpalette.h"

#include <KConfigGroup>

#include <QFileInfo>
#include <QStandardPaths>

namespace KWin
{
namespace Decoration
{

DecorationPalette::DecorationPalette(const QString &colorScheme)
    : m_colorScheme(colorScheme != QStringLiteral("kdeglobals") ? colorScheme : QString())
{
    if (m_colorScheme.isEmpty()) {
        m_colorSchemeConfig = KSharedConfig::openConfig(m_colorScheme, KConfig::FullConfig);
    } else {
        m_colorSchemeConfig = KSharedConfig::openConfig(m_colorScheme, KConfig::SimpleConfig);
    }
    m_watcher = KConfigWatcher::create(m_colorSchemeConfig);

    connect(m_watcher.data(), &KConfigWatcher::configChanged, this, &DecorationPalette::update);

    update();
}

bool DecorationPalette::isValid() const
{
    return true;
}

QColor DecorationPalette::color(KDecoration3::ColorGroup group, KDecoration3::ColorRole role) const
{
    return m_colors.value({group, role});
}

QPalette DecorationPalette::palette() const
{
    return m_palette;
}

void DecorationPalette::update()
{
    m_colorSchemeConfig->sync();
    m_palette = KColorScheme::createApplicationPalette(m_colorSchemeConfig);

    using KDecoration3::ColorGroup;
    using KDecoration3::ColorRole;
    const auto takeFrom = [this](KColorScheme::ColorSet set) {
        const KColorScheme active(QPalette::Normal, set, m_colorSchemeConfig);
        const KColorScheme inactive(QPalette::Inactive, set, m_colorSchemeConfig);
        m_colors = {
            {{ColorGroup::Active, ColorRole::Frame}, active.background().color()},
            {{ColorGroup::Inactive, ColorRole::Frame}, inactive.background().color()},
            {{ColorGroup::Active, ColorRole::TitleBar}, active.background().color()},
            {{ColorGroup::Inactive, ColorRole::TitleBar}, inactive.background().color()},
            {{ColorGroup::Active, ColorRole::Foreground}, active.foreground().color()},
            {{ColorGroup::Inactive, ColorRole::Foreground}, inactive.foreground().color()},
            {{ColorGroup::Warning, ColorRole::Foreground}, inactive.foreground(KColorScheme::ForegroundRole::NegativeText).color()},
        };
    };
    if (KColorScheme::isColorSetSupported(m_colorSchemeConfig, KColorScheme::Header)) {
        takeFrom(KColorScheme::Header);
    } else {
        KConfigGroup wmConfig(m_colorSchemeConfig, QStringLiteral("WM"));

        if (!wmConfig.exists()) {
            takeFrom(KColorScheme::Window);
            return;
        }

        const QColor activeFrame = wmConfig.readEntry("frame", m_palette.color(QPalette::Active, QPalette::Window));
        const QColor activeForeground = wmConfig.readEntry("activeForeground", m_palette.color(QPalette::Active, QPalette::HighlightedText));
        KConfigGroup windowColorsConfig(m_colorSchemeConfig, QStringLiteral("Colors:Window"));
        m_colors = {
            {{ColorGroup::Active, ColorRole::Frame}, activeFrame},
            {{ColorGroup::Inactive, ColorRole::Frame}, wmConfig.readEntry("inactiveFrame", activeFrame)},
            {{ColorGroup::Active, ColorRole::TitleBar}, wmConfig.readEntry("activeBackground", m_palette.color(QPalette::Active, QPalette::Highlight))},
            {{ColorGroup::Inactive, ColorRole::TitleBar}, wmConfig.readEntry("inactiveBackground", QColor())},
            {{ColorGroup::Active, ColorRole::Foreground}, activeForeground},
            {{ColorGroup::Inactive, ColorRole::Foreground}, wmConfig.readEntry("inactiveForeground", activeForeground.darker())},
            {{ColorGroup::Warning, ColorRole::Foreground}, windowColorsConfig.readEntry("ForegroundNegative", QColor(237, 21, 2))},
        };
    }

    Q_EMIT changed();
}

}
}

#include "moc_decorationpalette.cpp"
